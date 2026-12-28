//! Other processes by their id, on every system: whether one is alive, and
//! stopping one. Unix asks with `kill` (signal 0, TERM); Windows opens the
//! process (kernel32's, which std links: no crate for two calls).

/// Whether process `pid` is alive. One of another user's is (it exists,
/// though it may not be looked at).
#[cfg(unix)]
pub fn alive(pid: u32) -> bool {
    // SAFETY: kill with signal 0 only checks the process exists.
    let r = unsafe { libc::kill(pid as libc::pid_t, 0) };
    r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Asks process `pid` to stop (TERM: it may finish what it does).
#[cfg(unix)]
pub fn stop(pid: u32) {
    // SAFETY: a plain TERM to a process id.
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGTERM);
    }
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    pub type Handle = *mut c_void;
    pub const PROCESS_TERMINATE: u32 = 0x0001;
    pub const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    pub const STILL_ACTIVE: u32 = 259;
    pub const ERROR_ACCESS_DENIED: i32 = 5;
    unsafe extern "system" {
        pub fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        pub fn GetExitCodeProcess(process: Handle, code: *mut u32) -> i32;
        pub fn TerminateProcess(process: Handle, code: u32) -> i32;
        pub fn CloseHandle(handle: Handle) -> i32;
    }
}

/// Whether process `pid` is alive. One of another user's is (it exists,
/// though it may not be opened).
#[cfg(windows)]
pub fn alive(pid: u32) -> bool {
    use win::*;
    // SAFETY: the handle opened is closed before the return.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return std::io::Error::last_os_error().raw_os_error() == Some(ERROR_ACCESS_DENIED);
        }
        let mut code = 0;
        let ok = GetExitCodeProcess(h, &mut code) != 0;
        CloseHandle(h);
        ok && code == STILL_ACTIVE
    }
}

/// Stops process `pid`. Windows has no TERM for a process without a window
/// of its own to close: it is ended.
#[cfg(windows)]
pub fn stop(pid: u32) {
    use win::*;
    // SAFETY: the handle opened is closed before the return.
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if !h.is_null() {
            TerminateProcess(h, 1);
            CloseHandle(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_is_alive_and_one_ended_is_not() {
        assert!(alive(std::process::id()));
        let mut child = if cfg!(windows) {
            std::process::Command::new("cmd")
                .args(["/C", "exit 0"])
                .spawn()
        } else {
            std::process::Command::new("true").spawn()
        }
        .unwrap();
        let pid = child.id();
        child.wait().unwrap();
        assert!(!alive(pid));
    }
}
