//! Why a file could not be written, in the app's words.
//!
//! The engine's adapter says it of its saves and exports; the mock kernel
//! and the app's own writes (a drawing's export) say it here, the same
//! way: a read-only folder, a full disk and a missing folder each read as
//! what they are, never one "could not be saved" for all of them. The
//! sentences start with a capital and end without a full stop: a toast's
//! detail as they are, a status line's clause after a colon ([`clause`]).

use cad_words::kernel::written as words;
use std::io::ErrorKind;
use std::path::Path;

/// A path as the user reads it: `~` for the home folder (macOS and Linux;
/// Windows names a folder whole, `~` meaning nothing there).
pub fn shown(path: &Path) -> String {
    // by the path's parts: /Users/ab is not under /Users/a
    if cfg!(unix)
        && let Some(home) = std::env::home_dir().filter(|h| !h.as_os_str().is_empty())
        && let Ok(rest) = path.strip_prefix(&home)
    {
        return if rest.as_os_str().is_empty() {
            "~".into()
        } else {
            format!("~/{}", rest.display())
        };
    }
    path.display().to_string()
}

/// The nearest folder of `path` that is there (its own, else the one it
/// would be made in), or the file standing where a folder should.
fn nearest(path: &Path) -> Option<&Path> {
    let mut at = path.parent()?;
    loop {
        if at.exists() {
            return Some(at);
        }
        at = at.parent()?;
    }
}

/// Why writing `path` failed with `e`, in the app's words. What the error
/// says comes first (a full disk, a read-only disk), then what the folder
/// and the file show now: a file in the way of a folder, the file locked,
/// the folder read-only. The system's own words when nothing explains it.
pub fn why_not_written(path: &Path, e: &std::io::Error) -> cad_words::Text {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    match e.kind() {
        ErrorKind::StorageFull => return words::THE_DISK_IS_FULL.into(),
        ErrorKind::QuotaExceeded => return words::YOUR_SHARE_OF_THE_DISK_IS.into(),
        ErrorKind::ReadOnlyFilesystem => return words::THE_DISK_IS_READ_ONLY.into(),
        ErrorKind::InvalidFilename => return words::name_is_not_a_name_a(&name),
        ErrorKind::IsADirectory => return words::a_folder_is_named_name_there(&name),
        _ => {}
    }
    if path.is_dir() {
        return words::a_folder_is_named_name_there(&name);
    }
    if let Some(near) = nearest(path) {
        if !near.is_dir() {
            return words::near_is_a_file_not_a(shown(near));
        }
        let read_only = |p: &Path| std::fs::metadata(p).is_ok_and(|m| m.permissions().readonly());
        if read_only(path) {
            return words::name_is_locked_or_read_only(&name);
        }
        if e.kind() == ErrorKind::PermissionDenied {
            // EPERM (1) where the permissions let it be written: a file
            // locked in the Finder, or the system's privacy settings
            // keeping the app out of the folder (macOS' Files and Folders)
            if e.raw_os_error() == Some(1) && !read_only(near) {
                return if path.exists() {
                    words::name_is_locked_or_read_only(&name)
                } else {
                    words::volastra_may_not_write_in_near(shown(near))
                };
            }
            return words::the_folder_near_is_read_only(shown(near));
        }
    }
    // the system's own sentence, in its language
    cad_words::Text::verbatim(e.to_string())
}

/// A sentence of [`why_not_written`]'s (or the engine's) as a clause after
/// a colon: "Part1 was not saved: the folder ~/Parts is read-only". Only
/// an opening article is lowered; a name stays as it is.
pub fn clause(sentence: &str) -> String {
    let first = sentence.split_whitespace().next().unwrap_or("");
    if matches!(first, "The" | "A" | "An" | "Its" | "Your" | "There") {
        let mut c = sentence.chars();
        match c.next() {
            Some(f) => f.to_lowercase().chain(c).collect(),
            None => String::new(),
        }
    } else {
        sentence.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn scratch(name: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("cad-written-{name}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A read-only folder, a read-only file and a file in the way of a
    /// folder each say what they are; a full disk is the error's.
    #[cfg(unix)]
    #[test]
    fn a_failed_write_says_why() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("why");
        let denied = std::io::Error::from(ErrorKind::PermissionDenied);
        // the folder read-only
        let ro = dir.join("ro");
        std::fs::create_dir(&ro).unwrap();
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
        let why = why_not_written(&ro.join("Part1.vola"), &denied);
        assert!(
            why.starts_with("The folder ") && why.ends_with("ro is read-only"),
            "{why}"
        );
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
        // the file read-only
        let file = dir.join("Part1.vola");
        std::fs::write(&file, "x").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
        assert_eq!(
            why_not_written(&file, &denied),
            "Part1.vola is locked or read-only"
        );
        // a file where a folder should be
        let why = why_not_written(&file.join("x.step"), &denied);
        assert!(why.ends_with("Part1.vola is a file, not a folder"), "{why}");
        // what the error says
        let full = std::io::Error::from(ErrorKind::StorageFull);
        assert_eq!(
            why_not_written(&dir.join("a.step"), &full),
            "The disk is full"
        );
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_opening_article_is_lowered_after_a_colon() {
        assert_eq!(
            clause("The folder ~/Parts is read-only"),
            "the folder ~/Parts is read-only"
        );
        assert_eq!(clause("Part1.vola is locked"), "Part1.vola is locked");
        assert_eq!(clause(""), "");
    }
}
