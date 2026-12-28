//! Files as the PDM sees them: bytes with a SHA-256 ([`FileRef`]), copied
//! through a temporary file beside the destination and renamed into place
//! only when whole and, when asked, only when they hash as they should. A
//! copy that stops halfway leaves a temporary file, never a wrong one;
//! temporary files are named with a UUIDv7, so a sweep can tell their age
//! from their name ([`temp_age`]).

use pdm_protocol::FileRef;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use uuid::Uuid;

const CHUNK: usize = 1 << 20;
const TEMP: &str = ".tmp";

/// `path`'s hash and size.
pub fn hash(path: &Path) -> io::Result<FileRef> {
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0; CHUNK];
    let mut size = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        size += n as u64;
    }
    Ok(file_ref(h, size))
}

/// What a copy found: the file as it hashed, and whether it is now at the
/// destination.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Copied {
    /// At the destination, hashing as asked (or as it does, when nothing
    /// was asked).
    Done(FileRef),
    /// Not as asked: nothing was written to the destination.
    Differs(FileRef),
}

/// Copies `src` to `dst` through a temporary file beside it, hashing what
/// it reads; with `want`, renames it into place only when it hashes so.
/// Folders on the way are made.
pub fn copy(src: &Path, dst: &Path, want: Option<&FileRef>) -> io::Result<Copied> {
    copy_with(src, dst, want, &mut |_| true)
}

/// [`copy`], telling `moved` each run of bytes as it goes (a transfer's
/// progress), and stopping, nothing left of the copy,
/// where it answers false: nobody waits for it any more.
pub fn copy_with(
    src: &Path,
    dst: &Path,
    want: Option<&FileRef>,
    moved: &mut dyn FnMut(u64) -> bool,
) -> io::Result<Copied> {
    if let Some(dir) = dst.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = temp_beside(dst);
    let got = match write_hashed(src, &tmp, moved) {
        Ok(got) => got,
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
    };
    if want.is_some_and(|w| *w != got) {
        let _ = fs::remove_file(&tmp);
        return Ok(Copied::Differs(got));
    }
    // a destination left read-only by an earlier copy is replaced too
    if dst.exists() {
        let _ = writable(dst);
    }
    if let Err(e) = fs::rename(&tmp, dst) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(Copied::Done(got))
}

/// `bytes` written to `dst` through a temporary file beside it.
pub fn write(dst: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = dst.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = temp_beside(dst);
    let done = (|| {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        fs::rename(&tmp, dst)
    })();
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

fn write_hashed(src: &Path, tmp: &Path, moved: &mut dyn FnMut(u64) -> bool) -> io::Result<FileRef> {
    let mut from = File::open(src)?;
    let mut to = File::create(tmp)?;
    let mut h = Sha256::new();
    let mut buf = vec![0; CHUNK];
    let mut size = 0u64;
    loop {
        let n = from.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        to.write_all(&buf[..n])?;
        size += n as u64;
        if !moved(n as u64) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "stopped"));
        }
    }
    to.sync_all()?;
    Ok(file_ref(h, size))
}

fn file_ref(h: Sha256, size: u64) -> FileRef {
    let sha256 = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    FileRef { sha256, size }
}

/// `.<name>.<uuidv7>.tmp` beside `path`.
fn temp_beside(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!(".{name}.{}{TEMP}", Uuid::now_v7().simple()))
}

/// How long ago a temporary file of [`copy`]'s or [`write`]'s was begun,
/// from its name; none for any other file.
pub fn temp_age(path: &Path) -> Option<Duration> {
    let name = path.file_name()?.to_str()?;
    let stem = name.strip_prefix('.')?.strip_suffix(TEMP)?;
    let (_, id) = stem.rsplit_once('.')?;
    age(Uuid::try_parse(id).ok()?)
}

/// How long ago a UUIDv7 was made, by the clock of the computer that made
/// it; none for an id of another kind.
pub fn age(id: Uuid) -> Option<Duration> {
    let (secs, nanos) = id.get_timestamp()?.to_unix();
    let made = SystemTime::UNIX_EPOCH + Duration::new(secs, nanos);
    Some(SystemTime::now().duration_since(made).unwrap_or_default())
}

/// Makes a file read-only: versions are never changed after. Some shares
/// take no permissions; a failure here costs nothing but the guard.
pub fn read_only(path: &Path) {
    let set = fs::metadata(path).and_then(|m| {
        let mut p = m.permissions();
        p.set_readonly(true);
        fs::set_permissions(path, p)
    });
    if let Err(e) = set {
        log::debug!("{} stays writable: {e}", path.display());
    }
}

/// Makes a read-only file writable again (to be replaced or removed).
pub fn writable(path: &Path) -> io::Result<()> {
    let mut p = fs::metadata(path)?.permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.set_mode(p.mode() | 0o200);
    }
    #[cfg(not(unix))]
    {
        #[allow(clippy::permissions_set_readonly_false)]
        p.set_readonly(false);
    }
    fs::set_permissions(path, p)
}

/// Removes a folder and everything in it, read-only files too.
pub fn remove_all(dir: &Path) -> io::Result<()> {
    for e in fs::read_dir(dir)? {
        let e = e?;
        let path = e.path();
        if e.file_type()?.is_dir() {
            remove_all(&path)?;
        } else {
            let _ = writable(&path);
            fs::remove_file(&path)?;
        }
    }
    fs::remove_dir(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pdm-files-{name}-{}", Uuid::now_v7()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_hash_is_sha256_in_lowercase_hex() {
        let d = dir("hash");
        let f = d.join("a");
        fs::write(&f, b"abc").unwrap();
        let r = hash(&f).unwrap();
        assert_eq!(
            r.sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(r.size, 3);
        remove_all(&d).unwrap();
    }

    #[test]
    fn a_copy_not_as_asked_writes_nothing() {
        let d = dir("copy");
        let (src, dst) = (d.join("src"), d.join("deep/er/dst"));
        fs::write(&src, b"the file").unwrap();
        let good = hash(&src).unwrap();
        let wrong = FileRef {
            sha256: "0".repeat(64),
            size: 8,
        };
        assert_eq!(
            copy(&src, &dst, Some(&wrong)).unwrap(),
            Copied::Differs(good.clone())
        );
        assert!(!dst.exists());
        assert_eq!(
            fs::read_dir(dst.parent().unwrap()).unwrap().count(),
            0,
            "no temporary file left"
        );
        assert_eq!(
            copy(&src, &dst, Some(&good)).unwrap(),
            Copied::Done(good.clone())
        );
        read_only(&dst);
        // replacing a read-only file
        fs::write(&src, b"another").unwrap();
        assert!(matches!(copy(&src, &dst, None).unwrap(), Copied::Done(_)));
        assert_eq!(fs::read(&dst).unwrap(), b"another");
        remove_all(&d).unwrap();
        assert!(!d.exists());
    }

    #[test]
    fn a_temporary_files_age_is_in_its_name() {
        let p = temp_beside(Path::new("/s/i/v/item.vola"));
        assert!(temp_age(&p).unwrap() < Duration::from_secs(5));
        assert_eq!(temp_age(Path::new("/s/i/v/item.vola")), None);
        assert_eq!(age(Uuid::nil()), None);
        let old = Uuid::new_v7(uuid::Timestamp::from_unix(uuid::NoContext, 1_000_000, 0));
        assert!(age(old).unwrap() > Duration::from_secs(86_400 * 365));
    }
}
