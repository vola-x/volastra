//! Locating and spawning the app's engine, the program `cad-engine`.
//!
//!
//! Startup sequence:
//! 1. Spawn the engine with stdin and stdout piped.
//! 2. It may write lines on stdout first; then it prints the ready sentinel
//!    line and switches that same pipe to binary framing.
//! 3. We read lines until the sentinel, check the protocol version, and hand
//!    the (already buffered) reader to the frame transport.
//! 4. `kernel.hello` confirms versions and capabilities.
//!
//! The app opens its window first and starts the engine off the UI thread: steps 1 to 4 run within a time limit and can be
//! stopped, a failure says which step and keeps what the engine wrote
//! ([`Output`]) for the window's Details, and nothing here panics on an
//! engine that is missing, foreign, silent or dead.

use crate::client::{KernelClient, KernelMessage};
use crate::error::KernelError;
use crate::transport::{ReadFrames, WriteFrames};
use cad_brand::APP;
use cad_protocol::methods::kernel::HelloResult;
use cad_protocol::{PROTOCOL_VERSION, READY_SENTINEL};
use cad_words::kernel::launcher as words;
use log::info;
use std::collections::VecDeque;
use std::fmt;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Finds the app's engine, the program `cad-engine`:
/// `CAD_ENGINE_BIN` alone when set; in a packaged app ([`packaged_dir`])
/// the one beside it alone; else the one built last of those
/// beside the running program (the app and the tests are built into the
/// same target folder), the workspace's release build and its debug build.
/// Beside the running program it is also looked for by the name a release
/// gives it, the app's (`volastra-engine`, cad-brand's
/// `ENGINE_PROGRAM`), so a person sees the product's name in the system's
/// list of what runs.
pub struct EngineLocator;

impl EngineLocator {
    pub const ENV: &'static str = "CAD_ENGINE_BIN";
    pub const EXE: &'static str = if cfg!(windows) {
        "cad-engine.exe"
    } else {
        "cad-engine"
    };
    /// The name a release gives it (`ENGINE_PROGRAM`).
    pub const RELEASED: &'static str = if cfg!(windows) {
        concat!(cad_brand::app_id!(), "-engine.exe")
    } else {
        cad_brand::ENGINE_PROGRAM
    };

    pub fn candidates() -> Vec<PathBuf> {
        if let Some(p) = std::env::var_os(Self::ENV) {
            return vec![PathBuf::from(p)];
        }
        let mut out = Vec::new();
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            // a packaged app runs its own engine and never one of the
            // checkout it was built from, however newer
            if packaged_dir().is_some() {
                return vec![dir.join(Self::RELEASED)];
            }
            out.push(dir.join(Self::RELEASED));
            out.push(dir.join(Self::EXE));
            // a test runs from the target folder's deps/
            if let Some(up) = dir.parent() {
                out.push(up.join(Self::EXE));
            }
        }
        let target = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target");
        out.push(target.join("release").join(Self::EXE));
        out.push(target.join("debug").join(Self::EXE));
        out
    }

    pub fn find() -> Option<PathBuf> {
        Self::newest(&Self::candidates())
    }

    pub fn locate() -> Result<PathBuf, StartFailure> {
        let looked = Self::candidates();
        Self::newest(&looked).ok_or(StartFailure::NotFound { looked })
    }

    /// The candidate built last. A workspace holds a release and a debug
    /// engine built at different times, and taking the release first ran a
    /// stale one under tests `make engine-test` had just built a debug
    /// engine for.
    fn newest(candidates: &[PathBuf]) -> Option<PathBuf> {
        candidates
            .iter()
            .filter_map(|p| {
                let meta = std::fs::metadata(p).ok().filter(|m| m.is_file())?;
                Some((meta.modified().ok()?, p))
            })
            .max_by_key(|(modified, _)| *modified)
            .map(|(_, p)| p.clone())
    }
}

/// Where a packaged app keeps what it runs beside its program
/// (`scripts/release`): the app bundle's `Contents/Resources` on macOS, the
/// executable's own folder elsewhere, holding `extensions/` and
/// `NOTICES.txt` (the engine is beside the app's program,
/// [`EngineLocator`]). `None` when the app runs from the source tree.
/// `cad-extension`'s `host.rs` keeps the same rule.
pub fn packaged_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let dir = if cfg!(target_os = "macos") {
        dir.parent()?.join("Resources")
    } else {
        dir.to_path_buf()
    };
    (dir.join("extensions").is_dir() && dir.join("NOTICES.txt").is_file()).then_some(dir)
}

/// How to start the engine.
#[derive(Clone, Debug)]
pub struct KernelLauncher {
    /// The engine's program.
    pub program: PathBuf,
    /// Where its document ids start (`CAD_DOC_BASE`): the app runs
    /// several engines, each numbering its documents apart.
    pub doc_base: u32,
    /// Where it keeps the results an open had to build again, for the next
    /// open of the same save (`CAD_ENGINE_CACHE`); none
    /// keeps nothing.
    pub results_cache: Option<PathBuf>,
    /// Where the parts an open assembly keeps in its own file lie
    /// (`CAD_ENGINE_INSIDE`); none: the system's
    /// temporary folder, which is emptied under an app left open for days.
    pub inside: Option<PathBuf>,
}

/// A running kernel.
pub struct SpawnedKernel {
    pub child: Child,
    pub client: KernelClient,
    pub events: crossbeam_channel::Receiver<KernelMessage>,
    pub hello: HelloResult,
    pub reader_thread: JoinHandle<()>,
    /// What it wrote before it was ready and on stderr since: its last
    /// words when it stops.
    pub output: Output,
}

/// How long the engine has to get ready when nothing says otherwise. A
/// start takes a few seconds; a first one after installing, while the
/// system checks the files, can take many more. Past this a start that
/// hangs says so instead of keeping the app waiting for good.
pub const START_TIMEOUT: Duration = Duration::from_secs(60);

/// Why the engine could not start. The window says it in the
/// app's words (`cad-ui`'s `engine`); this text goes under its
/// Details and into the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartFailure {
    /// No engine anywhere it was looked for.
    NotFound { looked: Vec<PathBuf> },
    /// The engine's program could not be run at all.
    Spawn { path: PathBuf, error: String },
    /// It ended before it was ready.
    Exited { status: String, output: String },
    /// It was not ready within the time it had.
    TimedOut { secs: u64, output: String },
    /// Its kernel speaks another version of the protocol.
    Protocol { expected: u32, actual: u32 },
    /// It said it was ready, then did not answer as the kernel does.
    NoAnswer { error: String, output: String },
    /// The app stopped the start (the hold's Stop, or a start begun again).
    Stopped,
}

impl fmt::Display for StartFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let tail = |output: &str| {
            if output.trim().is_empty() {
                String::new()
            } else {
                words::its_last_output_trim_end(output.trim_end()).to_string()
            }
        };
        match self {
            StartFailure::NotFound { looked } => write!(
                f,
                "{}",
                words::volastras_engine_was_not_found_looked(
                    EngineLocator::ENV,
                    looked
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join(cad_words::app::LIST_SEPARATOR.text())
                )
            ),
            StartFailure::Spawn { path, error } => {
                write!(
                    f,
                    "{}",
                    words::could_not_run_path_error(error, &path.display())
                )
            }
            StartFailure::Exited { status, output } => write!(
                f,
                "{}",
                words::the_engine_exited_before_it_was(tail(output), status)
            ),
            StartFailure::TimedOut { secs, output } => write!(
                f,
                "{}",
                words::the_engine_was_not_ready_after(tail(output), secs)
            ),
            StartFailure::Protocol { expected, actual } => write!(
                f,
                "{}",
                words::protocol_version_mismatch_app_speaks_expected(actual, expected)
            ),
            StartFailure::NoAnswer { error, output } => write!(
                f,
                "{}",
                words::the_engine_did_not_answer_kernel(error, tail(output))
            ),
            StartFailure::Stopped => write!(f, "{}", words::THE_ENGINES_START_WAS_STOPPED),
        }
    }
}

impl std::error::Error for StartFailure {}

/// Lines of the engine's output kept for its last words.
const OUTPUT_LINES: usize = 40;

/// The target the engine's own output is logged under:
/// its records, in the app's log.
pub const LOG_TARGET: &str = "engine";

/// How the engine's stderr reads, line by line: its
/// records (`kernel ERROR <message>`), each further line of one (a
/// backtrace) indented under it, and anything else between them. Each
/// line's level in the app's log: the record's, its further lines the
/// same, anything else Info (an engine that stops has its last lines
/// logged as an error with it, `kernel_lost`).
#[derive(Debug, Default)]
pub struct EngineLines {
    /// The level of the record whose further lines may follow.
    record: Option<log::Level>,
}

impl EngineLines {
    /// The level `line` is logged at, and what of it is said.
    pub fn read<'a>(&mut self, line: &'a str) -> (log::Level, &'a str) {
        if let Some(rest) = line.strip_prefix("kernel ") {
            for (name, level) in [
                ("ERROR ", log::Level::Error),
                ("CRITICAL ", log::Level::Error),
                ("WARNING ", log::Level::Warn),
                ("INFO ", log::Level::Info),
                ("DEBUG ", log::Level::Debug),
            ] {
                if let Some(message) = rest.strip_prefix(name) {
                    self.record = Some(level);
                    return (level, message);
                }
            }
        }
        match self.record {
            Some(level) if line.starts_with(char::is_whitespace) => (level, line),
            _ => {
                self.record = None;
                (log::Level::Info, line)
            }
        }
    }
}

/// The engine's last lines: anything it said before it
/// was ready, then its stderr (its records, a panic's message). Each stderr line also goes into the app's log
/// ([`EngineLines`]), echoed on stderr where that is read;
/// these are what the window can show.
#[derive(Clone, Debug, Default)]
pub struct Output(Arc<parking_lot::Mutex<VecDeque<String>>>);

impl Output {
    pub fn push(&self, line: impl Into<String>) {
        let mut lines = self.0.lock();
        if lines.len() == OUTPUT_LINES {
            lines.pop_front();
        }
        lines.push_back(line.into());
    }

    /// The lines kept, oldest first.
    pub fn text(&self) -> String {
        self.0.lock().iter().cloned().collect::<Vec<_>>().join("\n")
    }

    /// Reads the engine's stderr on a thread until it closes; the
    /// receiver hears when it has (its last words are in by then).
    fn follow(&self, stderr: ChildStderr) -> crossbeam_channel::Receiver<()> {
        let (done_tx, done) = crossbeam_channel::bounded::<()>(0);
        let lines = self.clone();
        let spawned = std::thread::Builder::new()
            .name("cad-kernel-stderr".into())
            .spawn(move || {
                let mut reader = BufReader::new(stderr);
                let mut buf = Vec::new();
                let mut read = EngineLines::default();
                loop {
                    buf.clear();
                    match reader.read_until(b'\n', &mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let line = String::from_utf8_lossy(&buf);
                            let line = line.trim_end_matches(['\n', '\r']);
                            // into the app's log, as everything it says
                            let (level, said) = read.read(line);
                            log::log!(target: LOG_TARGET, level, "{said}");
                            lines.push(line);
                        }
                    }
                }
                drop(done_tx);
            });
        if let Err(e) = spawned {
            log::warn!("the engine's stderr is not kept: {e}");
        }
        done
    }
}

impl KernelLauncher {
    /// The app's engine, the program at `program`.
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            doc_base: 0,
            results_cache: None,
            inside: None,
        }
    }

    /// The engine [`EngineLocator`] finds. Suitable for development;
    /// packaged builds find theirs beside the app's program.
    pub fn discover() -> Result<Self, KernelError> {
        Ok(Self::new(EngineLocator::locate()?))
    }

    /// How long the engine has to get ready: `CAD_ENGINE_TIMEOUT`
    /// seconds when set (a test of a start that hangs), else
    /// [`START_TIMEOUT`].
    pub fn timeout() -> Duration {
        std::env::var("CAD_ENGINE_TIMEOUT")
            .ok()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|s| *s > 0.0)
            .map_or(START_TIMEOUT, Duration::from_secs_f64)
    }

    /// Starts the engine and waits until it is ready, at most
    /// [`timeout`](Self::timeout). Blocks: call it off the UI thread.
    pub fn spawn(&self) -> Result<SpawnedKernel, KernelError> {
        self.spawn_until(Self::timeout(), &crossbeam_channel::never())
    }

    /// Starts the engine and waits until it is ready, at most `timeout`,
    /// or until `stop` hears anything or loses its sender (whoever asked
    /// gave up): a start that does not finish kills its process. Blocks.
    pub fn spawn_until(
        &self,
        timeout: Duration,
        stop: &crossbeam_channel::Receiver<()>,
    ) -> Result<SpawnedKernel, KernelError> {
        let mut command = Command::new(&self.program);
        info!("spawning {APP}'s engine: {}", self.program.display());
        command
            .env("CAD_PROTOCOL_VERSION", PROTOCOL_VERSION.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // kept for the window as well as passed on (`Output`)
            .stderr(Stdio::piped());
        if self.doc_base > 0 {
            command.env("CAD_DOC_BASE", self.doc_base.to_string());
        }
        if let Some(dir) = &self.results_cache {
            command.env("CAD_ENGINE_CACHE", dir);
        }
        if let Some(dir) = &self.inside {
            command.env("CAD_ENGINE_INSIDE", dir);
        }
        // Windows: the engine is a console program and the app has no console,
        // so it would open a console window of its own; it runs without one,
        // its pipes as they are (cad-app's main.rs)
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let spawn_failed = |error: String| StartFailure::Spawn {
            path: self.program.clone(),
            error,
        };
        let mut child = command.spawn().map_err(|e| spawn_failed(e.to_string()))?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(spawn_failed(words::ITS_PIPES_WERE_NOT_OPENED.text().into()).into());
        };
        let output = Output::default();
        let stderr_closed = output.follow(stderr);

        // the sentinel and hello on a thread, so an engine that never says
        // it is ready cannot hold the caller past `timeout`
        let (ready_tx, ready_rx) = crossbeam_channel::bounded(1);
        let banner = output.clone();
        std::thread::Builder::new()
            .name("cad-kernel-start".into())
            .spawn(move || {
                let _ = ready_tx.send(connect(stdout, stdin, &banner));
            })
            .map_err(|e| {
                let _ = child.kill();
                spawn_failed(e.to_string())
            })?;
        // its last words reach `output` a moment after it has gone
        let last_words = |child: &mut Child| {
            let _ = child.wait();
            let _ = stderr_closed.recv_timeout(Duration::from_millis(500));
            output.text()
        };
        let connected = crossbeam_channel::select! {
            recv(ready_rx) -> r => r.unwrap_or(Err(Early::Ended)),
            recv(stop) -> _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(StartFailure::Stopped.into());
            }
            default(timeout) => {
                let _ = child.kill();
                let output = last_words(&mut child);
                return Err(StartFailure::TimedOut {
                    secs: timeout.as_secs_f64().round() as u64,
                    output,
                }
                .into());
            }
        };
        let (client, events, hello, reader_thread) = match connected {
            Ok(connected) => connected,
            Err(Early::Protocol(actual)) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(StartFailure::Protocol {
                    expected: PROTOCOL_VERSION,
                    actual,
                }
                .into());
            }
            Err(early) => {
                // gone by itself, or not answering as the kernel does
                let exited = wait_exit(&mut child, Duration::from_millis(1500));
                if exited.is_none() {
                    let _ = child.kill();
                }
                let output = last_words(&mut child);
                return Err(match (exited, early) {
                    (Some(status), _) => StartFailure::Exited { status, output },
                    (None, Early::Garbled(line)) => StartFailure::NoAnswer {
                        error: words::bad_sentinel_line_line(format!("{line:?}")).to_string(),
                        output,
                    },
                    (None, Early::Hello(e)) => StartFailure::NoAnswer {
                        error: e.to_string(),
                        output,
                    },
                    (None, _) => StartFailure::Exited {
                        status: words::CLOSED_ITS_OUTPUT.text().into(),
                        output,
                    },
                }
                .into());
            }
        };
        info!(
            "kernel ready: {} {} {:?}",
            hello.engine, hello.engine_version, hello.components
        );
        Ok(SpawnedKernel {
            child,
            client,
            events,
            hello,
            reader_thread,
            output,
        })
    }
}

/// How a start went wrong before the engine was ready, as the thread
/// that waits for it sees it.
enum Early {
    /// Its output closed before the sentinel.
    Ended,
    /// A sentinel line that does not parse.
    Garbled(String),
    /// Its kernel speaks this protocol, not ours.
    Protocol(u32),
    /// Ready, but `kernel.hello` failed.
    Hello(KernelError),
}

type Connected = (
    KernelClient,
    crossbeam_channel::Receiver<KernelMessage>,
    HelloResult,
    JoinHandle<()>,
);

/// Waits for the sentinel, checks the protocol and says hello.
fn connect(stdout: ChildStdout, stdin: ChildStdin, banner: &Output) -> Result<Connected, Early> {
    let mut reader = BufReader::new(stdout);
    let version = read_sentinel(&mut reader, Some(banner))?;
    if version != PROTOCOL_VERSION {
        return Err(Early::Protocol(version));
    }
    let (client, events, reader_thread) =
        KernelClient::new(Box::new(ReadFrames(reader)), Box::new(WriteFrames(stdin)));
    let hello: HelloResult = futures::executor::block_on(
        client.call_typed(cad_protocol::methods::kernel::HELLO, serde_json::json!({})),
    )
    .map_err(Early::Hello)?;
    Ok((client, events, hello, reader_thread))
}

/// The child's exit status once it has exited, waiting up to `within`.
fn wait_exit(child: &mut Child, within: Duration) -> Option<String> {
    let deadline = Instant::now() + within;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status.to_string()),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => return None,
        }
    }
}

/// Reads text lines until the ready sentinel; returns the kernel's protocol
/// version. Lines before the sentinel are logged.
pub fn wait_for_sentinel<R: BufRead>(reader: &mut R) -> Result<u32, KernelError> {
    read_sentinel(reader, None).map_err(|early| {
        KernelError::Start(match early {
            Early::Garbled(line) => StartFailure::NoAnswer {
                error: words::bad_sentinel_line_line(format!("{line:?}")).to_string(),
                output: String::new(),
            },
            Early::Protocol(actual) => StartFailure::Protocol {
                expected: PROTOCOL_VERSION,
                actual,
            },
            Early::Ended | Early::Hello(_) => StartFailure::Exited {
                status: words::CLOSED_ITS_OUTPUT.text().into(),
                output: String::new(),
            },
        })
    })
}

/// [`wait_for_sentinel`], each line before it also kept in `banner`.
fn read_sentinel<R: BufRead>(reader: &mut R, banner: Option<&Output>) -> Result<u32, Early> {
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return Err(Early::Ended),
            Ok(_) => {}
        }
        let text = String::from_utf8_lossy(&line);
        let trimmed = text.trim_end();
        if let Some(rest) = trimmed.strip_prefix(READY_SENTINEL) {
            return rest
                .trim()
                .parse::<u32>()
                .map_err(|_| Early::Garbled(trimmed.to_owned()));
        }
        info!("engine: {trimmed}");
        if let Some(banner) = banner {
            banner.push(trimmed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn sentinel_skips_banner_and_parses_version() {
        let mut input =
            Cursor::new(b"a line first\nanother\nCAD_KERNEL_READY 0\n\x05\x00".to_vec());
        assert_eq!(wait_for_sentinel(&mut input).unwrap(), 0);
        // the binary payload after the sentinel is still there for the frame reader
        let mut rest = Vec::new();
        std::io::Read::read_to_end(&mut input, &mut rest).unwrap();
        assert_eq!(rest, vec![5, 0]);
    }

    /// The kernel's error and its traceback are errors in
    /// the app's log, anything else around them Info.
    #[test]
    fn the_engines_lines_are_logged_at_their_records_level() {
        let mut read = EngineLines::default();
        let mut at = |line| read.read(line);
        assert_eq!(
            at("kernel ERROR doc.save failed: boom"),
            (log::Level::Error, "doc.save failed: boom")
        );
        assert_eq!(
            at("  Traceback (most recent call last):"),
            (log::Level::Error, "  Traceback (most recent call last):")
        );
        assert_eq!(
            at("    File \"x.py\", line 3"),
            (log::Level::Error, "    File \"x.py\", line 3")
        );
        assert_eq!(
            at("Recompute failed"),
            (log::Level::Info, "Recompute failed")
        );
        // indented, but no record before it now
        assert_eq!(at("  later"), (log::Level::Info, "  later"));
        assert_eq!(at("kernel WARNING slow"), (log::Level::Warn, "slow"));
        assert_eq!(
            at("kernel INFO peer closed"),
            (log::Level::Info, "peer closed")
        );
        assert_eq!(
            at("kernel DEBUG -> doc.open #3"),
            (log::Level::Debug, "-> doc.open #3")
        );
        assert_eq!(at("kernel says hi"), (log::Level::Info, "kernel says hi"));
    }

    #[test]
    fn sentinel_eof_is_an_error() {
        let mut input = Cursor::new(b"banner only\n".to_vec());
        assert!(matches!(
            wait_for_sentinel(&mut input),
            Err(KernelError::Start(StartFailure::Exited { .. }))
        ));
    }

    /// A scratch folder of the test's own.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cad-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_rust_engine_built_last_is_the_one_started() {
        // a release engine older than the debug one just built is passed over
        let root = scratch("newest-engine");
        let (release, debug) = (root.join("release"), root.join("debug"));
        for p in [&release, &debug] {
            std::fs::write(p, b"").unwrap();
        }
        let now = std::time::SystemTime::now();
        let set = |p: &PathBuf, t| {
            std::fs::File::options()
                .write(true)
                .open(p)
                .unwrap()
                .set_modified(t)
                .unwrap()
        };
        set(&release, now - std::time::Duration::from_secs(3600));
        set(&debug, now);
        let missing = root.join("missing");
        let order = vec![missing.clone(), release.clone(), debug.clone()];
        assert_eq!(EngineLocator::newest(&order), Some(debug.clone()));
        set(&release, now + std::time::Duration::from_secs(60));
        assert_eq!(EngineLocator::newest(&order), Some(release));
        assert_eq!(EngineLocator::newest(&[missing]), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_missing_engine_says_where_it_was_looked_for() {
        // Why, for the window's Details, never a panic
        let text = StartFailure::NotFound {
            looked: vec![PathBuf::from("/a/cad-engine")],
        }
        .to_string();
        assert!(text.contains("/a/cad-engine") && text.contains(EngineLocator::ENV));
    }

    /// An engine that is a shell script doing `body`.
    #[cfg(unix)]
    fn fake_engine(name: &str, body: &str) -> (KernelLauncher, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let root = scratch(name);
        let exe = root.join("engine.sh");
        std::fs::write(&exe, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        (KernelLauncher::new(exe), root)
    }

    #[cfg(unix)]
    fn start(launcher: &KernelLauncher, timeout: Duration) -> StartFailure {
        match launcher.spawn_until(timeout, &crossbeam_channel::never()) {
            Err(KernelError::Start(f)) => f,
            Err(e) => panic!("not a start failure: {e}"),
            Ok(_) => panic!("a fake engine started"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn an_engine_that_ends_while_starting_leaves_its_last_words() {
        let (launcher, root) = fake_engine(
            "exits",
            "echo 'starting'\necho 'panicked at src/main.rs' >&2\nexit 3",
        );
        match start(&launcher, Duration::from_secs(20)) {
            StartFailure::Exited { status, output } => {
                assert!(status.contains('3'), "{status}");
                assert!(output.contains("starting"), "{output}");
                assert!(output.contains("panicked"), "{output}");
            }
            other => panic!("{other:?}"),
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn an_engine_that_never_gets_ready_is_stopped_in_time() {
        // An engine that hangs held the app for good
        let (launcher, root) = fake_engine("hangs", "echo 'loading' >&2\nexec sleep 30");
        let t0 = Instant::now();
        // long enough for its shell to have said so on a busy computer
        match start(&launcher, Duration::from_secs(5)) {
            StartFailure::TimedOut { output, .. } => {
                assert!(output.contains("loading"), "{output:?}")
            }
            other => panic!("{other:?}"),
        }
        assert!(t0.elapsed() < Duration::from_secs(20), "{:?}", t0.elapsed());
        // and a start the app gives up on stops at once
        let (stop_tx, stop) = crossbeam_channel::bounded::<()>(1);
        stop_tx.send(()).unwrap();
        assert!(matches!(
            launcher.spawn_until(Duration::from_secs(30), &stop),
            Err(KernelError::Start(StartFailure::Stopped))
        ));
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn an_engine_of_another_protocol_is_refused() {
        let (launcher, root) = fake_engine(
            "protocol",
            &format!(
                "echo '{READY_SENTINEL} {}'\nexec sleep 30",
                PROTOCOL_VERSION + 1
            ),
        );
        assert_eq!(
            start(&launcher, Duration::from_secs(20)),
            StartFailure::Protocol {
                expected: PROTOCOL_VERSION,
                actual: PROTOCOL_VERSION + 1
            }
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_missing_program_is_said_before_anything_runs() {
        let root = scratch("spawn");
        let launcher = KernelLauncher::new(root.join("no-such-engine"));
        assert!(matches!(
            launcher.spawn(),
            Err(KernelError::Start(StartFailure::Spawn { .. }))
        ));
        let _ = std::fs::remove_dir_all(root);
    }
}
