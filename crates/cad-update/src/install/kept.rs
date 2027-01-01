//! A copy of the installed version, kept while a new one is put over it by an
//! installer, and put back when the new one does not open. Windows' way
//! (`windows`), written with nothing of Windows' so that it can be tried on
//! any system.

use super::until;
use std::io::{Error, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Where the copy is, in the updates' folder `dir`. Not a version's name, so
/// tidying versions away leaves it.
pub fn folder(dir: &Path) -> PathBuf {
    dir.join("before")
}

/// Copies the app at `installed` to `kept`. One there already is this
/// session's, since each start of the app removes it ([`forget`]).
pub fn keep(installed: &Path, kept: &Path) -> Result<()> {
    if kept.is_dir() {
        return Ok(());
    }
    // aside, then renamed: a folder there is a whole one
    let aside = kept.with_extension("new");
    gone(&aside)?;
    copy(installed, &aside)?;
    std::fs::rename(&aside, kept)
}

/// Removes the copy under `dir`: the version now open has no need of it.
pub fn forget(dir: &Path) {
    if let Err(e) = gone(&folder(dir)) {
        // the installer may still be ending, run from there: the next start
        // tries again
        log::info!("the version before was not removed: {e}");
    }
}

/// Runs an installer over the app at `installed`. When it fails it may have
/// replaced some of the files, so the copy at `kept` is put back.
pub fn put(install: impl FnOnce() -> Result<()>, kept: &Path, installed: &Path) -> Result<()> {
    if !kept.is_dir() {
        return Err(Error::other("no copy of the version installed"));
    }
    install().map_err(|why| match back(kept, installed) {
        Ok(()) => why,
        Err(e) => Error::other(format!("{why}; and the old one not put back: {e}")),
    })
}

/// Puts the copy at `kept` in the place of the app at `installed`; the copy
/// stays, as the program doing this runs from it.
pub fn back(kept: &Path, installed: &Path) -> Result<()> {
    let name = installed.file_name().unwrap_or_default().to_string_lossy();
    let new = installed.with_file_name(format!("{name}.before"));
    let bad = installed.with_file_name(format!("{name}.failed"));
    gone(&new)?;
    gone(&bad)?;
    copy(kept, &new)?;
    if installed.exists() {
        renamed(installed, &bad)?;
    }
    if let Err(e) = renamed(&new, installed) {
        if bad.is_dir() {
            renamed(&bad, installed)?;
        }
        return Err(e);
    }
    if let Err(e) = gone(&bad) {
        log::warn!("{} was not removed: {e}", bad.display());
    }
    Ok(())
}

/// Renames a folder, tried for a few seconds: on Windows a program just
/// ended, or a virus scanner, may still hold a file in it.
fn renamed(from: &Path, to: &Path) -> Result<()> {
    let mut last = Ok(());
    until(Duration::from_secs(5), || {
        last = std::fs::rename(from, to);
        last.is_ok()
    });
    last
}

fn copy(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let at = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy(&e.path(), &at)?;
        } else {
            std::fs::copy(e.path(), &at)?;
        }
    }
    Ok(())
}

fn gone(folder: &Path) -> Result<()> {
    match std::fs::remove_dir_all(folder) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
