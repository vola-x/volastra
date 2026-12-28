//! What a committed file used, as it was.
//!
//! A file names a model it follows by a path whose file is replaced as the
//! model moves on (`paths`), so an older version of an assembly or a drawing,
//! read as it lies, shows its models as they are now. Beside such a version a
//! record says where each model is as the version had it, and an open of the
//! version, by itself or used in something, reads them there. A file being
//! worked on has none, and goes on following.
//!
//! The record names files alone; which versions they are is for whoever
//! writes it (`cad-ui`'s `pdm_as_it_was`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The record beside a version's file.
pub const BESIDE: &str = "as-it-was.json";

/// A version's record, each path relative to the folder it is in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AsItWas {
    /// The files the version names, each with where it is as the version had
    /// it.
    pub moved: Vec<(String, String)>,
    /// The version's own file, where this is a copy of it laid out for
    /// another's record: an assembly as an older drawing of it had it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub real: Option<String>,
    /// The release it is as, where it was released.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<String>,
    /// Some of what it had could not be fetched: read again next time.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub partly: bool,
}

impl AsItWas {
    /// The record in `folder`, where there is one.
    pub fn of(folder: &Path) -> Option<AsItWas> {
        serde_json::from_slice(&std::fs::read(folder.join(BESIDE)).ok()?).ok()
    }

    /// Writes it in `folder`, whole or not at all, whoever else writes it.
    pub fn write(&self, folder: &Path) -> std::io::Result<()> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let new = folder.join(format!("{BESIDE}.{}-{n}", std::process::id()));
        std::fs::write(&new, serde_json::to_vec(self)?)?;
        std::fs::rename(&new, folder.join(BESIDE))
    }
}

/// Where the files that a file in `folder` names are as it had them, by where
/// it names them: none for a file with no record beside it.
pub fn moved(folder: &Path) -> BTreeMap<PathBuf, PathBuf> {
    let at = |rel: &str| crate::paths::resolve(folder, rel);
    let record = AsItWas::of(folder).unwrap_or_default();
    (record.moved.iter())
        .map(|(was, is)| (at(was), at(is)))
        .collect()
}

/// The version's own file, for a copy of it laid out for another's record;
/// any other path as it is.
pub fn real(path: &Path) -> PathBuf {
    let of = |folder: &Path| {
        let rel = AsItWas::of(folder)?.real?;
        Some(crate::paths::resolve(folder, &rel))
    };
    path.parent().and_then(of).unwrap_or_else(|| path.into())
}
