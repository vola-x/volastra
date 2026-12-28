//! The org's store: files in
//! folders on a NAS or any disk, in the [`layout`](crate::layout), which
//! the server never reads. A marker at its root names it, so a client never
//! writes into another org's store or a folder taken for one.
//!
//! Written once: a version's file goes into its folder once and is never
//! changed after; only a file found to differ from its hash is put back,
//! the bad one kept beside it for whoever wants to see what happened.
//! Folders of versions never committed are moved aside into
//! `.swept/<ms>/` rather than removed, and removed after [`SWEPT_KEPT`]: a
//! server restored from an older backup would call its newest versions
//! unknown, and their files must outlive that mistake.

use crate::files::{self, Copied};
use crate::layout::{Layout, file_name_for};
use crate::{Error, Result};
use cad_words::pdm_client::store as words;
use pdm_protocol::{
    BranchId, DeviceId, FileRef, ItemId, ItemKind, Manifest, ProjectId, StoreId, UserId, VersionId,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The file at a store's root that names it.
pub const MARKER: &str = concat!(cad_brand::pdm_id!(), "-store.json");
/// Beside each version's file: its commit, so the store alone can rebuild
/// the server's index.
pub const RECORD: &str = "version.json";
/// Where swept folders wait before they go.
pub const SWEPT: &str = ".swept";
/// How long swept folders wait.
pub const SWEPT_KEPT: Duration = Duration::from_secs(30 * 86_400);

#[derive(Serialize, Deserialize)]
struct Marker {
    store: StoreId,
}

/// A version as committed, kept beside its file ([`RECORD`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub item: ItemId,
    pub project: ProjectId,
    pub kind: ItemKind,
    pub version: VersionId,
    pub branch: BranchId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<VersionId>,
    /// The version of another branch merged into it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merged: Option<VersionId>,
    pub file: FileRef,
    pub manifest: Manifest,
    pub message: String,
    pub by: UserId,
    pub device: DeviceId,
}

#[derive(Clone, Debug)]
pub struct Store {
    layout: Layout,
    id: StoreId,
}

/// A version's file in the store, against its hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    Good,
    Missing,
    Differs(FileRef),
}

impl Store {
    /// The store at `root`, which its marker must name `id` (the org's,
    /// `Me.org.store`).
    pub fn open(root: impl Into<PathBuf>, id: StoreId) -> Result<Store> {
        let root = root.into();
        if !root.is_dir() {
            return Err(Error::StoreAway(root));
        }
        let bytes = match fs::read(root.join(MARKER)) {
            Ok(b) => b,
            Err(e) if e.kind() == ErrorKind::NotFound => return Err(Error::NotAStore(root)),
            Err(e) => {
                return Err(Error::io(
                    words::the_store_at_root_cannot_be(&root.display()).to_string(),
                )(e));
            }
        };
        let marker: Marker =
            serde_json::from_slice(&bytes).map_err(|_| Error::NotAStore(root.clone()))?;
        if marker.store != id {
            return Err(Error::WrongStore(root));
        }
        Ok(Store {
            layout: Layout::new(root),
            id,
        })
    }

    /// Makes `root` the store `id`: a new or empty folder (hidden files and
    /// a NAS's own folders aside), or one that is that store already.
    pub fn create(root: impl Into<PathBuf>, id: StoreId) -> Result<Store> {
        let root = root.into();
        match Store::open(&root, id) {
            Err(Error::NotAStore(_) | Error::StoreAway(_)) => {}
            done => return done,
        }
        let what = || words::the_store_at_root_cannot_be_2(&root.display()).to_string();
        fs::create_dir_all(&root).map_err(Error::io(what()))?;
        for e in fs::read_dir(&root).map_err(Error::io(what()))? {
            let e = e.map_err(Error::io(what()))?;
            let name = e.file_name();
            let name = name.to_string_lossy();
            if !(name.starts_with('.') || name.starts_with('@') || name.starts_with('#')) {
                return Err(Error::NotEmpty(root));
            }
        }
        let marker = serde_json::to_vec_pretty(&Marker { store: id }).expect("a marker writes");
        files::write(&root.join(MARKER), &marker).map_err(Error::io(what()))?;
        Store::open(root, id)
    }

    pub fn id(&self) -> StoreId {
        self.id
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Whether the store can be read now (a share may be unmounted).
    pub fn reachable(&self) -> bool {
        self.layout.root().join(MARKER).is_file()
    }

    /// Writes `src` as `version`'s file, once, named for its engine's files
    /// as `src` is (`layout::file_name_for`): a file there already must be
    /// the same. Answers its hash.
    pub fn put(&self, item: ItemId, version: VersionId, src: &Path) -> Result<FileRef> {
        self.put_as(item, version, file_name_for(src), src)
    }

    /// Writes `src` as `name` in `version`'s folder, once.
    pub fn put_as(
        &self,
        item: ItemId,
        version: VersionId,
        name: &str,
        src: &Path,
    ) -> Result<FileRef> {
        let dst = self.layout.version(item, version).join(name);
        let what = || words::src_cannot_be_written_to_the(&src.display()).to_string();
        if dst.exists() {
            let there = files::hash(&dst).map_err(Error::io(what()))?;
            let mine = files::hash(src).map_err(Error::io(what()))?;
            return if there == mine {
                Ok(there)
            } else {
                Err(Error::WriteOnce(dst))
            };
        }
        let (Copied::Done(r) | Copied::Differs(r)) =
            files::copy(src, &dst, None).map_err(Error::io(what()))?;
        files::read_only(&dst);
        Ok(r)
    }

    /// An output's file (`outputs.set` not yet told of it): written as
    /// `put_as` does, but a different one there already is an orphan of an
    /// attempt that stopped before the server recorded it (a re-made STEP
    /// or PDF differs, their writers put the time in), replaced.
    pub fn put_unrecorded(
        &self,
        item: ItemId,
        version: VersionId,
        name: &str,
        src: &Path,
    ) -> Result<FileRef> {
        let dst = self.layout.version(item, version).join(name);
        if dst.exists() {
            let what = || words::src_cannot_be_written_to_the(&src.display()).to_string();
            let there = files::hash(&dst).map_err(Error::io(what()))?;
            let mine = files::hash(src).map_err(Error::io(what()))?;
            if there == mine {
                return Ok(there);
            }
            files::writable(&dst).map_err(Error::io(what()))?;
            std::fs::remove_file(&dst).map_err(Error::io(what()))?;
        }
        self.put_as(item, version, name, src)
    }

    /// Writes a version's record beside its file, once.
    pub fn put_record(&self, r: &Record) -> Result<()> {
        let dst = self.layout.version(r.item, r.version).join(RECORD);
        let bytes = serde_json::to_vec_pretty(r).expect("a record writes");
        if let Ok(there) = fs::read(&dst) {
            return if there == bytes {
                Ok(())
            } else {
                Err(Error::WriteOnce(dst))
            };
        }
        files::write(&dst, &bytes).map_err(Error::io(
            words::dst_cannot_be_written_to_the(&dst.display()).to_string(),
        ))?;
        files::read_only(&dst);
        Ok(())
    }

    /// The record kept beside a version's file, if there is one.
    pub fn record(&self, item: ItemId, version: VersionId) -> Option<Record> {
        let bytes = fs::read(self.layout.version(item, version).join(RECORD)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Removes a version's folder this computer wrote whose commit the
    /// server refused: nothing refers to it.
    pub fn forget(&self, item: ItemId, version: VersionId) -> Result<()> {
        let dir = self.layout.version(item, version);
        match files::remove_all(&dir) {
            Err(e) if e.kind() != ErrorKind::NotFound => {
                return Err(Error::io(
                    words::dir_cannot_be_removed(&dir.display()).to_string(),
                )(e));
            }
            _ => {}
        }
        // only if empty
        let _ = fs::remove_dir(self.layout.item(item));
        Ok(())
    }

    /// What the store holds as `version`'s file, against `want`.
    pub fn check(&self, item: ItemId, version: VersionId, want: &FileRef) -> Result<Check> {
        let path = self.layout.file(item, version);
        match files::hash(&path) {
            Ok(r) if r == *want => Ok(Check::Good),
            Ok(r) => Ok(Check::Differs(r)),
            Err(e) if e.kind() == ErrorKind::NotFound && self.reachable() => Ok(Check::Missing),
            Err(e) => Err(Error::io(
                words::path_cannot_be_read(&path.display()).to_string(),
            )(e)),
        }
    }

    /// Puts `good`, a copy hashing as `want`, back as `version`'s file,
    /// named as `good` is. A file there that differs is kept beside it as
    /// `item.vola.bad-<ms>` (its own name and when); answers where, or
    /// none when the store's was missing or is good now (another computer
    /// put it back first).
    pub fn put_back(
        &self,
        item: ItemId,
        version: VersionId,
        good: &Path,
        want: &FileRef,
    ) -> Result<Option<PathBuf>> {
        let what = || {
            words::version_cannot_be_put_back(&self.layout.file(item, version).display())
                .to_string()
        };
        if files::hash(good).map_err(Error::io(what()))? != *want {
            return Err(Error::BadFile {
                item,
                version,
                path: good.to_path_buf(),
            });
        }
        let kept = match self.check(item, version, want)? {
            Check::Good => return Ok(None),
            Check::Missing => None,
            Check::Differs(_) => {
                let bad = self.layout.file(item, version);
                let name = bad
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let kept = bad.with_file_name(format!("{name}.bad-{}", now_ms()));
                fs::rename(&bad, &kept).map_err(Error::io(what()))?;
                Some((kept, bad))
            }
        };
        let dst = self.layout.file_from(item, version, good);
        match files::copy(good, &dst, Some(want)) {
            Ok(Copied::Done(_)) => {
                files::read_only(&dst);
                Ok(kept.map(|(k, _)| k))
            }
            // `good` changed under us, or the copy failed: leave the store
            // as it was found
            failed => {
                if let Some((k, bad)) = &kept {
                    let _ = fs::rename(k, bad);
                }
                match failed {
                    Err(e) => Err(Error::io(what())(e)),
                    Ok(_) => Err(Error::BadFile {
                        item,
                        version,
                        path: good.to_path_buf(),
                    }),
                }
            }
        }
    }

    /// Moves versions' folders aside into one `.swept/<ms>/`, and an item's
    /// folder left empty with them.
    pub fn sweep(&self, versions: &[(ItemId, VersionId)]) -> Result<()> {
        if versions.is_empty() {
            return Ok(());
        }
        let batch = self.layout.root().join(SWEPT).join(now_ms().to_string());
        let what = || {
            words::THE_STORES_UNUSED_FOLDERS_CANNOT_BE
                .text()
                .to_string()
        };
        for &(item, version) in versions {
            let from = self.layout.version(item, version);
            let to = batch.join(item.0.to_string()).join(version.0.to_string());
            fs::create_dir_all(to.parent().expect("a swept folder's item"))
                .map_err(Error::io(what()))?;
            fs::rename(&from, &to).map_err(Error::io(what()))?;
            // only if empty
            let _ = fs::remove_dir(self.layout.item(item));
        }
        Ok(())
    }

    /// Removes swept folders older than `kept`; answers how many sweeps.
    pub fn empty_swept(&self, kept: Duration) -> Result<usize> {
        let dir = self.layout.root().join(SWEPT);
        let Ok(entries) = fs::read_dir(&dir) else {
            return Ok(0);
        };
        let now = now_ms();
        let mut n = 0;
        for e in entries.flatten() {
            let Some(at) = e.file_name().to_str().and_then(|s| s.parse::<u64>().ok()) else {
                continue;
            };
            if now.saturating_sub(at) > kept.as_millis() as u64 {
                files::remove_all(&e.path())
                    .map_err(Error::io(words::A_SWEPT_FOLDER_CANNOT_BE_REMOVED.text()))?;
                n += 1;
            }
        }
        Ok(n)
    }

    /// The temporary files of copies that never finished, in versions'
    /// folders, begun more than `age` ago.
    pub fn stale_temps(&self, age: Duration) -> Result<Vec<PathBuf>> {
        let mut out = Vec::new();
        for (_, _, dir) in self.versions()? {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for e in entries.flatten() {
                if files::temp_age(&e.path()).is_some_and(|a| a > age) {
                    out.push(e.path());
                }
            }
        }
        Ok(out)
    }

    /// Every version's folder in the store.
    pub fn versions(&self) -> Result<Vec<(ItemId, VersionId, PathBuf)>> {
        self.layout.versions().map_err(Error::io(
            words::the_store_at_root_cannot_be(&self.layout.root().display()).to_string(),
        ))
    }
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("pdm-store-{name}-{}", uuid::Uuid::now_v7()))
    }

    fn file(dir: &Path, bytes: &[u8]) -> PathBuf {
        fs::create_dir_all(dir).unwrap();
        let p = dir.join(format!("f-{}", uuid::Uuid::now_v7()));
        fs::write(&p, bytes).unwrap();
        p
    }

    #[test]
    fn an_unrecorded_output_left_by_an_attempt_is_replaced() {
        let root = dir("orphan");
        let id = StoreId::new();
        fs::create_dir_all(&root).unwrap();
        let store = Store::create(&root, id).unwrap();
        let (item, version) = (
            ItemId(uuid::Uuid::now_v7()),
            VersionId(uuid::Uuid::now_v7()),
        );
        let first = file(&root.join("src"), b"made at noon");
        let again = file(&root.join("src"), b"made at one");
        store.put_as(item, version, "Pump A.step", &first).unwrap();
        // written once: a different one is refused as such
        assert!(matches!(
            store.put_as(item, version, "Pump A.step", &again),
            Err(Error::WriteOnce(_))
        ));
        // not recorded yet: the stopped attempt's is replaced
        let r = store
            .put_unrecorded(item, version, "Pump A.step", &again)
            .unwrap();
        assert_eq!(r, crate::files::hash(&again).unwrap());
        let at = store.layout().version(item, version).join("Pump A.step");
        assert_eq!(fs::read(&at).unwrap(), b"made at one");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_store_is_its_markers() {
        let root = dir("marker");
        let id = StoreId::new();
        assert!(matches!(Store::open(&root, id), Err(Error::StoreAway(_))));
        fs::create_dir_all(&root).unwrap();
        assert!(matches!(Store::open(&root, id), Err(Error::NotAStore(_))));
        fs::write(root.join(".DS_Store"), b"").unwrap();
        Store::create(&root, id).unwrap();
        Store::create(&root, id).unwrap();
        Store::open(&root, id).unwrap();
        assert!(matches!(
            Store::open(&root, StoreId::new()),
            Err(Error::WrongStore(_))
        ));
        assert!(matches!(
            Store::create(&root, StoreId::new()),
            Err(Error::WrongStore(_))
        ));
        let other = dir("full");
        file(&other, b"someone's");
        assert!(matches!(Store::create(&other, id), Err(Error::NotEmpty(_))));
        files::remove_all(&root).unwrap();
        files::remove_all(&other).unwrap();
    }

    #[test]
    fn a_version_is_written_once() {
        let root = dir("once");
        let s = Store::create(&root, StoreId::new()).unwrap();
        let (item, version) = (ItemId::new(), VersionId::new());
        let src = file(&root.join("in"), b"version one");
        let r = s.put(item, version, &src).unwrap();
        assert_eq!(
            fs::read(s.layout().file(item, version)).unwrap(),
            b"version one"
        );
        // the same again is no change
        assert_eq!(s.put(item, version, &src).unwrap(), r);
        let other = file(&root.join("in"), b"something else");
        assert!(matches!(
            s.put(item, version, &other),
            Err(Error::WriteOnce(_))
        ));
        assert_eq!(s.check(item, version, &r).unwrap(), Check::Good);
        files::remove_all(&root).unwrap();
    }

    #[test]
    fn a_bad_file_is_put_back_and_kept_beside() {
        let root = dir("back");
        let s = Store::create(&root, StoreId::new()).unwrap();
        let (item, version) = (ItemId::new(), VersionId::new());
        let good = file(&root.join("in"), b"the real one");
        let r = s.put(item, version, &good).unwrap();
        let path = s.layout().file(item, version);
        files::writable(&path).unwrap();
        fs::write(&path, b"overwritten by hand").unwrap();
        assert!(matches!(
            s.check(item, version, &r).unwrap(),
            Check::Differs(_)
        ));
        let kept = s.put_back(item, version, &good, &r).unwrap().unwrap();
        assert_eq!(fs::read(&kept).unwrap(), b"overwritten by hand");
        assert_eq!(s.check(item, version, &r).unwrap(), Check::Good);
        // good already: nothing to do
        assert_eq!(s.put_back(item, version, &good, &r).unwrap(), None);
        // a copy that is not good is refused, and the store left alone
        let wrong = file(&root.join("in"), b"not it");
        assert!(matches!(
            s.put_back(item, version, &wrong, &r),
            Err(Error::BadFile { .. })
        ));
        fs::remove_file(s.layout().file(item, version)).unwrap();
        assert_eq!(s.check(item, version, &r).unwrap(), Check::Missing);
        assert_eq!(s.put_back(item, version, &good, &r).unwrap(), None);
        assert_eq!(s.check(item, version, &r).unwrap(), Check::Good);
        files::remove_all(&root).unwrap();
    }

    #[test]
    fn swept_folders_wait_before_they_go() {
        let root = dir("sweep");
        let s = Store::create(&root, StoreId::new()).unwrap();
        let (item, v1, v2) = (ItemId::new(), VersionId::new(), VersionId::new());
        let src = file(&root.join("in"), b"bytes");
        s.put(item, v1, &src).unwrap();
        s.put(item, v2, &src).unwrap();
        s.sweep(&[(item, v1)]).unwrap();
        assert!(!s.layout().version(item, v1).exists());
        assert!(s.layout().version(item, v2).exists());
        s.sweep(&[(item, v2)]).unwrap();
        assert!(
            !s.layout().item(item).exists(),
            "an emptied item's folder goes"
        );
        assert_eq!(s.versions().unwrap().len(), 0);
        assert_eq!(s.empty_swept(SWEPT_KEPT).unwrap(), 0);
        std::thread::sleep(Duration::from_millis(5));
        assert!(s.empty_swept(Duration::ZERO).unwrap() >= 1);
        assert!(fs::read_dir(root.join(SWEPT)).unwrap().next().is_none());
        files::remove_all(&root).unwrap();
    }
}
