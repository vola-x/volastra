//! This computer's copies of versions, in the
//! [`layout`](crate::layout) under `<root>/<store id>/`: what is opened is a
//! copy here, checked against its hash when taken in and read-only after.
//! Beside each file `held.json` says what it is ([`Held`]); it is written
//! last, so a copy without one was never finished and does not count.
//!
//! Heads ([`Head`]): main's (the latest Production release) and each
//! followed branch's latest commit, in their own folders, replaced when a
//! newer one comes, so what follows them is never rewritten. A branch locked
//! here has its head as the working copy:
//! the one file the app saves into, writable, never replaced; its work is
//! what differs from the version it stands on. Work that has to leave its
//! folder (its branch unlocked from another computer) is kept in `kept/`,
//! never thrown away. Beside a working copy the app keeps its picture,
//! drawn at each save; it goes whenever the file it
//! was drawn from does (a head set anew, work kept aside).
//!
//! While open the cache is this process's alone (a lock on `.lock`), and
//! `state.json` keeps the last event applied to it, so a restart hears
//! what happened while the app was closed. The one exception is the
//! release outputs helper, a second process the app starts while it holds
//! the lock: it opens the cache shared ([`Cache::open_shared`]), reads it
//! and takes in versions it lacks (each version's folder is written once,
//! through a temporary file renamed into place, its `held.json` last), and
//! is refused all that is the app's: heads, working copies, kept work,
//! forgetting versions and the last event.

use crate::files::{self, Copied};
use crate::layout::{BESIDE, FILES, Layout, PICTURE, THUMBNAIL, file_in, file_name_for};
use crate::{Error, Result};
use cad_words::pdm_client::cache as words;
use pdm_protocol::{BranchId, FileRef, Follow, ItemId, Manifest, StoreId, VersionId};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Beside each file: what the cache took it in as.
pub const HELD: &str = "held.json";
/// Beside each head: which version it is, and whether it is worked on here.
pub const HEAD: &str = "head.json";
/// Beside a working copy saved with only what shows changed, the file's hash as
/// that save left it: still no work ([`only_shown_saved`]).
pub const SHOWN_ONLY: &str = "shown-only.json";
/// Work kept when it had to leave its branch's folder.
pub const KEPT: &str = "kept";
const STATE: &str = "state.json";
const LOCK: &str = ".lock";
/// Who holds the lock, for the one refused it. Beside the lock, not in it: on Windows
/// nobody else can read a file while it is locked.
const HOLDER: &str = ".holder";

/// What never changes of a version, as the server said when it was taken
/// in: enough to check the file and follow what it references without
/// asking again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Held {
    pub item: ItemId,
    pub version: VersionId,
    pub file: FileRef,
    pub manifest: Manifest,
}

/// Main's or a branch's head in the cache.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Head {
    pub item: ItemId,
    pub line: Follow,
    /// The version it is, or (worked on) the one its work stands on.
    pub version: VersionId,
    pub file: FileRef,
    /// The working copy of a branch locked here: the app saves into it.
    pub editing: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct State {
    #[serde(default)]
    seq: Option<u64>,
}

/// A process that holds a cache: its id and the program it runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holder {
    pub pid: u32,
    pub exe: String,
}

#[derive(Clone, Debug)]
pub struct Cache {
    layout: Layout,
    /// Held while any clone lives; none when opened shared.
    _lock: Option<Arc<File>>,
}

impl Cache {
    /// The cache for store `store` under `root` (the app's application
    /// data by default, not a folder the system empties when short of
    /// space).
    pub fn open(root: impl AsRef<Path>, store: StoreId) -> Result<Cache> {
        let dir = root.as_ref().join(store.0.to_string());
        let what = || words::the_cache_at_dir_cannot_be(&dir.display()).to_string();
        fs::create_dir_all(&dir).map_err(Error::io(what()))?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(LOCK))
            .map_err(Error::io(what()))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(Error::CacheInUse(dir)),
            Err(TryLockError::Error(e)) => return Err(Error::io(what())(e)),
        }
        // who holds it, for the one refused it ([`holder`]); a lock that
        // says nothing still locks
        let me = Holder {
            pid: std::process::id(),
            exe: std::env::current_exe()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
        };
        let _ = fs::write(dir.join(HOLDER), format!("{}\n{}\n", me.pid, me.exe));
        Ok(Cache {
            layout: Layout::new(dir),
            _lock: Some(Arc::new(lock)),
        })
    }

    /// Deletes what was downloaded here but the versions of a working copy
    /// being edited, and forgets the heads of branches not being edited,
    /// returning how many versions went (Disconnect… with its files
    /// deleted). Working copies stay: a branch locked here is the person's,
    /// carried on when they sign in.
    pub fn forget_downloads(&self) -> usize {
        let kept: std::collections::HashSet<_> = self
            .heads()
            .into_iter()
            .filter(|h| h.editing)
            .map(|h| (h.item, h.version))
            .collect();
        for h in self.heads().into_iter().filter(|h| !h.editing) {
            let _ = self.drop_head(h.item, h.line);
        }
        let mut n = 0usize;
        for held in self.all() {
            if !kept.contains(&(held.item, held.version))
                && self.forget(held.item, held.version).is_ok()
            {
                n += 1;
            }
        }
        // the same files under other names (plain `remove_dir_all`: making
        // them writable first would make the versions' so)
        let _ = fs::remove_dir_all(self.layout.root().join(crate::layout::AS_IT_WAS));
        n
    }

    /// The lock file of the cache at `dir`: what the process holding it
    /// keeps open.
    pub fn lock_path(dir: impl AsRef<Path>) -> PathBuf {
        dir.as_ref().join(LOCK)
    }

    /// Which process holds the cache at `dir` (what [`Error::CacheInUse`]
    /// names), as it wrote beside the lock when it took it; none when that
    /// cannot be read, or the process is gone (a lock is let go with it).
    pub fn holder(dir: impl AsRef<Path>) -> Option<Holder> {
        let text = fs::read_to_string(dir.as_ref().join(HOLDER)).ok()?;
        let mut lines = text.lines();
        let pid = lines.next()?.trim().parse().ok()?;
        let exe = lines.next().unwrap_or_default().trim().to_owned();
        Some(Holder { pid, exe })
    }

    /// The cache as the app's release outputs helper opens it while the
    /// app holds it: without the lock, to read and to take versions in,
    /// never to change what is the app's (see the module's header).
    pub fn open_shared(root: impl AsRef<Path>, store: StoreId) -> Result<Cache> {
        let dir = root.as_ref().join(store.0.to_string());
        fs::create_dir_all(&dir).map_err(Error::io(
            words::the_cache_at_dir_cannot_be(&dir.display()).to_string(),
        ))?;
        Ok(Cache {
            layout: Layout::new(dir),
            _lock: None,
        })
    }

    /// Opened shared: heads, working copies and the last event are left to
    /// the app.
    pub fn shared(&self) -> bool {
        self._lock.is_none()
    }

    /// What only the cache's own process may do: refused when shared.
    fn own(&self) -> Result<()> {
        match self.shared() {
            true => Err(Error::CacheInUse(self.layout.root().to_path_buf())),
            false => Ok(()),
        }
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// What the cache holds of `version`, when it holds it whole.
    pub fn held(&self, item: ItemId, version: VersionId) -> Option<Held> {
        let dir = self.layout.version(item, version);
        let held: Held = serde_json::from_slice(&fs::read(dir.join(HELD)).ok()?).ok()?;
        (held.item == item && held.version == version && file_in(&dir).is_file()).then_some(held)
    }

    /// Takes in `held`'s file from `src`, which must hash as `held.file`
    /// says; answers its path. A source that differs, or is missing, is
    /// [`Error::BadFile`] and nothing is taken in.
    pub fn take(&self, held: &Held, src: &Path) -> Result<PathBuf> {
        self.take_with(held, src, &mut |_| true)
    }

    /// [`Cache::take`], telling `moved` each run of bytes as it comes;
    /// nothing is taken in where it answers false ([`files::copy_with`]).
    pub fn take_with(
        &self,
        held: &Held,
        src: &Path,
        moved: &mut dyn FnMut(u64) -> bool,
    ) -> Result<PathBuf> {
        if self.held(held.item, held.version).is_some() {
            return Ok(self.layout.file(held.item, held.version));
        }
        // named as it is where it comes from: its engine's
        let dst = self.layout.file_from(held.item, held.version, src);
        let bad = || Error::BadFile {
            item: held.item,
            version: held.version,
            path: src.to_path_buf(),
        };
        match files::copy_with(src, &dst, Some(&held.file), moved) {
            Ok(Copied::Done(_)) => {}
            Ok(Copied::Differs(_)) => return Err(bad()),
            Err(e) if e.kind() == ErrorKind::NotFound && !src.exists() => return Err(bad()),
            Err(e) => {
                return Err(Error::io(
                    words::src_cannot_be_fetched(&src.display()).to_string(),
                )(e));
            }
        }
        files::read_only(&dst);
        let record = serde_json::to_vec_pretty(held).expect("a record writes");
        files::write(&dst.with_file_name(HELD), &record).map_err(Error::io(
            words::dst_cannot_be_written(&dst.display()).to_string(),
        ))?;
        Ok(dst)
    }

    /// Takes in `held`'s file from `part`, a fetch from a served store
    /// checked already against `held.file`: renamed
    /// into place as `name`, read-only, its record last.
    pub fn adopt(&self, held: &Held, part: &Path, name: &str) -> Result<PathBuf> {
        if self.held(held.item, held.version).is_some() {
            let _ = fs::remove_file(part);
            return Ok(self.layout.file(held.item, held.version));
        }
        let dst = self.layout.version(held.item, held.version).join(name);
        let what = || words::dst_cannot_be_written(&dst.display()).to_string();
        if dst.exists() {
            let _ = files::writable(&dst);
        }
        fs::rename(part, &dst).map_err(Error::io(what()))?;
        files::read_only(&dst);
        let record = serde_json::to_vec_pretty(held).expect("a record writes");
        files::write(&dst.with_file_name(HELD), &record).map_err(Error::io(what()))?;
        Ok(dst)
    }

    /// Holds a file put in `held`'s folder by this computer (a commit's
    /// snapshot), once it hashes as `held` says.
    pub fn hold(&self, held: &Held) -> Result<()> {
        let dst = self.layout.file(held.item, held.version);
        if !self.verify(held) {
            return Err(Error::BadFile {
                item: held.item,
                version: held.version,
                path: dst,
            });
        }
        files::read_only(&dst);
        let record = serde_json::to_vec_pretty(held).expect("a record writes");
        files::write(&dst.with_file_name(HELD), &record).map_err(Error::io(
            words::dst_cannot_be_written(&dst.display()).to_string(),
        ))
    }

    /// Whether the cache's own copy still hashes as it should: a disk goes
    /// bad too.
    pub fn verify(&self, held: &Held) -> bool {
        files::hash(&self.layout.file(held.item, held.version)).is_ok_and(|r| r == held.file)
    }

    /// Forgets a version: its copy is gone, to be fetched again.
    pub fn forget(&self, item: ItemId, version: VersionId) -> Result<()> {
        self.own()?;
        let dir = self.layout.version(item, version);
        match files::remove_all(&dir) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(Error::io(
                words::dir_cannot_be_removed(&dir.display()).to_string(),
            )(e)),
            _ => Ok(()),
        }
    }

    /// Every version the cache holds whole.
    pub fn all(&self) -> Vec<Held> {
        let Ok(versions) = self.layout.versions() else {
            return Vec::new();
        };
        versions
            .into_iter()
            .filter_map(|(item, version, _)| self.held(item, version))
            .collect()
    }

    /// Main's or a branch's head, when the cache has it.
    pub fn head(&self, item: ItemId, line: Follow) -> Option<Head> {
        let dir = self.layout.head(item, line);
        let head: Head = serde_json::from_slice(&fs::read(dir.join(HEAD)).ok()?).ok()?;
        (head.item == item && head.line == line && file_in(&dir).is_file()).then_some(head)
    }

    /// A head's file, as it is named there (`layout::file_in`).
    pub fn head_file(&self, item: ItemId, line: Follow) -> PathBuf {
        file_in(&self.layout.head(item, line))
    }

    /// Makes `held` (taken in already) the head of `line`, a working copy
    /// when `editing`; replaces the head there, which must not be one with
    /// work. Answers its file.
    pub fn set_head(&self, held: &Held, line: Follow, editing: bool) -> Result<PathBuf> {
        self.own()?;
        let src = self.layout.file(held.item, held.version);
        // named as the version's file is (its engine's);
        // the head it replaces, of the other engine's, goes
        let dir = self.layout.head(held.item, line);
        let dst = dir.join(file_name_for(&src));
        let what = || words::dst_cannot_be_written(&dst.display()).to_string();
        self.drop_pictures(held.item, line);
        // what the version it stood on was released with goes with it
        if self
            .head(held.item, line)
            .is_some_and(|h| h.version != held.version)
        {
            let _ = fs::remove_file(dir.join(BESIDE));
        }
        for other in FILES.iter().map(|f| dir.join(f)).filter(|f| *f != dst) {
            if other.is_file() {
                let _ = files::writable(&other);
                fs::remove_file(&other).map_err(Error::io(what()))?;
            }
        }
        match files::copy(&src, &dst, Some(&held.file)).map_err(Error::io(what()))? {
            Copied::Done(_) => {}
            Copied::Differs(_) => {
                // the cache's copy went bad: fetched again next time
                self.forget(held.item, held.version)?;
                return Err(Error::BadFile {
                    item: held.item,
                    version: held.version,
                    path: src,
                });
            }
        }
        self.mark(&Head {
            item: held.item,
            line,
            version: held.version,
            file: held.file.clone(),
            editing,
        })?;
        // what was baked of the version it stood on goes, and what was
        // baked of this one comes beside it: a part that
        // follows a line is read from here
        for name in baked_in(&dir) {
            // a link to the version's read-only file: on Unix it goes without
            // making it writable, which would make the version's so too
            #[cfg(not(unix))]
            let _ = files::writable(&dir.join(&name));
            let _ = fs::remove_file(dir.join(&name));
        }
        if let Some(from) = src.parent() {
            for name in baked_in(from) {
                link_or_copy(&from.join(&name), &dir.join(&name));
            }
        }
        Ok(dst)
    }

    /// The baked geometry `name` of `version` (a configuration's or a set's,
    /// `pdm_protocol::is_baked_name`) beside every head of `item` that
    /// stands on that version: a part that follows a
    /// line is read from its head's folder, and finds there what a release
    /// baked of it.
    pub fn baked_beside_heads(&self, item: ItemId, version: VersionId, name: &str) {
        let src = self.layout.version(item, version).join(name);
        if !src.is_file() || !pdm_protocol::is_baked_name(name) {
            return;
        }
        let Ok(dirs) = fs::read_dir(self.layout.item(item)) else {
            return;
        };
        for dir in dirs.flatten().map(|d| d.path()) {
            let Ok(bytes) = fs::read(dir.join(HEAD)) else {
                continue;
            };
            let Ok(head) = serde_json::from_slice::<Head>(&bytes) else {
                continue;
            };
            if head.item == item && head.version == version {
                link_or_copy(&src, &dir.join(name));
            }
        }
    }

    /// Writes what a head is, and makes its file writable only while it is
    /// worked on.
    pub fn mark(&self, head: &Head) -> Result<()> {
        self.own()?;
        let dir = self.layout.head(head.item, head.line);
        let file = file_in(&dir);
        if head.editing {
            files::writable(&file).map_err(Error::io(
                words::file_cannot_be_edited(&file.display()).to_string(),
            ))?;
        } else {
            files::read_only(&file);
        }
        let bytes = serde_json::to_vec_pretty(head).expect("a head writes");
        files::write(&dir.join(HEAD), &bytes).map_err(Error::io(
            words::dir_cannot_be_written(&dir.display()).to_string(),
        ))
    }

    /// Whether a head's file holds work: anything other than the version it
    /// stands on.
    pub fn has_work(&self, head: &Head) -> Result<bool> {
        let file = self.head_file(head.item, head.line);
        let now = files::hash(&file).map_err(Error::io(
            words::file_cannot_be_read(&file.display()).to_string(),
        ))?;
        Ok(now != head.file)
    }

    /// Moves a branch's working copy into `kept/`, named for its item, its
    /// branch and when; answers where. Its head is gone after.
    pub fn keep(&self, head: &Head, branch: BranchId) -> Result<PathBuf> {
        self.own()?;
        let from = self.head_file(head.item, head.line);
        // of its engine's files, as it was
        let ext = from
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or(cad_brand::STORE_EXT);
        let to = self.layout.root().join(KEPT).join(format!(
            "{}-{}-{}.{ext}",
            head.item.0,
            branch.0,
            crate::store::now_ms()
        ));
        let what = || words::from_cannot_be_kept(&from.display()).to_string();
        fs::create_dir_all(to.parent().expect("kept's folder")).map_err(Error::io(what()))?;
        fs::rename(&from, &to).map_err(Error::io(what()))?;
        let _ = fs::remove_file(self.layout.head(head.item, head.line).join(HEAD));
        self.drop_pictures(head.item, head.line);
        Ok(to)
    }

    /// A working copy's picture gone with the file it was drawn from:
    /// none there is no error.
    fn drop_pictures(&self, item: ItemId, line: Follow) {
        let dir = self.layout.head(item, line);
        for name in [THUMBNAIL, PICTURE] {
            let _ = fs::remove_file(dir.join(name));
        }
    }

    /// Forgets a head: its folder, file and all (a deleted branch's). None there is no error.
    pub fn drop_head(&self, item: ItemId, line: Follow) -> Result<()> {
        self.own()?;
        let dir = self.layout.head(item, line);
        match fs::remove_dir_all(&dir) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(Error::io(
                words::dir_cannot_be_removed(&dir.display()).to_string(),
            )(e)),
        }
    }

    /// Every head the cache has.
    pub fn heads(&self) -> Vec<Head> {
        let Ok(items) = fs::read_dir(self.layout.root()) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for item in items.flatten() {
            let Some(id) = crate::layout::id_of(&item.path()) else {
                continue;
            };
            out.extend(self.heads_of(ItemId(id)));
        }
        out
    }

    /// Every head the cache has of `item`.
    pub fn heads_of(&self, item: ItemId) -> Vec<Head> {
        let Ok(lines) = fs::read_dir(self.layout.item(item)) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for line in lines.flatten() {
            let Ok(bytes) = fs::read(line.path().join(HEAD)) else {
                continue;
            };
            if let Ok(h) = serde_json::from_slice::<Head>(&bytes)
                && h.item == item
                && let Some(h) = self.head(h.item, h.line)
            {
                out.push(h);
            }
        }
        out
    }

    /// The branch of `item` whose working copy here was worked on last: saved into, locked or started (its file's time), or
    /// committed (its head's record's: a commit moves the head on and
    /// leaves the file as saved). `None` when it has no working copy here.
    pub fn worked_on(&self, item: ItemId) -> Option<BranchId> {
        let at = |p: PathBuf| fs::metadata(p).and_then(|m| m.modified()).ok();
        self.heads_of(item)
            .into_iter()
            .filter(|h| h.editing)
            .filter_map(|h| {
                let Follow::Branch(b) = h.line else {
                    return None;
                };
                let dir = self.layout.head(item, h.line);
                let when = at(file_in(&dir)).max(at(dir.join(HEAD)));
                Some((when, b))
            })
            .max_by_key(|(when, _)| *when)
            .map(|(_, b)| b)
    }

    /// The last event applied to the cache; none for a new one.
    pub fn seq(&self) -> Option<u64> {
        let bytes = fs::read(self.layout.root().join(STATE)).ok()?;
        serde_json::from_slice::<State>(&bytes).ok()?.seq
    }

    pub fn set_seq(&self, seq: u64) -> Result<()> {
        self.own()?;
        let bytes = serde_json::to_vec(&State { seq: Some(seq) }).expect("a state writes");
        files::write(&self.layout.root().join(STATE), &bytes)
            .map_err(Error::io(words::THE_CACHES_STATE_CANNOT_BE_WRITTEN.text()))
    }
}

/// Marks `file` as saved with only what shows changed since its version.
pub fn note_shown_only(file: &Path) -> std::io::Result<()> {
    let at = files::hash(file)?;
    let folder = file.parent().unwrap_or(file);
    let bytes = serde_json::to_vec(&at).expect("a file's hash writes");
    fs::write(folder.join(SHOWN_ONLY), bytes)
}

/// [`note_shown_only`] for a file saved when it was modified at `saved`,
/// for a big one hashed off the UI thread (a part's): left
/// unnoted where it has been written since, so a later save's changes are
/// never taken for what shows.
pub fn note_shown_only_since(
    file: &Path,
    saved: Option<std::time::SystemTime>,
) -> std::io::Result<()> {
    let modified = || fs::metadata(file).and_then(|m| m.modified()).ok();
    if modified() != saved {
        return Ok(());
    }
    let at = files::hash(file)?;
    if modified() != saved {
        return Ok(());
    }
    let folder = file.parent().unwrap_or(file);
    let bytes = serde_json::to_vec(&at).expect("a file's hash writes");
    fs::write(folder.join(SHOWN_ONLY), bytes)
}

/// Whether `file` is as a save of only what shows left it: a hash that differs
/// from its version's is then no work to commit. Any later save of more changes
/// the hash, and this says no.
pub fn only_shown_saved(file: &Path) -> bool {
    let folder = file.parent().unwrap_or(file);
    let Ok(bytes) = fs::read(folder.join(SHOWN_ONLY)) else {
        return false;
    };
    let Ok(noted) = serde_json::from_slice::<FileRef>(&bytes) else {
        return false;
    };
    files::hash(file).is_ok_and(|now| now == noted)
}

/// The baked geometry files in `dir`, by name.
fn baked_in(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| pdm_protocol::is_baked_name(n))
                .collect()
        })
        .unwrap_or_default()
}

/// `src` at `dst` too, unless there already: a hard link on Unix, else a
/// copy. Elsewhere a read-only file is made writable to be removed, which a
/// link would do to `src` as well.
fn link_or_copy(src: &Path, dst: &Path) {
    if dst.is_file() {
        return;
    }
    #[cfg(unix)]
    if fs::hard_link(src, dst).is_ok() {
        return;
    }
    let _ = fs::copy(src, dst);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        std::env::temp_dir().join(format!("pdm-cache-{}", uuid::Uuid::now_v7()))
    }

    #[test]
    fn a_cache_is_one_processes() {
        let r = root();
        let store = StoreId::new();
        let c = Cache::open(&r, store).unwrap();
        let Err(Error::CacheInUse(dir)) = Cache::open(&r, store) else {
            panic!("opened twice");
        };
        // the one refused hears who has it
        let by = Cache::holder(&dir).unwrap();
        assert_eq!(by.pid, std::process::id());
        assert!(!by.exe.is_empty());
        // another store's is another cache
        Cache::open(&r, StoreId::new()).unwrap();
        drop(c);
        Cache::open(&r, store).unwrap();
        files::remove_all(&r).unwrap();
        // the outputs helper's way in while the app holds it: it reads and
        // takes versions in, and is refused what is the app's
        let shared = Cache::open_shared(&r, store).unwrap();
        assert!(shared.shared());
        assert!(matches!(shared.set_seq(1), Err(Error::CacheInUse(_))));
    }

    #[test]
    fn only_a_file_as_it_should_be_is_taken_in() {
        let r = root();
        let c = Cache::open(&r, StoreId::new()).unwrap();
        fs::create_dir_all(&r).unwrap();
        let src = r.join("src");
        fs::write(&src, b"a version").unwrap();
        let mut held = Held {
            item: ItemId::new(),
            version: VersionId::new(),
            file: files::hash(&src).unwrap(),
            manifest: Manifest::default(),
        };
        assert_eq!(c.held(held.item, held.version), None);
        let good = held.file.clone();
        held.file.sha256 = "0".repeat(64);
        assert!(matches!(c.take(&held, &src), Err(Error::BadFile { .. })));
        assert_eq!(c.held(held.item, held.version), None);
        assert!(matches!(
            c.take(&held, &r.join("missing")),
            Err(Error::BadFile { .. })
        ));
        held.file = good;
        let path = c.take(&held, &src).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"a version");
        assert_eq!(c.held(held.item, held.version), Some(held.clone()));
        assert!(c.verify(&held));
        assert_eq!(c.all(), vec![held.clone()]);
        c.forget(held.item, held.version).unwrap();
        assert!(c.all().is_empty());
        assert_eq!(c.seq(), None);
        c.set_seq(41).unwrap();
        assert_eq!(c.seq(), Some(41));
        drop(c);
        files::remove_all(&r).unwrap();
    }

    /// A working copy's picture (drawn by the app at each save) is of its
    /// file: a commit keeps it, a head set anew or work kept aside takes
    /// it away.
    #[test]
    fn a_working_copy_s_picture_goes_with_its_file() {
        let r = root();
        let c = Cache::open(&r, StoreId::new()).unwrap();
        fs::create_dir_all(&r).unwrap();
        let src = r.join("src");
        fs::write(&src, b"a version").unwrap();
        let held = Held {
            item: ItemId::new(),
            version: VersionId::new(),
            file: files::hash(&src).unwrap(),
            manifest: Manifest::default(),
        };
        c.take(&held, &src).unwrap();
        let line = Follow::Branch(BranchId::new());
        let drawn = |c: &Cache| {
            let dir = c.layout().head(held.item, line);
            for name in [THUMBNAIL, PICTURE] {
                fs::write(dir.join(name), b"png").unwrap();
            }
        };
        let there = |c: &Cache| {
            let dir = c.layout().head(held.item, line);
            [THUMBNAIL, PICTURE].map(|n| dir.join(n).is_file())
        };
        c.set_head(&held, line, true).unwrap();
        drawn(&c);
        // committed: the head says its new version, the file is the same
        let head = c.head(held.item, line).unwrap();
        c.mark(&head).unwrap();
        assert_eq!(there(&c), [true, true]);
        // set anew (locked again on a version moved on, or work put back)
        c.set_head(&held, line, true).unwrap();
        assert_eq!(there(&c), [false, false]);
        // its work kept aside (unlocked from another computer)
        drawn(&c);
        c.keep(&head, BranchId::new()).unwrap();
        assert_eq!(there(&c), [false, false]);
        drop(c);
        files::remove_all(&r).unwrap();
    }
}
