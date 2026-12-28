//! Where the app listens: a socket file in a folder of this user's alone
//! (mode 0700, the socket 0600), one for each app running, by its process's
//! number. Never a port: another user's program or a web page could reach
//! one.
//!
//! On Windows a named pipe, named for this user and the
//! app's process (`\\.\pipe\<app id>-script-<user>-<pid>`), taking this
//! computer's clients alone; its first instance is made as the first of its
//! name, so no other program can have made it before the app. The pipe goes
//! when the app does, so nothing is left to clear away.

use crate::message::{Answer, MOST, Request};
use std::io::{self, BufRead as _, Read as _, Write as _};
use std::path::{Path, PathBuf};

/// A request heard, and where its answer goes.
pub struct Heard {
    pub request: Request,
    pub answer: crossbeam_channel::Sender<Answer>,
}

/// A socket the app listens on; its file goes with it.
pub struct Listener {
    path: PathBuf,
    /// Tells the pipe's thread to make no more instances.
    #[cfg(windows)]
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Listener {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Listener {
    #[cfg(not(windows))]
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }

    /// The thread waits for a connection: one made and dropped wakes it to
    /// see it is to stop. Connections open stay served to their end.
    #[cfg(windows)]
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
        let _ = pipe::open(&self.path, std::time::Duration::from_secs(1));
    }
}

/// The folder the sockets are in: this user's own, on this computer.
pub fn folder() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        // the system's folder for this user, whatever TMPDIR a shell has
        let mut buf = vec![0u8; 1024];
        // SAFETY: writes at most the length given, and a NUL.
        let n = unsafe {
            libc::confstr(
                libc::_CS_DARWIN_USER_TEMP_DIR,
                buf.as_mut_ptr().cast(),
                buf.len(),
            )
        };
        if n == 0 || n > buf.len() {
            return None;
        }
        buf.truncate(n - 1);
        use std::os::unix::ffi::OsStringExt as _;
        let dir = PathBuf::from(std::ffi::OsString::from_vec(buf));
        Some(dir.join(cad_brand::APP_ID))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let dir = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
        (dir.is_absolute() && dir.is_dir())
            .then(|| dir.join(concat!(cad_brand::app_id!(), "-script")))
    }
    #[cfg(not(unix))]
    None
}

/// Where the app of process `pid` listens.
#[cfg(not(windows))]
pub fn path_of(pid: u32) -> Option<PathBuf> {
    Some(folder()?.join(format!("{pid}.socket")))
}

/// Where the app of process `pid` listens: its pipe.
#[cfg(windows)]
pub fn path_of(pid: u32) -> Option<PathBuf> {
    Some(PathBuf::from(format!(
        "{}{}{pid}",
        pipe::ROOT,
        pipe::prefix()
    )))
}

/// Listens at `path`: each request heard goes to `heard`, `wake` called
/// after it; its answer is written back. Threads of its own, for as long as
/// the app runs.
#[cfg(unix)]
pub fn listen(
    path: &Path,
    heard: crossbeam_channel::Sender<Heard>,
    wake: impl Fn() + Send + Sync + 'static,
) -> io::Result<Listener> {
    use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, PermissionsExt as _};
    use std::os::unix::net::UnixListener;
    if let Some(dir) = path.parent() {
        match std::fs::symlink_metadata(dir) {
            Ok(m) => {
                // SAFETY: asks who this process runs as.
                let me = unsafe { libc::getuid() };
                if !m.is_dir() || m.uid() != me {
                    return Err(io::Error::other(format!(
                        "{} is not a folder of yours",
                        dir.display()
                    )));
                }
                if crate::socket::folder().as_deref() == Some(dir) {
                    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
                }
            }
            Err(_) => std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)?,
        }
    }
    // one there is of a process gone: this one's number is its own
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    let wake = std::sync::Arc::new(wake);
    std::thread::Builder::new()
        .name("script-listen".into())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let (heard, wake) = (heard.clone(), wake.clone());
                let Ok(read) = stream.try_clone() else {
                    continue;
                };
                let spawned = std::thread::Builder::new()
                    .name("script-connection".into())
                    .spawn(move || serve(read, stream, &heard, wake.as_ref()));
                if let Err(e) = spawned {
                    log::warn!("scripting: a connection could not be served: {e}");
                }
            }
        })?;
    Ok(Listener {
        path: path.to_owned(),
    })
}

/// Listens at the pipe named `path`: a thread waits for each connection
/// with an instance of the pipe, served on a thread of its own as a
/// socket's is, the next instance made for the next.
#[cfg(windows)]
pub fn listen(
    path: &Path,
    heard: crossbeam_channel::Sender<Heard>,
    wake: impl Fn() + Send + Sync + 'static,
) -> io::Result<Listener> {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let name = path
        .to_str()
        .filter(|n| n.starts_with(pipe::ROOT))
        .ok_or_else(|| io::Error::other(format!("{} is not a pipe's name", path.display())))?
        .to_owned();
    let first = pipe::make(&name, pipe::first_time(&name))?;
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    let wake = Arc::new(wake);
    std::thread::Builder::new()
        .name("script-listen".into())
        .spawn(move || {
            let mut next = Some(first);
            while !stopped.load(Ordering::Acquire) {
                let instance = match next.take() {
                    Some(p) => p,
                    None => match pipe::make(&name, false) {
                        Ok(p) => p,
                        Err(e) => {
                            log::warn!(
                                "scripting: the pipe could not take another connection: {e}"
                            );
                            std::thread::sleep(std::time::Duration::from_secs(1));
                            continue;
                        }
                    },
                };
                if !pipe::connect(&instance) || stopped.load(Ordering::Acquire) {
                    continue;
                }
                let Ok(read) = instance.try_clone() else {
                    continue;
                };
                let (heard, wake) = (heard.clone(), wake.clone());
                let spawned = std::thread::Builder::new()
                    .name("script-connection".into())
                    .spawn(move || serve(read, instance, &heard, wake.as_ref()));
                if let Err(e) = spawned {
                    log::warn!("scripting: a connection could not be served: {e}");
                }
            }
        })?;
    Ok(Listener {
        path: path.to_owned(),
        stop,
    })
}

#[cfg(not(any(unix, windows)))]
pub fn listen(
    _path: &Path,
    _heard: crossbeam_channel::Sender<Heard>,
    _wake: impl Fn() + Send + Sync + 'static,
) -> io::Result<Listener> {
    Err(io::Error::other(
        "scripting is not built on this system yet",
    ))
}

/// One connection: its requests in turn, each answered before the next is
/// read. `read` and `write` are its two ends, a socket's or a pipe's.
#[cfg_attr(not(any(unix, windows)), allow(dead_code))]
fn serve(
    read: impl io::Read,
    mut write: impl io::Write,
    heard: &crossbeam_channel::Sender<Heard>,
    wake: &(impl Fn() + ?Sized),
) {
    let mut read = io::BufReader::new(read);
    loop {
        let mut line = Vec::new();
        match (&mut read).take(MOST).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let answer = match serde_json::from_slice::<Request>(&line) {
            Err(e) => Answer::refused(0, format!("That is not a request: {e}")),
            Ok(request) => {
                let id = request.id;
                let (tx, rx) = crossbeam_channel::bounded(1);
                if heard
                    .send(Heard {
                        request,
                        answer: tx,
                    })
                    .is_err()
                {
                    return;
                }
                wake();
                rx.recv()
                    .unwrap_or_else(|_| Answer::refused(id, "It was closed before it answered"))
            }
        };
        let mut text = serde_json::to_vec(&answer).unwrap_or_default();
        text.push(b'\n');
        if write.write_all(&text).and_then(|()| write.flush()).is_err() {
            return;
        }
    }
}

/// The apps listening, the one started last first: each by its process's
/// number and its socket. A socket nothing listens at (its app crashed) is
/// cleared away.
#[cfg(not(windows))]
pub fn apps() -> Vec<(u32, PathBuf)> {
    let Some(dir) = folder() else { return vec![] };
    let mut found: Vec<(std::time::SystemTime, u32, PathBuf)> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let pid = path.file_stem()?.to_str()?.parse().ok()?;
            (path.extension()? == "socket").then_some(())?;
            let when = e.metadata().ok()?.modified().ok()?;
            Some((when, pid, path))
        })
        .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found
        .into_iter()
        .map(|(_, pid, path)| (pid, path))
        .collect()
}

/// The apps listening, the one started last first: each by its process's
/// number and its pipe, this user's alone.
#[cfg(windows)]
pub fn apps() -> Vec<(u32, PathBuf)> {
    let prefix = pipe::prefix();
    let mut found: Vec<(u64, u32, PathBuf)> = std::fs::read_dir(pipe::ROOT)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let pid: u32 = name.strip_prefix(&prefix)?.parse().ok()?;
            let started = pipe::started(pid)?;
            Some((started, pid, PathBuf::from(format!("{}{name}", pipe::ROOT))))
        })
        .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found
        .into_iter()
        .map(|(_, pid, path)| (pid, path))
        .collect()
}

/// A connection to the app.
pub struct Connection {
    #[cfg(unix)]
    read: io::BufReader<std::os::unix::net::UnixStream>,
    #[cfg(unix)]
    write: std::os::unix::net::UnixStream,
    /// A pipe's: Windows does one read or write at a time on it, so its
    /// answer is read on a thread of its own, told when to read, and waited
    /// for here as long as allowed.
    #[cfg(windows)]
    write: std::fs::File,
    #[cfg(windows)]
    read_one: crossbeam_channel::Sender<()>,
    #[cfg(windows)]
    answers: crossbeam_channel::Receiver<io::Result<Vec<u8>>>,
    /// An answer was not waited for: it may still come, so nothing more is
    /// asked here.
    #[cfg(windows)]
    stuck: bool,
    next: u64,
}

impl Connection {
    /// Connects to the app listening at `path`.
    #[cfg(unix)]
    pub fn open(path: &Path) -> io::Result<Connection> {
        let write = std::os::unix::net::UnixStream::connect(path)?;
        Ok(Connection {
            read: io::BufReader::new(write.try_clone()?),
            write,
            next: 1,
        })
    }

    /// Connects to the app listening at the pipe `path`.
    #[cfg(windows)]
    pub fn open(path: &Path) -> io::Result<Connection> {
        let write = pipe::open(path, std::time::Duration::from_secs(5))?;
        let mut read = io::BufReader::new(write.try_clone()?);
        let (read_one, told) = crossbeam_channel::bounded::<()>(1);
        let (said, answers) = crossbeam_channel::bounded(1);
        std::thread::Builder::new()
            .name("script-answer".into())
            .spawn(move || {
                for () in told {
                    let mut line = Vec::new();
                    let got = read.read_until(b'\n', &mut line).map(|_| line);
                    if said.send(got).is_err() {
                        return;
                    }
                }
            })?;
        Ok(Connection {
            write,
            read_one,
            answers,
            stuck: false,
            next: 1,
        })
    }

    #[cfg(not(any(unix, windows)))]
    pub fn open(_path: &Path) -> io::Result<Connection> {
        Err(io::Error::other(
            "scripting is not built on this system yet",
        ))
    }

    /// Asks, and waits for the answer: `limit`, if any, at most.
    #[cfg(unix)]
    pub fn ask(
        &mut self,
        mut request: Request,
        limit: Option<std::time::Duration>,
    ) -> io::Result<Answer> {
        request.id = self.next;
        self.next += 1;
        let mut line = serde_json::to_vec(&request)?;
        line.push(b'\n');
        self.write.write_all(&line)?;
        self.write.flush()?;
        self.write.set_read_timeout(limit)?;
        let mut answer = Vec::new();
        if self.read.read_until(b'\n', &mut answer)? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "it closed before it answered",
            ));
        }
        Ok(serde_json::from_slice(&answer)?)
    }

    /// Asks, and waits for the answer: `limit`, if any, at most.
    #[cfg(windows)]
    pub fn ask(
        &mut self,
        mut request: Request,
        limit: Option<std::time::Duration>,
    ) -> io::Result<Answer> {
        if self.stuck {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "an earlier answer is still to come",
            ));
        }
        request.id = self.next;
        self.next += 1;
        let mut line = serde_json::to_vec(&request)?;
        line.push(b'\n');
        self.write.write_all(&line)?;
        self.write.flush()?;
        let gone = || io::Error::new(io::ErrorKind::UnexpectedEof, "it closed before it answered");
        self.read_one.send(()).map_err(|_| gone())?;
        let got = match limit {
            None => self.answers.recv().map_err(|_| gone())?,
            Some(limit) => match self.answers.recv_timeout(limit) {
                Ok(got) => got,
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                    self.stuck = true;
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "it did not answer in the time allowed",
                    ));
                }
                Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return Err(gone()),
            },
        };
        let answer = got?;
        if answer.is_empty() {
            return Err(gone());
        }
        Ok(serde_json::from_slice(&answer)?)
    }

    #[cfg(not(any(unix, windows)))]
    pub fn ask(
        &mut self,
        _request: Request,
        _limit: Option<std::time::Duration>,
    ) -> io::Result<Answer> {
        let _ = self.next;
        Err(io::Error::other(
            "scripting is not built on this system yet",
        ))
    }
}

/// Connects to the app a program means: the one at `told` (the variable its
/// terminal set, or the process asked for), else the one started last.
pub fn connect(told: Option<&Path>) -> Result<Connection, String> {
    if let Some(path) = told {
        return Connection::open(path).map_err(|e| {
            format!(
                "{} is not running where this terminal was opened from ({e})",
                cad_brand::APP
            )
        });
    }
    for (_, path) in apps() {
        match Connection::open(&path) {
            Ok(c) => return Ok(c),
            // a crashed app's: nothing listens there any more
            Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {
                let _ = std::fs::remove_file(&path);
            }
            Err(_) => {}
        }
    }
    Err(format!(
        "{} is not running, or Settings › General › Scripting is off",
        cad_brand::APP
    ))
}

/// Windows' named pipes, bound by hand as `cad-ui`'s `single_instance`
/// binds its own: a few calls of kernel32's, no crate for them.
#[cfg(windows)]
mod pipe {
    use std::ffi::c_void;
    use std::io;
    use std::os::windows::ffi::OsStrExt as _;
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _};
    use std::path::Path;
    use std::time::{Duration, Instant};

    type Handle = *mut c_void;
    const INVALID_HANDLE_VALUE: Handle = -1isize as Handle;
    const PIPE_ACCESS_DUPLEX: u32 = 0x0000_0003;
    const FILE_FLAG_FIRST_PIPE_INSTANCE: u32 = 0x0008_0000;
    // byte mode, blocking, this computer's clients alone
    const PIPE_REJECT_REMOTE_CLIENTS: u32 = 0x0000_0008;
    const PIPE_UNLIMITED_INSTANCES: u32 = 255;
    const BUFFER: u32 = 64 * 1024;
    const ERROR_PIPE_BUSY: i32 = 231;
    const ERROR_PIPE_CONNECTED: i32 = 535;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

    /// `FILETIME`.
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateNamedPipeW(
            name: *const u16,
            open_mode: u32,
            pipe_mode: u32,
            max_instances: u32,
            out_buffer: u32,
            in_buffer: u32,
            default_timeout: u32,
            security: *mut c_void,
        ) -> Handle;
        fn ConnectNamedPipe(pipe: Handle, overlapped: *mut c_void) -> i32;
        fn WaitNamedPipeW(name: *const u16, timeout_ms: u32) -> i32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn GetProcessTimes(
            process: Handle,
            created: *mut FileTime,
            exited: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
    }

    /// The folder Windows lists its pipes in.
    pub const ROOT: &str = r"\\.\pipe\";

    /// What this user's apps' pipes are named before their process's
    /// number: pipes are named for the whole computer.
    pub fn prefix() -> String {
        let user = std::env::var("USERNAME").unwrap_or_default();
        format!("{}-script-{user}-", cad_brand::APP_ID)
    }

    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s).encode_wide().chain([0]).collect()
    }

    /// Whether this process makes the pipe `name` for the first time: the
    /// first instance then must be the first of its name, and a pipe made
    /// again (Scripting turned off and on) has instances of its own still
    /// open, the connections being served.
    pub fn first_time(name: &str) -> bool {
        static MADE: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
        let Ok(mut made) = MADE.lock() else {
            return false;
        };
        if made.iter().any(|n| n == name) {
            return false;
        }
        made.push(name.to_owned());
        true
    }

    /// An instance of the pipe, waiting to be connected to.
    pub fn make(name: &str, first: bool) -> io::Result<std::fs::File> {
        let w = wide(name);
        let first = if first {
            FILE_FLAG_FIRST_PIPE_INSTANCE
        } else {
            0
        };
        // SAFETY: a NUL-ended name, read during the call alone; no security
        // attributes: the default, in which this user and the system have
        // the pipe and others may only read it, which a request cannot be
        // made with.
        let pipe = unsafe {
            CreateNamedPipeW(
                w.as_ptr(),
                PIPE_ACCESS_DUPLEX | first,
                PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                BUFFER,
                BUFFER,
                0,
                std::ptr::null_mut(),
            )
        };
        if pipe == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a handle just made, owned by the file from now on.
        Ok(unsafe { std::fs::File::from_raw_handle(pipe as _) })
    }

    /// Waits for a program to connect to `pipe`: whether one did.
    pub fn connect(pipe: &std::fs::File) -> bool {
        // SAFETY: the file's own handle, open for the call.
        let connected =
            unsafe { ConnectNamedPipe(pipe.as_raw_handle() as Handle, std::ptr::null_mut()) };
        // one that connected between the instance's making and this call
        connected != 0 || io::Error::last_os_error().raw_os_error() == Some(ERROR_PIPE_CONNECTED)
    }

    /// Connects to the pipe at `path`, waiting up to `limit` while each of
    /// its instances is taken (one is made for the next as one is taken).
    pub fn open(path: &Path, limit: Duration) -> io::Result<std::fs::File> {
        let until = Instant::now() + limit;
        loop {
            match std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(path)
            {
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && Instant::now() < until => {
                    let w = wide(&path.to_string_lossy());
                    // SAFETY: a NUL-ended name, read during the call alone.
                    unsafe { WaitNamedPipeW(w.as_ptr(), 500) };
                }
                got => return got,
            }
        }
    }

    /// When process `pid` started, as Windows counts time: `None` where it
    /// does not run.
    pub fn started(pid: u32) -> Option<u64> {
        // SAFETY: asks for a handle to read the process's times; closed
        // below.
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if process.is_null() {
            return None;
        }
        let (mut created, mut exited) = (FileTime::default(), FileTime::default());
        let (mut kernel, mut user) = (FileTime::default(), FileTime::default());
        // SAFETY: the handle opened above; each time is written.
        let read =
            unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) };
        // SAFETY: the handle opened above, closed once.
        unsafe { CloseHandle(process) };
        (read != 0).then(|| (u64::from(created.high) << 32) | u64::from(created.low))
    }
}
