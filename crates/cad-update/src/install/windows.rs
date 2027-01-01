//! Windows' install: the release's own installer (Inno Setup,
//! `scripts/release/windows.iss`) run over the installed folder, which is
//! copied first ([`super::kept`]).

use super::{Cannot, Place, Plan, kept};
use crate::{Result, Why};
use std::ffi::OsString;
use std::io::Error;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Not ended with the console or the process that started it.
const DETACHED_PROCESS: u32 = 0x0000_0008;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

/// The installed app whose program is `exe`: a folder the installer made,
/// which its uninstaller beside the program says.
pub fn installed(exe: &Path) -> Result<PathBuf, Cannot> {
    let app = exe
        .parent()
        .filter(|d| d.join("unins000.exe").is_file())
        .ok_or(Cannot::NotInstalled)?;
    // a folder's own attributes do not say whether this account may write in
    // it: asked by writing
    let asked = app.join(".may-write");
    std::fs::write(&asked, b"").map_err(|_| Cannot::NotWritable)?;
    let _ = std::fs::remove_file(&asked);
    Ok(app.to_owned())
}

fn program(app: &Path) -> PathBuf {
    app.join(format!("{}.exe", cad_brand::APP))
}

/// Starts the installed version's program on the plan at `at`, from its copy:
/// the installed one's file could not be replaced while it runs.
pub(super) fn spawn(_: &Plan, at: &Path) -> Result<()> {
    let exe = program(&kept::folder(at.parent().unwrap_or(Path::new(""))));
    let mut c = Command::new(&exe);
    c.arg(super::FLAG).arg(at);
    apart(&mut c);
    c.spawn().map_err(Why::io(exe.display()))?;
    Ok(())
}

/// This system's way.
pub struct System;

impl Place for System {
    fn put(&self, plan: &Plan, dir: &Path) -> std::io::Result<()> {
        let installer = || {
            let argument = |name: &str, path: &Path| {
                let mut a = OsString::from(name);
                a.push(path);
                a
            };
            // SILENT shows its progress and asks nothing. The shortcuts
            // there stay; one the person removed is not made again.
            let s = Command::new(&plan.staged)
                .args([
                    "/SILENT",
                    "/SUPPRESSMSGBOXES",
                    "/NORESTART",
                    "/SHORTCUTS=no",
                ])
                .arg(argument("/DIR=", &plan.installed))
                .arg(argument("/LOG=", &dir.join("install.log")))
                .status()?;
            if s.success() {
                Ok(())
            } else {
                Err(Error::other(format!("the installer: {s}")))
            }
        };
        kept::put(installer, &kept::folder(dir), &plan.installed)
    }

    // Settings' list of apps goes on saying the new version's number until
    // the next update
    fn back(&self, plan: &Plan, dir: &Path) -> std::io::Result<()> {
        kept::back(&kept::folder(dir), &plan.installed)
    }

    fn open(&self, app: &Path, files: &[PathBuf]) -> std::io::Result<()> {
        let mut c = Command::new(program(app));
        // it takes one at its start
        c.args(files.first()).current_dir(app);
        apart(&mut c);
        c.spawn().map(|_| ())
    }
}

fn apart(c: &mut Command) {
    c.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
}

type Handle = *mut std::ffi::c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn WaitForSingleObject(h: Handle, milliseconds: u32) -> u32;
    fn CloseHandle(h: Handle) -> i32;
}

/// Whether process `pid` runs.
pub(super) fn runs(pid: u32) -> bool {
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const WAIT_TIMEOUT: u32 = 258;
    const ERROR_ACCESS_DENIED: i32 = 5;
    // SAFETY: the handle is checked, asked without waiting and closed once
    unsafe {
        let h = OpenProcess(SYNCHRONIZE, 0, pid);
        if h.is_null() {
            // there, but another account's
            return Error::last_os_error().raw_os_error() == Some(ERROR_ACCESS_DENIED);
        }
        let r = WaitForSingleObject(h, 0);
        CloseHandle(h);
        r == WAIT_TIMEOUT
    }
}
