//! The program's loop over its transport: frames on its own
//! stdin and stdout, which nothing else in the process may write to.
//!
//! 1. The original stdout and stdin are kept on private descriptors; fd 1
//!    then points at stderr and fd 0 at /dev/null, so OCCT's or anyone's
//!    printing cannot corrupt the stream. On Windows the C runtime's
//!    descriptors (OCCT's printing) and the process's standard handles
//!    (Rust's) are both pointed away, stdin at NUL.
//! 2. A banner line, then the ready sentinel (`CAD_KERNEL_READY 5`).
//! 3. Frames: a reader thread takes requests as they come, and a
//!    `kernel.stop` reaches the request in flight at once (its cancel
//!    token); the requests are answered in order, the stop after what it
//!    stopped, but for a save: its file is written on a worker from a
//!    snapshot while the next requests are answered, and its answer comes
//!    when it is written (the app matches answers by id).
//! 4. A panic in a handler fails that request, not the engine.
//! 5. Every change is in the document's journal before its answer goes.
//! 6. `CAD_ENGINE_TRACE=<folder>`: every request, as the app sent it,
//!    one JSON line each in `<folder>/engine-<pid>.jsonl`, after a line
//!    saying where its documents start, for a test that replays the app's
//!    requests (`tools/geometry`).

use crate::{Engine, Finish, Later, Reply};
use cad_occt::Cancel;
use cad_protocol::envelope::{Envelope, ErrorCode, RpcError};
use cad_protocol::framing::{read_frame, write_frame};
use cad_protocol::methods::kernel;
use cad_protocol::{PROTOCOL_VERSION, READY_SENTINEL};
use cad_words::engine::server as words;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Write};
use std::sync::{Arc, Mutex};

/// The process's stdin and stdout, kept for the frames, and fd 0 and 1
/// pointed away from them.
#[cfg(unix)]
fn claim_stdio() -> io::Result<(File, File)> {
    use std::os::fd::FromRawFd;
    // SAFETY: plain descriptor calls on the process's own descriptors; the
    // duplicates are owned by the Files made of them and nothing else.
    unsafe {
        let out = libc::dup(1);
        let input = libc::dup(0);
        if out < 0 || input < 0 {
            return Err(io::Error::last_os_error());
        }
        if libc::dup2(2, 1) < 0 {
            return Err(io::Error::last_os_error());
        }
        let null = libc::open(c"/dev/null".as_ptr(), libc::O_RDONLY);
        if null >= 0 {
            libc::dup2(null, 0);
            libc::close(null);
        }
        Ok((File::from_raw_fd(input), File::from_raw_fd(out)))
    }
}

/// The same on Windows: the pipes' handles duplicated for the frames, then
/// the standard output handle and the C runtime's fd 1 pointed at stderr,
/// the standard input handle and fd 0 at NUL.
#[cfg(windows)]
fn claim_stdio() -> io::Result<(File, File)> {
    use std::ffi::c_void;
    use std::os::windows::io::{AsHandle, IntoRawHandle};
    // kernel32's, which std links
    unsafe extern "system" {
        fn SetStdHandle(which: u32, handle: *mut c_void) -> i32;
    }
    const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    let out = File::from(io::stdout().as_handle().try_clone_to_owned()?);
    let input = File::from(io::stdin().as_handle().try_clone_to_owned()?);
    // handed to the process for good: never closed
    let err = io::stderr()
        .as_handle()
        .try_clone_to_owned()?
        .into_raw_handle();
    let null = File::open("NUL")?.into_raw_handle();
    // SAFETY: the handles are the process's own and stay open; the
    // descriptor calls are the C runtime's on its own descriptors.
    unsafe {
        if SetStdHandle(STD_OUTPUT_HANDLE, err) == 0 || SetStdHandle(STD_INPUT_HANDLE, null) == 0 {
            return Err(io::Error::last_os_error());
        }
        if libc::dup2(2, 1) < 0 {
            return Err(io::Error::last_os_error());
        }
        let nul = libc::open(c"NUL".as_ptr(), libc::O_RDONLY);
        if nul >= 0 {
            libc::dup2(nul, 0);
            libc::close(nul);
        }
    }
    Ok((input, out))
}

fn panic_text(p: &(dyn std::any::Any + Send)) -> String {
    p.downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a failure".into())
}

/// How long the engine goes on with what it was doing once the app is gone.
const GONE: std::time::Duration = std::time::Duration::from_secs(120);

/// How long a call a stop left running may run on before the log says so
/// (`cad_features::overdue`): one that asks to stop ends within a
/// fraction of a second, so ten seconds is a call that does not.
const OVERDUE: std::time::Duration = std::time::Duration::from_secs(10);

/// How often the engine looks for such calls.
const OVERDUE_LOOK: std::time::Duration = std::time::Duration::from_secs(1);

/// Ends the process at once, without C++'s static destructors: OCCT work a
/// stop left running on a thread of its own (`cad_features::apart`) would
/// find its statics gone under it and crash the exit.
pub fn leave(code: i32) -> ! {
    let _ = std::io::stderr().flush();
    // SAFETY: every answer is written and flushed by now.
    #[cfg(unix)]
    unsafe {
        libc::_exit(code)
    }
    // Windows' `_exit` still ends in ExitProcess, which detaches every DLL
    // and so runs OCCT's static destructors: TerminateProcess does not.
    #[cfg(windows)]
    unsafe {
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut std::ffi::c_void;
            fn TerminateProcess(process: *mut std::ffi::c_void, code: u32) -> i32;
        }
        TerminateProcess(GetCurrentProcess(), code as u32);
        std::process::exit(code)
    }
}

/// Serves the protocol on stdin and stdout until shut down or the app
/// goes, numbering documents after `base`.
pub fn serve(base: u32) -> io::Result<()> {
    let (input, output) = claim_stdio()?;
    let mut out = BufWriter::new(output);
    writeln!(
        out,
        "{} engine {} (OCCT 8.0.1)",
        crate::NAME,
        cad_brand::VERSION
    )?;
    writeln!(out, "{READY_SENTINEL} {PROTOCOL_VERSION}")?;
    out.flush()?;
    // events a request sends before its answer (an Import's progress)
    // and the answers share the stream, a frame at a time
    let out = Arc::new(Mutex::new(out));

    // What a stop left running inside OCCT long after it, said in the app's
    // log: where OCCT does not ask to stop, found on real
    // parts. At the Error level, the log's unless the user changed it: a
    // core is kept busy by a fault of OCCT's to patch, and it is rare.
    std::thread::Builder::new()
        .name("cad-engine-overdue".into())
        .spawn(|| {
            loop {
                std::thread::sleep(OVERDUE_LOOK);
                for o in cad_features::overdue(OVERDUE) {
                    match o {
                        cad_features::Overdue::Running { name, after } => eprintln!(
                            "kernel ERROR {name} is still running {} s after it was stopped: it does not check for a stop there, and keeps a core busy until it ends",
                            after.as_secs()
                        ),
                        cad_features::Overdue::Ended { name, after } => eprintln!(
                            "kernel ERROR {name} ended {} s after it was stopped",
                            after.as_secs()
                        ),
                    }
                }
            }
        })?;

    // the request in flight's cancel token, for a stop to reach
    let current: Arc<Mutex<Cancel>> = Arc::new(Mutex::new(Cancel::new()));
    let (tx, rx) = std::sync::mpsc::channel::<Inbox>();
    // the saves under way, which are finished whatever becomes of the app
    let saving = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let served = Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let current = current.clone();
        let saving = saving.clone();
        let served = served.clone();
        let tx = tx.clone();
        std::thread::Builder::new()
            .name("cad-engine-reader".into())
            .spawn(move || {
                let mut reader = BufReader::new(input);
                while let Ok(frame) = read_frame(&mut reader) {
                    if let Envelope::Request { method, .. } = &frame.envelope
                        && method == kernel::STOP
                    {
                        current.lock().map(|c| c.cancel()).ok();
                    }
                    if tx
                        .send(Inbox::Frame(frame.envelope, frame.attachments))
                        .is_err()
                    {
                        break;
                    }
                }
                let _ = tx.send(Inbox::Gone);
                // a call of OCCT's that never ends and never looks at its
                // cancel would go on for nobody
                loop {
                    std::thread::sleep(GONE);
                    if served.load(std::sync::atomic::Ordering::SeqCst) {
                        return;
                    }
                    if saving.load(std::sync::atomic::Ordering::SeqCst) == 0 {
                        leave(1);
                    }
                }
            })?;
    }
    // a save's work, in the order asked, while the engine goes on
    let (work_tx, work_rx) = std::sync::mpsc::channel::<(u64, String, Later)>();
    {
        let tx = tx.clone();
        std::thread::Builder::new()
            .name("cad-engine-save".into())
            .spawn(move || {
                for (id, method, work) in work_rx {
                    let finish = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                        .unwrap_or_else(|p| {
                            let raw = panic_text(&*p);
                            Box::new(move |_: &mut Engine| {
                                Err(RpcError {
                                    data: Some(serde_json::json!({ "raw": raw })),
                                    ..RpcError::new(
                                        ErrorCode::Internal,
                                        words::THE_ENGINE_COULD_NOT_DO_THAT,
                                    )
                                })
                            })
                        });
                    if tx.send(Inbox::Done(id, method, finish)).is_err() {
                        break;
                    }
                }
            })?;
    }
    drop(tx);

    let mut trace = std::env::var_os("CAD_ENGINE_TRACE").and_then(|dir| {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join(format!("engine-{}.jsonl", std::process::id()));
        let mut file = File::options().create(true).append(true).open(path).ok()?;
        // where its documents start: a replay numbers them alike
        writeln!(file, "{}", serde_json::json!({ "base": base })).ok()?;
        Some(file)
    });
    let mut engine = Engine::new(base);
    {
        let out = out.clone();
        engine.events = Some(Arc::new(move |event: &str, params, attachments: Vec<_>| {
            let metas = attachments.iter().map(|(m, _)| m.clone()).collect();
            let bufs: Vec<&[u8]> = attachments.iter().map(|(_, b)| b.as_slice()).collect();
            if let Ok(mut o) = out.lock() {
                let _ = write_frame(
                    &mut *o,
                    &Envelope::Event {
                        event: event.to_owned(),
                        params,
                        attachments: metas,
                    },
                    &bufs,
                );
            }
        }));
    }
    let mut waiting = 0usize;
    let mut gone = false;
    for item in rx {
        let (id, method, answer) = match item {
            Inbox::Gone => {
                gone = true;
                if waiting == 0 {
                    break;
                }
                continue;
            }
            Inbox::Done(id, method, finish) => {
                waiting -= 1;
                saving.store(waiting, std::sync::atomic::Ordering::SeqCst);
                let answer =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| finish(&mut engine)))
                        .unwrap_or_else(|p| Err(internal(&*p)));
                engine.flush_journals();
                (id, method, answer)
            }
            Inbox::Frame(envelope, attachments) => {
                let Envelope::Request {
                    id, method, params, ..
                } = envelope
                else {
                    continue;
                };
                if let Some(t) = &mut trace {
                    let mut line = serde_json::json!({ "method": method, "params": params });
                    // what a replay cannot send: it says so, and refuses
                    if !attachments.is_empty() {
                        line["attachments"] = attachments.len().into();
                    }
                    let _ = writeln!(t, "{line}");
                }
                let cancel = Cancel::new();
                if method != kernel::STOP {
                    if let Ok(mut c) = current.lock() {
                        *c = cancel.clone();
                    }
                    engine.cancel = cancel.clone();
                }
                engine.attachments = attachments;
                let reply = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    engine.dispatch(&method, params)
                }))
                .unwrap_or_else(|p| Reply::Now(Err(internal(&*p))));
                engine.flush_journals();
                let answer = match reply {
                    Reply::Later(work) => {
                        waiting += 1;
                        if work_tx.send((id, method.clone(), work)).is_err() {
                            waiting -= 1;
                        }
                        saving.store(waiting, std::sync::atomic::Ordering::SeqCst);
                        continue;
                    }
                    Reply::Now(a) => a,
                };
                // a script's run says itself that it stopped, and how far
                // it built
                let reports = cad_protocol::methods::algo::REPORTS_STOP.contains(&method.as_str());
                let answer = match answer {
                    Ok(_) if method != kernel::STOP && !reports && cancel.is_cancelled() => {
                        Err(RpcError {
                            code: ErrorCode::Stopped,
                            message: "stopped".into(),
                            data: None,
                            text: None,
                        })
                    }
                    other => other,
                };
                (id, method, answer)
            }
        };
        let Ok(mut out) = out.lock() else {
            break;
        };
        let written = match answer {
            Ok((result, attachments)) => {
                let metas = attachments.iter().map(|(m, _)| m.clone()).collect();
                let bufs: Vec<&[u8]> = attachments.iter().map(|(_, b)| b.as_slice()).collect();
                write_frame(
                    &mut *out,
                    &Envelope::Response {
                        id,
                        result,
                        attachments: metas,
                    },
                    &bufs,
                )
            }
            Err(error) => {
                // a stop asked for is no error (`cad_kernel::client::
                // error_level`), and the log's file takes errors alone
                if error.code != ErrorCode::Stopped {
                    eprintln!("kernel ERROR {method} failed: {}", error.message);
                }
                write_frame(&mut *out, &Envelope::Error { id, error }, &[])
            }
        };
        if written.is_err() || (engine.shutdown && waiting == 0) || (gone && waiting == 0) {
            break;
        }
    }
    // asked to stop: what its assemblies kept in their own files is in those.
    // The app gone without asking is a crash, and its recovery opens them again
    if engine.shutdown {
        engine.forget_inside();
    }
    served.store(true, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

/// What the loop takes in: a frame from the app, the app gone, or a
/// request's work done on a worker, to finish and answer.
enum Inbox {
    Frame(Envelope, Vec<Vec<u8>>),
    Gone,
    Done(u64, String, Finish),
}

fn internal(p: &(dyn std::any::Any + Send)) -> RpcError {
    RpcError {
        data: Some(serde_json::json!({ "raw": panic_text(p) })),
        ..RpcError::new(ErrorCode::Internal, words::THE_ENGINE_COULD_NOT_DO_THAT)
    }
}
