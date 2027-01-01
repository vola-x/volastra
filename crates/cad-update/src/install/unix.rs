//! macOS's and Linux's install: two folders exchanged in one step.

use super::{Cannot, Place, Plan};
use crate::{Result, Why};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The installed app whose program is `exe`, when it can be replaced.
pub fn installed(exe: &Path) -> Result<PathBuf, Cannot> {
    let app = if cfg!(target_os = "macos") {
        exe.ancestors()
            .nth(3)
            .filter(|a| a.extension().is_some_and(|x| x == "app"))
    } else {
        // where install.sh puts it, and nowhere else: its desktop file and
        // the link in ~/.local/bin name that folder
        exe.parent()
            .filter(|d| d.ends_with(Path::new(".local/lib").join(cad_brand::APP_ID)))
    }
    .ok_or(Cannot::NotInstalled)?;
    if app
        .components()
        .any(|c| c.as_os_str() == "AppTranslocation")
    {
        return Err(Cannot::Translocated);
    }
    let parent = app.parent().ok_or(Cannot::NotInstalled)?;
    if !writable(app) || !writable(parent) {
        return Err(Cannot::NotWritable);
    }
    Ok(app.to_owned())
}

/// Its program, in the app at `app`.
fn program(app: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        app.join("Contents/MacOS").join(cad_brand::APP)
    } else {
        app.join(cad_brand::APP_ID)
    }
}

/// Starts the new version's program on the plan at `at`.
pub(super) fn spawn(plan: &Plan, at: &Path) -> Result<()> {
    let exe = program(&plan.staged);
    let mut c = Command::new(&exe);
    c.arg(super::FLAG).arg(at);
    apart(&mut c);
    c.spawn().map_err(Why::io(exe.display()))?;
    Ok(())
}

/// This system's way: the folders exchanged, the old one where the new one
/// was until the new one has opened.
pub struct System;

impl Place for System {
    fn put(&self, plan: &Plan, _: &Path) -> std::io::Result<()> {
        exchange(&plan.staged, &plan.installed)?;
        settle(&plan.installed);
        Ok(())
    }

    fn back(&self, plan: &Plan, dir: &Path) -> std::io::Result<()> {
        self.put(plan, dir)
    }

    fn open(&self, app: &Path, files: &[PathBuf]) -> std::io::Result<()> {
        open(app, files)
    }

    fn opened(&self, plan: &Plan) {
        if let Err(e) = std::fs::remove_dir_all(&plan.staged) {
            log::warn!("{} was not removed: {e}", plan.staged.display());
        }
    }
}

/// After an exchange. Linux: the version's own install.sh, run where it now
/// is, which leaves the folder as it is and brings the desktop file, the
/// icons and the files' types up to date. macOS reads them in the bundle.
fn settle(app: &Path) {
    if cfg!(target_os = "macos") {
        return;
    }
    let script = app.join("install.sh");
    match Command::new(&script).stdin(Stdio::null()).output() {
        Ok(o) if o.status.success() => {}
        Ok(o) => log::warn!(
            "{}: {}",
            script.display(),
            String::from_utf8_lossy(&o.stderr).trim()
        ),
        Err(e) => log::warn!("{}: {e}", script.display()),
    }
}

/// Opens the app at `app`, as a person would: nothing of this process's is
/// passed on to it but `files`.
fn open(app: &Path, files: &[PathBuf]) -> std::io::Result<()> {
    if cfg!(target_os = "macos") {
        // `-n`: Launch Services may still count the app that just ended
        let mut c = Command::new("/usr/bin/open");
        c.arg("-n").arg("-a").arg(app).args(files);
        let s = c.status()?;
        return if s.success() {
            Ok(())
        } else {
            Err(std::io::Error::other(format!("open: {s}")))
        };
    }
    let mut c = Command::new(program(app));
    // it takes one at its start
    c.args(files.first());
    apart(&mut c);
    c.spawn().map(|_| ())
}

/// `c` started on its own: not ended with this process's group, nothing
/// read or written through it.
fn apart(c: &mut Command) {
    use std::os::unix::process::CommandExt;
    c.process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
}

/// Whether process `pid` runs.
pub(super) fn runs(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // 0 and below name groups of processes, never one
    if pid <= 0 {
        return false;
    }
    // SAFETY: signal 0 sends nothing; it asks whether the process is there
    let there = unsafe { libc::kill(pid, 0) } == 0;
    // there, but another account's
    there || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

fn writable(path: &Path) -> bool {
    let Some(p) = c_path(path) else { return false };
    // SAFETY: `p` ends in a NUL and lives through the call
    unsafe { libc::access(p.as_ptr(), libc::W_OK) == 0 }
}

fn c_path(path: &Path) -> Option<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(path.as_os_str().as_bytes()).ok()
}

/// Exchanges two folders in one step: there is never a moment without an
/// installed app, whatever stops the computer. On two volumes, `new` is
/// copied beside `installed` first and exchanged from there.
fn exchange(new: &Path, installed: &Path) -> std::io::Result<()> {
    match swap(new, installed) {
        Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {}
        r => return r,
    }
    let name = installed.file_name().unwrap_or_default().to_string_lossy();
    let beside = installed.with_file_name(format!(".{name}.new"));
    let gone = |p: &Path| match std::fs::remove_dir_all(p) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    };
    gone(&beside)?;
    copy(new, &beside)?;
    if let Err(e) = swap(&beside, installed) {
        let _ = gone(&beside);
        return Err(e);
    }
    // the other one where the plan has it, to be put back from there
    if let Err(e) = gone(new).and_then(|()| copy(&beside, new)) {
        // there would be nothing to put back: undone, and said as not done
        swap(&beside, installed)?;
        let _ = gone(&beside);
        return Err(e);
    }
    // the copy is where the plan has it: what is left here is only room taken
    if let Err(e) = gone(&beside) {
        log::warn!("{} was not removed: {e}", beside.display());
    }
    Ok(())
}

/// A folder copied whole, its links and a bundle's signature kept.
fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut c = if cfg!(target_os = "macos") {
        Command::new("/usr/bin/ditto")
    } else {
        let mut c = Command::new("cp");
        c.arg("-a");
        c
    };
    let out = c.arg(from).arg(to).stdin(Stdio::null()).output()?;
    if out.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    Err(std::io::Error::other(why))
}

fn swap(a: &Path, b: &Path) -> std::io::Result<()> {
    let bad = || std::io::Error::from(std::io::ErrorKind::InvalidInput);
    let (a, b) = (c_path(a).ok_or_else(bad)?, c_path(b).ok_or_else(bad)?);
    // SAFETY: both end in a NUL and live through the call
    #[cfg(target_os = "macos")]
    let r = unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) };
    // SAFETY: as above; by the system call, which every C library has
    #[cfg(target_os = "linux")]
    let r = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            a.as_ptr(),
            libc::AT_FDCWD,
            b.as_ptr(),
            libc::RENAME_EXCHANGE,
        )
    };
    if r == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}
