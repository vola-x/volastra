//! One app at a time on Windows and Linux, as macOS keeps one: starting the app again brings
//! the open one's window forward, and a link it was started with (`<app
//! id>://join?…`, an invitation's Open button, which Windows and a Linux
//! desktop open by starting the app with it) goes to the open one, which opens
//! Join My Team with it; a file it was started with (Open With, a file dropped
//! on it) opens there too. macOS hands such a link to the open app itself
//! (`pdm_join::opened`, through gpui's hook); Windows and Linux start
//! another copy of the app, and gpui-ce's Windows and Linux platforms keep the
//! hook without ever calling it.
//!
//! The first app makes a place only it listens at, and listens on a thread of
//! its own: on Windows a named pipe of this user's (`\\.\pipe\<app
//! id>-<user>`, only it may make the first of that name); on Linux a socket in
//! this user's runtime folder (`$XDG_RUNTIME_DIR/<app id>.socket`, the user's
//! alone), beside a file the open app keeps locked for as long as it runs, so
//! a socket an app left behind as it crashed is never taken for an open one. A
//! later start finds the place taken, writes what it was started with to it and
//! ends before it logs or opens anything ([`handed_over`], cad-app's
//! `main`). What is written is a line: the link, the file's whole path, or
//! nothing; on Linux a second line, the token the desktop gave that start to
//! come forward with (Wayland's `XDG_ACTIVATION_TOKEN`), so the open app's
//! window comes forward with it ([`take_token`]): a Wayland window may not
//! raise itself. A link heard goes where macOS's go, a file is opened as File ›
//! Open opens one ([`take_files`]), and the tick brings the window last used
//! forward ([`take_raise`]).
//!
//! Only a packaged app keeps to one (the installed folder,
//! `cad_kernel::launcher::packaged_dir`): one run from the source tree
//! never hands itself to an installed one, nor stops an installed one
//! starting. On macOS none of this runs but the files' queue: the Finder hands
//! a file to the open app (a double-click, Open With, a file dropped on its
//! Dock icon) as a `file://` URL through gpui's hook
//! (`pdm_join::opened`), which puts its path here ([`open_later`]), and the tick opens it as it opens a later start's.

/// Hands `said` (a link of the app's own, a file's whole path, or nothing: only
/// a wish to come forward) to the app already open, when one is: true, and the
/// caller ends. False when this is the first, which listens from now on for
/// those started after it, or where nothing of this runs. Before logging
/// starts, so a copy that only hands over writes nothing.
pub fn handed_over(said: Option<&str>) -> bool {
    #[cfg(any(windows, target_os = "linux"))]
    {
        if cad_kernel::launcher::packaged_dir().is_some() {
            return imp::handed_over(said);
        }
    }
    let _ = said;
    false
}

/// Whether another start asked for the app to come forward since the tick
/// last asked: the window last used is raised.
pub fn take_raise() -> bool {
    RAISE.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// The token the desktop gave the last start that asked, to bring the window
/// forward with (Linux's Wayland): taken once, as a token is good for one
/// raise.
pub fn take_token() -> Option<String> {
    TOKEN.lock().ok()?.take()
}

/// The files later starts were given since the tick last asked, to open.
pub fn take_files() -> Vec<std::path::PathBuf> {
    match FILES.lock() {
        Ok(mut f) if !f.is_empty() => std::mem::take(&mut *f),
        _ => Vec::new(),
    }
}

/// The path a `file://` URL names (`file:///home/me/a%20b.vola`), its `%XX`
/// bytes decoded: `None` for one naming another computer. Linux's paths are
/// bytes, so a name in any encoding comes through. A Linux desktop starts the
/// app with one (the desktop file's `%u`, cad-app's `main`); macOS's
/// Finder hands one to the open app (`pdm_join::opened`).
pub fn file_url_path(url: &str) -> Option<std::path::PathBuf> {
    let rest = url.strip_prefix("file://")?;
    // `file:///…` and `file://localhost/…` are this computer's
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (
            bytes[i],
            bytes.get(i + 1).copied(),
            bytes.get(i + 2).copied(),
        ) {
            (b'%', Some(h), Some(l)) if hex(h).is_some() && hex(l).is_some() => {
                out.push((hex(h)? * 16 + hex(l)?) as u8);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    #[cfg(unix)]
    let path = std::path::PathBuf::from(
        <std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(out),
    );
    #[cfg(not(unix))]
    let path = std::path::PathBuf::from(String::from_utf8_lossy(&out).into_owned());
    Some(path)
}

/// A file the system asked the open app to open (macOS's Finder,
/// `pdm_join::opened`): opened at the next tick as a later start's is
/// ([`take_files`]). macOS brings the app forward itself.
pub(crate) fn open_later(path: std::path::PathBuf) {
    if let Ok(mut f) = FILES.lock() {
        f.push(path);
    }
}

static RAISE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static TOKEN: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static FILES: std::sync::Mutex<Vec<std::path::PathBuf>> = std::sync::Mutex::new(Vec::new());

/// What a later start says, as the open app takes it: its first line a link
/// of the app's own, which goes where macOS's go, or a file's path, which is
/// opened; its second, where there is one, the token to come forward with.
/// Anything said brings the app forward.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn heard(message: &str) {
    let mut lines = message.lines();
    let said = lines.next().unwrap_or_default().trim();
    if said.starts_with(concat!(cad_brand::app_id!(), "://")) {
        crate::pdm_join::opened(vec![said.to_owned()]);
    } else if !said.is_empty()
        && let Ok(mut f) = FILES.lock()
    {
        f.push(said.into());
    }
    if let Some(token) = lines.next().map(str::trim).filter(|t| !t.is_empty())
        && let Ok(mut t) = TOKEN.lock()
    {
        *t = Some(token.to_owned());
    }
    RAISE.store(true, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::io::{Read as _, Write as _};
    use std::os::windows::ffi::OsStrExt as _;
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _};
    use std::time::{Duration, Instant};

    type Handle = *mut c_void;
    const INVALID_HANDLE_VALUE: Handle = -1isize as Handle;
    const PIPE_ACCESS_INBOUND: u32 = 0x0000_0001;
    const FILE_FLAG_FIRST_PIPE_INSTANCE: u32 = 0x0008_0000;
    // byte mode, blocking, this computer's clients alone
    const PIPE_REJECT_REMOTE_CLIENTS: u32 = 0x0000_0008;
    const ERROR_FILE_NOT_FOUND: i32 = 2;
    const ERROR_PIPE_BUSY: i32 = 231;
    const ERROR_PIPE_CONNECTED: i32 = 535;
    const ASFW_ANY: u32 = u32::MAX;
    /// More than a link is ever: what is past it is not read.
    const MOST: u64 = 16 * 1024;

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
        fn DisconnectNamedPipe(pipe: Handle) -> i32;
        fn WaitNamedPipeW(name: *const u16, timeout_ms: u32) -> i32;
        fn GetNamedPipeServerProcessId(pipe: Handle, pid: *mut u32) -> i32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn AllowSetForegroundWindow(pid: u32) -> i32;
    }

    /// The pipe's name: this user's, as pipes are named for the whole computer.
    fn name() -> String {
        let user = std::env::var("USERNAME").unwrap_or_default();
        format!(r"\\.\pipe\{}-{user}", cad_brand::app_id!())
    }

    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s).encode_wide().chain([0]).collect()
    }

    pub fn handed_over(said: Option<&str>) -> bool {
        let name = name();
        // the first to make it is the open app; once in a while the open one
        // ends between a try and the next, and this one is the first
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until {
            if let Some(pipe) = first(&name) {
                // a handle is a number to the thread: the pipe is this
                // process's for its whole life
                let pipe = pipe as usize;
                std::thread::Builder::new()
                    .name("single-instance".into())
                    .spawn(move || listen(pipe))
                    .ok();
                return false;
            }
            match tell(&name, said) {
                Ok(()) => return true,
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                    // another start is being heard: its turn first
                    let w = wide(&name);
                    // SAFETY: a NUL-ended name, read during the call alone.
                    unsafe { WaitNamedPipeW(w.as_ptr(), 1000) };
                }
                Err(e) if e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND) => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                // an open app that does not answer: this one starts beside it
                // rather than not at all
                Err(_) => return false,
            }
        }
        false
    }

    /// The pipe, made as the first of its name: `None` where another app made
    /// it already.
    fn first(name: &str) -> Option<Handle> {
        let w = wide(name);
        // SAFETY: a NUL-ended name, read during the call alone; no security
        // attributes (the default: this user writes, others only read).
        let pipe = unsafe {
            CreateNamedPipeW(
                w.as_ptr(),
                PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_REJECT_REMOTE_CLIENTS,
                1,
                0,
                MOST as u32,
                0,
                std::ptr::null_mut(),
            )
        };
        (pipe != INVALID_HANDLE_VALUE).then_some(pipe)
    }

    /// Writes `said` (an empty line for only coming forward) to the open app,
    /// first letting it come in front of this one, which the system allows
    /// since a person just started this one.
    fn tell(name: &str, said: Option<&str>) -> std::io::Result<()> {
        let mut pipe = std::fs::OpenOptions::new().write(true).open(name)?;
        let mut pid = ASFW_ANY;
        // SAFETY: the pipe's own handle, open for the call; `pid` is written.
        unsafe {
            if GetNamedPipeServerProcessId(pipe.as_raw_handle() as Handle, &mut pid) == 0 {
                pid = ASFW_ANY;
            }
            AllowSetForegroundWindow(pid);
        }
        pipe.write_all(format!("{}\n", said.unwrap_or_default()).as_bytes())?;
        pipe.flush()
    }

    /// Hears each later start in turn, for as long as the app runs: one
    /// connection, its line, then the pipe free for the next.
    fn listen(pipe: usize) {
        let pipe = pipe as Handle;
        loop {
            // SAFETY: the pipe this process made and keeps for its life.
            let connected = unsafe { ConnectNamedPipe(pipe, std::ptr::null_mut()) } != 0
                || std::io::Error::last_os_error().raw_os_error() == Some(ERROR_PIPE_CONNECTED);
            if connected {
                // SAFETY: borrowed as a file to read; never closed by it.
                let file = std::mem::ManuallyDrop::new(unsafe {
                    std::fs::File::from_raw_handle(pipe as _)
                });
                let mut said = Vec::new();
                let _ = (&*file).take(MOST).read_to_end(&mut said);
                super::heard(&String::from_utf8_lossy(&said));
            }
            // SAFETY: as above; the next start may connect after it.
            unsafe { DisconnectNamedPipe(pipe) };
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::fs::{File, OpenOptions, TryLockError};
    use std::io::{Read as _, Write as _};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    /// More than a link and a token ever are: what is past it is not read.
    const MOST: u64 = 16 * 1024;

    /// This user's runtime folder: the user's alone (mode 0700), on this
    /// computer, emptied as the user logs out. Without one (no login session)
    /// nothing of this runs.
    fn folder() -> Option<PathBuf> {
        let dir = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
        (dir.is_absolute() && dir.is_dir()).then_some(dir)
    }

    pub fn handed_over(said: Option<&str>) -> bool {
        let Some(dir) = folder() else {
            return false;
        };
        let lock = dir.join(concat!(cad_brand::app_id!(), ".lock"));
        let socket = dir.join(concat!(cad_brand::app_id!(), ".socket"));
        // the open app holds the lock from before its socket is made until
        // it ends; a start between the two, or as the open one ends, tries
        // again, and once in a while it is the first after all
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until {
            let Ok(file) = OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&lock)
            else {
                return false;
            };
            match file.try_lock() {
                Ok(()) => {
                    listen_first(file, &socket);
                    return false;
                }
                Err(TryLockError::WouldBlock) => {}
                // a folder that takes no locks: this one starts as it would
                // have without any of this
                Err(TryLockError::Error(_)) => return false,
            }
            if tell(&socket, said).is_ok() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    /// This app, holding the lock, is the first: the socket made afresh (one
    /// there is a crashed app's) and heard on a thread that keeps the lock for
    /// as long as the app runs.
    fn listen_first(lock: File, socket: &Path) {
        let _ = std::fs::remove_file(socket);
        if let Ok(listener) = UnixListener::bind(socket) {
            std::thread::Builder::new()
                .name("single-instance".into())
                .spawn(move || {
                    let _lock = lock;
                    listen(listener);
                })
                .ok();
        }
    }

    /// Writes `said` (an empty line for only coming forward) and the token
    /// this start was given to come forward with, if any, to the open app.
    fn tell(socket: &Path, said: Option<&str>) -> std::io::Result<()> {
        let mut stream = UnixStream::connect(socket)?;
        stream.set_write_timeout(Some(Duration::from_secs(2)))?;
        let token = std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default();
        stream.write_all(format!("{}\n{token}\n", said.unwrap_or_default()).as_bytes())?;
        stream.flush()
    }

    /// Hears each later start in turn, for as long as the app runs.
    fn listen(listener: UnixListener) {
        for stream in listener.incoming() {
            let Ok(stream) = stream else {
                continue;
            };
            // a start that connects and says nothing is not waited for
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut said = Vec::new();
            let _ = stream.take(MOST).read_to_end(&mut said);
            super::heard(&String::from_utf8_lossy(&said));
        }
    }
}
