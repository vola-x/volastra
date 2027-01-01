//! A download made ready to install: a folder for each version under the
//! app's own data folder, the file in it, and on macOS and Linux the app
//! unpacked beside it. On Windows the file is the installer itself, which
//! unpacks its own. Nothing here touches the installed app.

use crate::{Result, Version, Why};
use cad_brand::APP;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The folder of every update under `root`, the app's own data folder.
pub fn updates(root: &Path) -> PathBuf {
    root.join("Updates")
}

/// The folder of the update to `version`. A version is letters, digits,
/// dots and dashes, and begins with a digit, so it is one folder's name.
pub fn folder(root: &Path, version: &Version) -> PathBuf {
    updates(root).join(version.to_string())
}

/// What an unpacked release's folder or bundle is called.
pub fn app_name() -> String {
    if cfg!(target_os = "macos") {
        format!("{APP}.app")
    } else {
        APP.to_owned()
    }
}

/// What a download is called in its version's folder. Windows runs it as it
/// is, and tells a program by its extension.
pub fn download_name() -> &'static str {
    if cfg!(windows) {
        "install.exe"
    } else {
        "download"
    }
}

/// Unpacks `archive` (macOS's zip, Linux's tarball) in the folder it is in,
/// with the system's own tools: `ditto` keeps what a bundle's signature
/// covers. The app it holds is answered. Unpacked aside and then moved into
/// place, so a folder with the app's name is a whole one.
pub fn unpack(archive: &Path) -> Result<PathBuf> {
    let dir = archive
        .parent()
        .ok_or_else(|| Why::Unpack(format!("{} is in no folder", archive.display())))?;
    let aside = dir.join("unpacking");
    remove(&aside)?;
    std::fs::create_dir_all(&aside).map_err(Why::io(aside.display()))?;
    let mut command = if cfg!(target_os = "macos") {
        let mut c = Command::new("/usr/bin/ditto");
        c.args(["-x", "-k"]).arg(archive).arg(&aside);
        c
    } else {
        let mut c = Command::new("tar");
        c.arg("-xzf").arg(archive).arg("-C").arg(&aside);
        c
    };
    said(&mut command)?;
    let app = aside.join(app_name());
    // a link to somewhere else is not the app
    if !std::fs::symlink_metadata(&app).is_ok_and(|m| m.is_dir()) {
        return Err(Why::Unpack(format!("no {} in it", app_name())));
    }
    let to = dir.join(app_name());
    remove(&to)?;
    std::fs::rename(&app, &to).map_err(Why::io(to.display()))?;
    remove(&aside)?;
    Ok(to)
}

/// macOS: whether the bundle at `app` is whole, is the app at `installed`
/// and is of `version`. Signed by the developer who signed the installed
/// one, where one did: the signer is read from it, so no name is written
/// here. An installed app no developer signed (ad hoc, as releases are now)
/// takes one signed by anybody or ad hoc, whose signature then says only
/// that nothing in it changed since.
#[cfg(target_os = "macos")]
pub fn check_bundle(app: &Path, installed: &Path, version: &Version) -> Result<()> {
    const NOT_OURS: Why = Why::NotOurs("the new version's signature");
    let mut verify = Command::new("/usr/bin/codesign");
    verify.args(["--verify", "--strict", "--deep"]);
    if let Some(team) = team_of(installed)? {
        verify.arg("-R").arg(format!(
            "=anchor apple generic and certificate leaf[subject.OU] = \"{team}\""
        ));
    }
    said(verify.arg(app)).map_err(|e| {
        log::warn!("the new version's signature: {e}");
        NOT_OURS
    })?;
    let (is, was) = (
        info(app, "CFBundleIdentifier")?,
        info(installed, "CFBundleIdentifier")?,
    );
    if is != was {
        return Err(Why::Unpack(format!("it is {is}, not {was}")));
    }
    let says = info(app, "CFBundleShortVersionString")?;
    if Version::parse(&says).as_ref() != Some(version) {
        return Err(Why::Unpack(format!(
            "it says version {says}, not {version}"
        )));
    }
    Ok(())
}

/// `key` in the Info.plist of the bundle at `app`.
#[cfg(target_os = "macos")]
fn info(app: &Path, key: &str) -> Result<String> {
    let says = said(
        Command::new("/usr/bin/plutil")
            .args(["-extract", key, "raw", "-o", "-"])
            .arg(app.join("Contents/Info.plist")),
    )?;
    Ok(says.trim().to_owned())
}

/// The team that signed the bundle at `app` (`TeamIdentifier=…` as codesign
/// says it, on stderr); none for an ad hoc signature.
#[cfg(target_os = "macos")]
fn team_of(app: &Path) -> Result<Option<String>> {
    let out = Command::new("/usr/bin/codesign")
        .args(["-d", "--verbose=2"])
        .arg(app)
        .output()
        .map_err(Why::io("codesign"))?;
    Ok(String::from_utf8_lossy(&out.stderr)
        .lines()
        .find_map(|l| l.strip_prefix("TeamIdentifier="))
        // put into codesign's requirement: a team's id is letters and digits
        .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_alphanumeric()))
        .map(str::to_owned))
}

/// Whether the app unpacked earlier at `app` can be used again. macOS: by its
/// signature, which covers all of it. Elsewhere nothing covers what was
/// unpacked, so only whether its program and its installer are there: the
/// folder is this account's own, as the installed app's is.
#[cfg(unix)]
pub fn sound(app: &Path, installed: &Path, version: &Version) -> bool {
    #[cfg(target_os = "macos")]
    return app.is_dir() && check_bundle(app, installed, version).is_ok();
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (installed, version);
        app.join(cad_brand::APP_ID).is_file() && app.join("install.sh").is_file()
    }
}

/// Writes a file another program or a later start reads: aside, then moved, so
/// it is never read half written.
pub(crate) fn whole(at: &Path, text: &[u8]) -> std::io::Result<()> {
    let aside = at.with_extension("new");
    std::fs::write(&aside, text)?;
    std::fs::rename(&aside, at)
}

/// Removes the folder under `root` of every version `keep` does not say to
/// keep: a download no longer wanted, or the version installed since. Only
/// folders named as a version are looked at.
pub fn tidy(root: &Path, keep: impl Fn(&Version) -> bool) {
    let Ok(dir) = std::fs::read_dir(updates(root)) else {
        return;
    };
    for e in dir.filter_map(|e| e.ok()) {
        let ours = e.file_type().is_ok_and(|t| t.is_dir())
            && e.file_name()
                .to_str()
                .and_then(Version::parse)
                .is_some_and(|v| !keep(&v));
        if ours && let Err(why) = std::fs::remove_dir_all(e.path()) {
            log::warn!("{} was not removed: {why}", e.path().display());
        }
    }
}

/// Runs a command to its end: what it printed, or what it said was wrong.
fn said(command: &mut Command) -> Result<String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let out = command
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(Why::io(&name))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let why = String::from_utf8_lossy(&out.stderr);
    Err(Why::Unpack(format!("{name}: {}", why.trim())))
}

fn remove(folder: &Path) -> Result<()> {
    match std::fs::remove_dir_all(folder) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Why::io(folder.display())(e)),
        _ => Ok(()),
    }
}
