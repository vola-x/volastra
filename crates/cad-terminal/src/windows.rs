//! Windows' side of a terminal: which PowerShell is the
//! user's, what a shell started, and whether a program is on the PATH.
//!
//! The shell runs on ConPTY (`alacritty_terminal`'s). A console has no
//! foreground process group as a Unix terminal has, so what runs in it is the
//! program the shell started last that still runs. Bound by hand, as
//! `cad-ui`'s `single_instance` binds its pipe: three calls of
//! kernel32's, no crate for them.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

type Handle = *mut c_void;
const INVALID_HANDLE_VALUE: Handle = -1isize as Handle;
const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;

/// `PROCESSENTRY32W`.
#[repr(C)]
struct Entry {
    size: u32,
    usage: u32,
    pid: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    priority: i32,
    flags: u32,
    exe: [u16; 260],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
    fn Process32FirstW(snapshot: Handle, entry: *mut Entry) -> i32;
    fn Process32NextW(snapshot: Handle, entry: *mut Entry) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
}

/// The program `shell` started last that still runs, by its file's name
/// without `.exe`: `None` while the shell waits for a command. The system
/// lists processes in the order they started.
pub fn started_by(shell: u32) -> Option<String> {
    if shell == 0 {
        return None;
    }
    // SAFETY: asks for a list of the processes; closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return None;
    }
    // SAFETY: a zeroed PROCESSENTRY32W is a valid one, its size set before
    // each call reads it.
    let mut entry: Entry = unsafe { std::mem::zeroed() };
    entry.size = std::mem::size_of::<Entry>() as u32;
    let mut last = None;
    // SAFETY: the snapshot is open, and `entry` is one of its size.
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while more {
        if entry.parent == shell && entry.pid != shell {
            let end = entry.exe.iter().position(|c| *c == 0).unwrap_or(260);
            last = Some(String::from_utf16_lossy(&entry.exe[..end]));
        }
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    // SAFETY: the snapshot made above, closed once.
    unsafe { CloseHandle(snapshot) };
    let exe = last?;
    let name = match exe.len().checked_sub(4) {
        Some(n) if exe[n..].eq_ignore_ascii_case(".exe") => &exe[..n],
        _ => exe.as_str(),
    };
    (!name.is_empty()).then(|| name.to_owned())
}

/// The user's PowerShell, by its whole path: PowerShell 7 (`pwsh`) where it
/// is on the PATH, else the Windows PowerShell every Windows has. Never a
/// bare name, which Windows would look for in the app's folders first.
pub fn powershell() -> String {
    // a program alone: a script of that name cannot be a console's shell
    if let Some(pwsh) = in_path("pwsh", &[".exe"]) {
        return pwsh.to_string_lossy().into_owned();
    }
    let root =
        std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
        .to_string_lossy()
        .into_owned()
}

/// Where `program` is on the PATH, as PowerShell finds a command: with each
/// of PATHEXT's endings, or as a PowerShell script.
pub fn on_path(program: &str) -> Option<PathBuf> {
    let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
    let endings: Vec<&str> = pathext
        .split(';')
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .chain([".PS1"])
        .collect();
    in_path(program, &endings)
}

/// Where `program` is on the PATH with one of `endings`.
fn in_path(program: &str, endings: &[&str]) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .filter(|d| d.is_absolute())
        .find_map(|dir| found_in(&dir, program, endings))
}

fn found_in(dir: &Path, program: &str, endings: &[&str]) -> Option<PathBuf> {
    endings.iter().find_map(|e| {
        let file = dir.join(format!("{program}{}", e.to_ascii_lowercase()));
        file.is_file().then_some(file)
    })
}
