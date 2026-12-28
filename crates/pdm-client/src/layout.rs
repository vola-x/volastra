//! Where an item's files go, the same in the store and in every cache:
//!
//!
//! ```text
//! <root>/<item id>/<version id>/item.vola
//!                              /version.json   (the store's: the commit, to rebuild from)
//!                              /thumbnail.png  (256 px, for lists)
//!                              /picture.png    (1024 px, for the item's own page)
//!                              /features.json  (a part's features as the engine read them, to compare)
//!                              /held.json      (a cache's: what it took in)
//!                              /item.vola.bad-<ms>  (a bad file put back)
//! <root>/<item id>/<branch id>/item.vola      (a cache's: a branch's head,
//!                             /head.json        or the working copy of one locked here)
//!                             /thumbnail.png    (a working copy's, drawn at each save;
//!                             /picture.png       never uploaded)
//! <root>/<item id>/main/item.vola             (a cache's: main, the latest Production release)
//! ```
//!
//! The file inside always has one name, so a rename in the PDM moves
//! nothing, and every folder is two below the root, so one item links
//! another as `../../<item>/<version>/item.vola` ([`link`]), or follows
//! main or a branch as `../../<item>/main/item.vola` ([`link_head`]), from
//! anywhere. Folders whose names are not ids are not versions (the store's
//! marker, its swept folders, a cache's heads of main).
//!
//! That name is the engine's files' (`item.vola`): a version keeps it in the
//! store and in every cache,
//! so a link resolves alike everywhere. A version FreeCAD's engine wrote
//! before it was retired (`item.FCStd`) is still found
//! ([`RETIRED_FILE`]), only so the app refuses it in words rather than
//! saying it is missing; nothing makes one.

use pdm_protocol::{Follow, ItemId, VersionId};
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// A version's file: the app's, whatever it holds, one name for a part,
/// an assembly or a drawing (cad-brand's `store_ext!`): the links
/// between items name it, so it stays as it is when the documents' own
/// extensions change (one per kind now). The app opens
/// it by what it holds.
pub const FILE: &str = concat!("item.", cad_brand::store_ext!());
/// Every name a version's file has: the engine's alone since FreeCAD's
/// engine was retired.
pub const FILES: [&str; 1] = [FILE];
/// The name FreeCAD's engine gave a version's file before it was retired: found by [`file_in`] where it is all there is, so
/// opening it is refused with the app's sentence; never made.
pub const RETIRED_FILE: &str = "item.FCStd";
/// A version's thumbnail beside it, as its manifest says.
pub const THUMBNAIL: &str = "thumbnail.png";
/// Its large picture, as its manifest says.
pub const PICTURE: &str = "picture.png";
/// A part version's features as the engine read them at its commit: what Compare reads instead of opening the file.
pub const FEATURES: &str = "features.json";
/// The folder in a cache of the sub-assemblies older versions followed, each
/// laid out as its user had it (`cad-ui`'s `pdm_as_it_was`).
pub const AS_IT_WAS: &str = "as-it-was";
/// The record beside a file of what it used, as it was (`cad_files::as_it_was`).
pub const BESIDE: &str = "as-it-was.json";
/// Main's folder in an item's.
pub const MAIN: &str = "main";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    root: PathBuf,
}

impl Layout {
    pub fn new(root: impl Into<PathBuf>) -> Layout {
        Layout { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn item(&self, item: ItemId) -> PathBuf {
        self.root.join(item.0.to_string())
    }

    /// A version's folder.
    pub fn version(&self, item: ItemId, version: VersionId) -> PathBuf {
        self.item(item).join(version.0.to_string())
    }

    /// A version's file: as it is named there ([`file_in`]).
    pub fn file(&self, item: ItemId, version: VersionId) -> PathBuf {
        file_in(&self.version(item, version))
    }

    /// The file `version` is to have, made from `src` (a file the app
    /// saved, a copy of a version): named for its engine's files.
    pub fn file_from(&self, item: ItemId, version: VersionId, src: &Path) -> PathBuf {
        self.version(item, version).join(file_name_for(src))
    }

    /// The folder of main's or a branch's head.
    pub fn head(&self, item: ItemId, line: Follow) -> PathBuf {
        self.item(item).join(line_name(line))
    }

    /// Every version folder under the root, as `(item, version, folder)`:
    /// folders named as ids, two deep. A root that cannot be read has none.
    pub fn versions(&self) -> std::io::Result<Vec<(ItemId, VersionId, PathBuf)>> {
        let mut out = Vec::new();
        for item in std::fs::read_dir(&self.root)? {
            let item = item?;
            let Some(item_id) = id_of(&item.path()) else {
                continue;
            };
            if !item.file_type()?.is_dir() {
                continue;
            }
            for version in std::fs::read_dir(item.path())? {
                let version = version?;
                let path = version.path();
                if let Some(v) = id_of(&path)
                    && version.file_type()?.is_dir()
                {
                    out.push((ItemId(item_id), VersionId(v), path));
                }
            }
        }
        Ok(out)
    }
}

/// The version's file in `dir`, a version's folder or a head's: whichever
/// of [`FILES`] is there, else a retired engine's ([`RETIRED_FILE`], for the
/// app to refuse), else [`FILE`] (a file to come, or gone).
pub fn file_in(dir: &Path) -> PathBuf {
    FILES
        .iter()
        .chain([&RETIRED_FILE])
        .map(|f| dir.join(f))
        .find(|p| p.is_file())
        .unwrap_or_else(|| dir.join(FILE))
}

/// The name a version's file made from `src` takes: the one of [`FILES`]
/// with its extension, in any case (`Bracket.vola`: `item.vola`),
/// else [`FILE`].
pub fn file_name_for(src: &Path) -> &'static str {
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("");
    FILES
        .into_iter()
        .find(|f| {
            f.rsplit_once('.')
                .is_some_and(|(_, x)| x.eq_ignore_ascii_case(ext))
        })
        .unwrap_or(FILE)
}

/// Whether `name` is a version's file's (one of [`FILES`]).
pub fn is_file_name(name: &str) -> bool {
    FILES.contains(&name)
}

/// How a file in any version's folder names another item's version: the
/// same relative path under every root (to a version whose file is
/// [`FILE`]).
pub fn link(item: ItemId, version: VersionId) -> PathBuf {
    Path::new("..")
        .join("..")
        .join(item.0.to_string())
        .join(version.0.to_string())
        .join(FILE)
}

/// How a file in any folder follows main or a branch of another item: the
/// same relative path under every root (to a head whose file is [`FILE`]).
pub fn link_head(item: ItemId, line: Follow) -> PathBuf {
    Path::new("..")
        .join("..")
        .join(item.0.to_string())
        .join(line_name(line))
        .join(FILE)
}

fn line_name(line: Follow) -> String {
    match line {
        Follow::Main => MAIN.into(),
        Follow::Branch(b) => b.0.to_string(),
    }
}

/// The id a folder is named as, if it is.
pub fn id_of(path: &Path) -> Option<Uuid> {
    let name = path.file_name()?.to_str()?;
    // only the hyphenated form the layout writes, so nothing else is taken
    // for an item's folder
    if name.len() != 36 {
        return None;
    }
    Uuid::parse_str(name).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_resolves_from_any_version_folder_under_any_root() {
        let (a, va) = (ItemId::new(), VersionId::new());
        let (p, vp) = (ItemId::new(), VersionId::new());
        for root in ["/store", "/Users/someone/cache/x"] {
            let l = Layout::new(root);
            let from = l.version(a, va);
            let resolved = normalise(&from.join(link(p, vp)));
            assert_eq!(resolved, l.file(p, vp));
            for line in [Follow::Main, Follow::Branch(pdm_protocol::BranchId::new())] {
                let resolved = normalise(&from.join(link_head(p, line)));
                assert_eq!(resolved, l.head(p, line).join(FILE));
            }
        }
    }

    /// A version's file is named as the engine's files are, and found by that name.
    #[test]
    fn a_versions_file_is_named_as_the_engines_files() {
        assert_eq!(file_name_for(Path::new("/w/Bracket.vola")), "item.vola");
        assert_eq!(file_name_for(Path::new("/w/item.vola")), "item.vola");
        assert_eq!(file_name_for(Path::new("/w/Bracket.VOLA")), FILE);
        assert_eq!(file_name_for(Path::new("/w/Bracket")), FILE);
        assert!(FILES.iter().all(|f| is_file_name(f)));
        assert!(!is_file_name("item.vola.bad-1") && !is_file_name("Bracket.vola"));

        let dir = std::env::temp_dir().join(format!("pdm-layout-{}", Uuid::now_v7()));
        let l = Layout::new(&dir);
        let (i, v) = (ItemId::new(), VersionId::new());
        // none there: the name a file to come is looked for by
        assert_eq!(l.file(i, v), l.version(i, v).join(FILE));
        let made = l.file_from(i, v, Path::new("/w/Bracket.vola"));
        assert_eq!(made, l.version(i, v).join("item.vola"));
        std::fs::create_dir_all(l.version(i, v)).unwrap();
        std::fs::write(&made, b"x").unwrap();
        assert_eq!(l.file(i, v), made, "found by its own name");
        assert_eq!(file_in(&l.version(i, v)), made);
        // a version FreeCAD's engine wrote: found, for the app to refuse
        let (i2, v2) = (ItemId::new(), VersionId::new());
        std::fs::create_dir_all(l.version(i2, v2)).unwrap();
        let old = l.version(i2, v2).join(RETIRED_FILE);
        std::fs::write(&old, b"x").unwrap();
        assert_eq!(l.file(i2, v2), old);
        assert!(!is_file_name(RETIRED_FILE), "never made");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_folders_named_as_ids_are_the_layouts() {
        let id = Uuid::now_v7();
        assert_eq!(id_of(Path::new(&format!("/r/{id}"))), Some(id));
        assert_eq!(id_of(Path::new(&format!("/r/{}", id.simple()))), None);
        assert_eq!(id_of(Path::new("/r/.swept")), None);
        assert_eq!(
            id_of(Path::new(&format!("/r/{}", crate::store::MARKER))),
            None
        );
    }

    /// `a/b/../c` as `a/c`, without touching the disk.
    fn normalise(p: &Path) -> PathBuf {
        let mut out = PathBuf::new();
        for c in p.components() {
            match c {
                std::path::Component::ParentDir => {
                    out.pop();
                }
                c => out.push(c),
            }
        }
        out
    }
}
