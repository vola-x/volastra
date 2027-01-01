//! The results an open had to build again, kept outside the file.
//!
//! A part saved before the features' rules changed (`cad_features`'
//! `RULES`, `kind_rules`) opens with none of its kept results matching, and
//! builds them all again (they must not show as they
//! were); its file is never written to by opening it ("nothing changes
//! unless the user changed it"), so every open of it built them again, up
//! to minutes on a big part, until it was saved. An open that builds for
//! more than [`WORTH`] keeps what it built here, in a file of
//! `cad-files`' (its features' results alone), named by the file's uid
//! and the save it opened: the next open of that same save reads them into
//! the results before its rebuild, which takes each whose fingerprint
//! matches and builds the rest. Whatever is here can only ever stand in for
//! a build of the same inputs under the same rules: a result whose
//! fingerprint does not match is never used, so an entry out of date or for
//! another file costs a read and nothing else.
//!
//! Each entry is written on a thread of its own from a snapshot (the
//! open's answer does not wait for it), beside its place and renamed onto
//! it. A save lets go of the entry of the save before it. The folder is
//! held to its budget (`Options::results_cache_budget`), the entries read
//! longest ago let go first.
//!
//! A file keeps no failure either, so a feature that fails was tried again at
//! every open: a Shell that cannot be made took a real part minutes to find
//! out, each time, its tab read-only until then. Why each feature of a save
//! failed is kept here as it is saved, and as an open that took long finds it
//! ([`keep_failures`]), and taken only by the very build of
//! the engine that found it: another may build the feature. A feature left out
//! because it does not build without one the user suppressed is such an answer
//! too.

use crate::doc::Doc;
use crate::files::{Snapshot, features_section};
use cad_features::Built as Made;
use cad_features::saved_ids::{SAVED_IDS, SEWN_APART};
use cad_files::{CadFile, Json, Meta};
use cad_model::{BuildError, Built, ObjectId, RebuildReport, Refused, Suppressed};
use cad_words::Text;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

/// How long an open's rebuild takes before what it built is kept: less is
/// built again sooner than it is read.
pub const WORTH: Duration = Duration::from_millis(500);

/// An entry's extension in the folder.
// `results2`: before it, an upgrade could give a feature's pieces each other's
// ids; `results3`: and a Knit join surfaces its file kept apart
const EXTENSION: &str = "results3";

/// A checks entry's: what the checks of a part's bodies' numbers found as
/// a save of it stood, kept for a file that keeps none (`keep_checks`).
// `checks2`: those found before bodies' roles numbered
// every solid
const CHECKS: &str = "checks2";

/// Where an entry keeps which piece of each feature has which id
/// (`Doc::keep_ids`), beside the results that have them.
const IDS: &str = "saved_ids";

/// Where it keeps which Knits keep surfaces apart (`Doc::keep_apart`).
const APART: &str = "sewn_apart";

/// A note the engine keeps on some of a document's objects, by the object.
type Notes = BTreeMap<ObjectId, Value>;

/// A failures entry's ([`keep_failures`]).
const FAILURES: &str = "failures";

/// Why features of a save failed, as found by one build of the engine.
#[derive(serde::Serialize, serde::Deserialize)]
struct Failures {
    engine: String,
    failed: Vec<Failed>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Failed {
    object: ObjectId,
    fingerprint: String,
    #[serde(with = "cad_words::wire")]
    summary: Text,
    #[serde(with = "cad_words::wire")]
    message: Text,
    detail: String,
    refused: Vec<RefusedPick>,
    /// Suppressed with this object, which it does not build without: no
    /// failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    with: Option<ObjectId>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct RefusedPick {
    input: String,
    index: usize,
    #[serde(with = "cad_words::wire")]
    reason: Text,
}

/// The entry for `uid`'s save `stamp` in `dir`.
fn entry(dir: &Path, uid: &str, stamp: &str) -> PathBuf {
    let key = xxhash_rust::xxh3::xxh3_64(format!("{uid}\0{stamp}").as_bytes());
    dir.join(format!("{key:016x}.{EXTENSION}"))
}

/// The entry `d`'s save has, where the engine keeps results and `d` is
/// one of a file's saves.
fn entry_of(dir: Option<&Path>, d: &Doc) -> Option<PathBuf> {
    let dir = dir?;
    let stamp = d.stamp.as_deref().filter(|s| !s.is_empty())?;
    if d.uid.is_empty() || d.assembly.is_some() {
        return None;
    }
    Some(entry(dir, &d.uid, stamp))
}

/// Before an open's rebuild: the results kept for this save of its file,
/// where the rebuild finds them again by their fingerprints. Nothing where
/// none are kept; an entry that cannot be read is let go.
pub fn warm(dir: Option<&Path>, d: &mut Doc) {
    let Some(path) = entry_of(dir, d) else {
        return;
    };
    warm_failures(&path.with_extension(FAILURES), d);
    if !path.is_file() {
        return;
    }
    let read = cad_files::read(&path)
        .map_err(|e| e.to_string())
        .and_then(|file| {
            if file.meta.uid != d.uid || Some(&file.meta.stamp) != d.stamp.as_ref() {
                return Err("it is another file's".into());
            }
            let (bytes, index) = file.features.ok_or("it holds no results")?;
            let notes = |of: &str| -> Notes {
                let kept = file.app.get(of).cloned().unwrap_or_default();
                serde_json::from_value(kept).unwrap_or_default()
            };
            let (ids, apart) = (notes(IDS), notes(APART));
            crate::files::read_features(&bytes, &index)
                .map(|results| (results, ids, apart))
                .map_err(|why| why.english())
        });
    match read {
        Ok((results, ids, apart)) => {
            // what tells each one's pieces apart, found as they were built
            let of = results.iter().map(|(id, ..)| (*id, ids.get(id).cloned()));
            d.keep_ids(&of.collect());
            d.keep_apart(&apart);
            for (object, fingerprint, built) in results {
                if d.model.doc.get(object).is_none() {
                    continue;
                }
                d.results.warm(
                    object,
                    &Built {
                        fingerprint,
                        result: Ok(Arc::new(built)),
                        passed: None,
                    },
                );
            }
            // read now: the last to go
            if let Ok(f) = std::fs::File::options().append(true).open(&path) {
                let _ = f.set_modified(SystemTime::now());
            }
        }
        Err(why) => {
            log::warn!("results kept for {} could not be read: {why}", d.label);
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// After an open's rebuild that took `took` and built `report`: what the
/// document's results are now, kept for the next open of the same save, on
/// a thread of its own. Nothing when it built little.
pub fn keep(dir: Option<&Path>, budget: u64, d: &Doc, report: &RebuildReport, took: Duration) {
    if report.cancelled || took < WORTH {
        return;
    }
    if d.assembly.is_none() {
        keep_failures(
            dir,
            &d.uid,
            d.stamp.as_deref().unwrap_or_default(),
            &d.results.built,
        );
    }
    if report.built.is_empty() {
        return;
    }
    let Some(path) = entry_of(dir, d) else {
        return;
    };
    let Some(dir) = dir.map(Path::to_owned) else {
        return;
    };
    let snapshot = Snapshot::of(d, d.stamp.clone().unwrap_or_default(), true);
    let noted = |note: &str| -> Notes {
        (d.model.doc.objects())
            .filter_map(|o| Some((o.id, o.attrs.get(note)?.clone())))
            .collect()
    };
    let (ids, apart) = (noted(SAVED_IDS), noted(SEWN_APART));
    let label = d.label.clone();
    let spawned = std::thread::Builder::new()
        .name("cad-engine-results-cache".into())
        .spawn(move || {
            if let Err(why) = write(&dir, &path, &snapshot, &ids, &apart) {
                log::warn!("the results {label}'s open built could not be kept: {why}");
            }
            hold_to(&dir, budget);
        });
    if let Err(why) = spawned {
        log::warn!("the results an open built could not be kept: {why}");
    }
}

/// The snapshot's features' results as an entry at `path`.
fn write(dir: &Path, path: &Path, s: &Snapshot, ids: &Notes, apart: &Notes) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let features = features_section(&s.built, &|_, _| true).map_err(|why| why.english())?;
    let file = CadFile {
        meta: Meta {
            format: cad_files::FORMAT,
            engine: format!("{} {}", crate::NAME, cad_brand::VERSION),
            uid: s.uid.clone(),
            kind: "results".into(),
            stamp: s.stamp.clone(),
            geometry: Some(cad_features::GEOMETRY_ENGINE),
        },
        document: Json(b"{}".to_vec()),
        results: vec![],
        features: Some(features),
        app: [(IDS, ids), (APART, apart)]
            .into_iter()
            .filter(|_| !s.built.is_empty())
            .filter_map(|(name, of)| Some((name.to_owned(), serde_json::to_value(of).ok()?)))
            .collect(),
        thumbnail: None,
        files: Default::default(),
        configurations: vec![],
        properties: Default::default(),
        numbers: Default::default(),
        body_checks: None,
        interface: Default::default(),
        holes: Default::default(),
        roles: Default::default(),
        script: None,
        inside: Default::default(),
    };
    cad_files::write(path, &file).map_err(|e| e.to_string())
}

/// The entry for an algorithmic part's set of arguments:
/// named by its script, the set's key, the script functions' version and the
/// geometry engine's (and that a merge keeps each body), so
/// the same set of the same script is built once on this computer, whichever
/// file holds it.
pub fn set_entry(dir: &Path, script: &str, key: &str) -> PathBuf {
    let script = xxhash_rust::xxh3::xxh3_64(script.as_bytes());
    let name = xxhash_rust::xxh3::xxh3_64(
        format!(
            "algo set\0{script:016x}\0{key}\0{}\0{}\0{}",
            cad_algo::API,
            cad_features::GEOMETRY_ENGINE,
            // a script's features are made anew by every run, so a merge
            // of theirs keeps each body; one kept before
            // built them otherwise
            cad_features::KEEPS_BODIES
        )
        .as_bytes(),
    );
    dir.join(format!("{name:016x}.{EXTENSION}"))
}

/// `d`, a part built as a set of arguments, kept at `path` as a part's file
/// keeps it: its bodies, element ids and versions, its properties and
/// looks, read again by `published::of_file`. The folder held to `budget`.
pub fn keep_set(dir: &Path, budget: u64, d: &Doc, key: &str, path: &Path) {
    let mut snapshot = Snapshot::of(d, key.to_owned(), false);
    snapshot.kind = "part";
    let written = std::fs::create_dir_all(dir)
        .map_err(|e| e.to_string())
        .and_then(|_| crate::files::to_file(&snapshot).map_err(|why| why.english()))
        .and_then(|file| cad_files::write(path, &file).map_err(|e| e.to_string()));
    match written {
        Ok(()) => hold_to(dir, budget),
        Err(why) => log::warn!("a set of {}'s arguments could not be kept: {why}", d.label),
    }
}

/// The entry an open of an algorithmic part whose script is `script` takes
/// for the set keyed `key`: the whole part, its features'
/// results too, so the open builds nothing. Apart from `set_entry`'s, which
/// hold a part's bodies alone.
pub fn open_entry(dir: &Path, script: &str, key: &str) -> PathBuf {
    let script = xxhash_rust::xxh3::xxh3_64(script.as_bytes());
    let name = xxhash_rust::xxh3::xxh3_64(
        format!(
            "algo open\0{script:016x}\0{key}\0{}\0{}\0{}",
            cad_algo::API,
            cad_features::GEOMETRY_ENGINE,
            // a script's features are made anew by every run, so a merge
            // of theirs keeps each body; one kept before
            // built them otherwise
            cad_features::KEEPS_BODIES
        )
        .as_bytes(),
    );
    dir.join(format!("{name:016x}.{EXTENSION}"))
}

/// Keeps the algorithmic part `d` at `path` (`open_entry`'s), on a thread of
/// its own, as `keep` does.
pub fn keep_open(dir: PathBuf, budget: u64, d: &Doc, key: &str, path: PathBuf) {
    let snapshot = Snapshot::of(d, key.to_owned(), true);
    let label = d.label.clone();
    let spawned = std::thread::Builder::new()
        .name("cad-engine-results-cache".into())
        .spawn(move || {
            let written = std::fs::create_dir_all(&dir)
                .map_err(|e| e.to_string())
                .and_then(|_| crate::files::to_file(&snapshot).map_err(|why| why.english()))
                .and_then(|file| cad_files::write(&path, &file).map_err(|e| e.to_string()));
            match written {
                Ok(()) => hold_to(&dir, budget),
                Err(why) => log::warn!("what {label}'s script built could not be kept: {why}"),
            }
        });
    if let Err(why) = spawned {
        log::warn!("what a script built could not be kept: {why}");
    }
}

/// An entry read now: the last to go.
pub fn touch(path: &Path) {
    if let Ok(f) = std::fs::File::options().append(true).open(path) {
        let _ = f.set_modified(SystemTime::now());
    }
}

/// After a save: the entry of the save before (`stamp`), which no open
/// will ask for again.
pub fn forget(dir: Option<&Path>, uid: &str, stamp: Option<&str>) {
    let (Some(dir), Some(stamp)) = (dir, stamp.filter(|s| !s.is_empty())) else {
        return;
    };
    if uid.is_empty() {
        return;
    }
    let _ = std::fs::remove_file(entry(dir, uid, stamp));
    let _ = std::fs::remove_file(entry(dir, uid, stamp).with_extension(CHECKS));
    let _ = std::fs::remove_file(entry(dir, uid, stamp).with_extension(FAILURES));
}

/// Keeps why features of `uid`'s save `stamp` failed (`built`, as it was
/// saved or as its open built it): the next open of it takes each whose
/// fingerprint matches, as an undo does, and tries none of them again.
/// Nothing where none failed. One that broke the engine's own code, or had no
/// memory to build in, is tried again: neither is an answer about the feature.
pub fn keep_failures(
    dir: Option<&Path>,
    uid: &str,
    stamp: &str,
    built: &BTreeMap<ObjectId, Built<Made>>,
) {
    let (Some(dir), Some(engine)) = (dir, crate::mesh_cache::this_engine()) else {
        return;
    };
    if uid.is_empty() || stamp.is_empty() {
        return;
    }
    let failed: Vec<Failed> = built
        .iter()
        .filter_map(|(id, b)| {
            let e = b.result.as_ref().err()?;
            let no_memory = ["bad_alloc", "OutOfMemory"]
                .iter()
                .any(|m| e.detail.contains(m));
            let with = match e.suppressed {
                Some(Suppressed::With(root)) => Some(root),
                _ => None,
            };
            let answered = (e.is_failure() || with.is_some()) && !e.broke() && !no_memory;
            (answered && b.fingerprint != 0).then(|| Failed {
                object: *id,
                fingerprint: format!("{:032x}", b.fingerprint),
                summary: e.summary.clone(),
                message: e.message.clone(),
                detail: e.detail.clone(),
                refused: e
                    .refused
                    .iter()
                    .map(|r| RefusedPick {
                        input: r.input.clone(),
                        index: r.index,
                        reason: r.reason.clone(),
                    })
                    .collect(),
                with,
            })
        })
        .collect();
    if failed.is_empty() {
        return;
    }
    let kept = Failures {
        engine: format!("{engine:032x}"),
        failed,
    };
    if let Err(why) = write_small(dir, &entry(dir, uid, stamp).with_extension(FAILURES), &kept) {
        log::warn!("why features of a part failed could not be kept: {why}");
    }
}

/// What [`keep_failures`] kept at `path` put where the rebuild of `d` finds
/// it; nothing from another build of the engine, nor from a file that cannot
/// be read.
fn warm_failures(path: &Path, d: &mut Doc) {
    let Ok(bytes) = std::fs::read(path) else {
        return;
    };
    let this = crate::mesh_cache::this_engine().map(|e| format!("{e:032x}"));
    let kept = match serde_json::from_slice::<Failures>(&bytes) {
        Ok(kept) if Some(&kept.engine) == this.as_ref() => kept,
        _ => {
            let _ = std::fs::remove_file(path);
            return;
        }
    };
    for f in kept.failed {
        let Ok(fingerprint) = u128::from_str_radix(&f.fingerprint, 16) else {
            continue;
        };
        if d.model.doc.get(f.object).is_none() {
            continue;
        }
        let refused = f.refused.into_iter().map(|r| Refused {
            input: r.input,
            index: r.index,
            reason: r.reason,
        });
        let error = match f.with {
            Some(root) => BuildError::suppressed(Suppressed::With(root)),
            None => BuildError::new(f.summary, f.message)
                .detail(f.detail)
                .refused(refused.collect()),
        };
        d.results.warm(
            f.object,
            &Built {
                fingerprint,
                result: Err(error),
                passed: None,
            },
        );
    }
    touch(path);
}

/// `what` as JSON at `path`, a few hundred bytes written whole and renamed
/// onto its place.
fn write_small(dir: &Path, path: &Path, what: &impl serde::Serialize) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let bytes = serde_json::to_vec(what).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!(
        ".{}.tmp",
        path.file_name().unwrap_or_default().to_string_lossy()
    ));
    std::fs::write(&tmp, bytes)
        .and_then(|_| std::fs::rename(&tmp, path))
        .map_err(|e| e.to_string())
}

/// Keeps what the checks of the bodies' numbers of `uid`'s save `stamp`
/// found, its file saved before a file kept them: read
/// back by `checks_kept` wherever the file is read for an assembly. A few
/// hundred bytes, written whole and renamed onto its place.
pub fn keep_checks(dir: &Path, uid: &str, stamp: &str, checks: &cad_core::properties::BodyChecks) {
    if uid.is_empty() || stamp.is_empty() {
        return;
    }
    let path = entry(dir, uid, stamp).with_extension(CHECKS);
    if let Err(why) = write_small(dir, &path, checks) {
        log::warn!("the checks of a part's body numbers could not be kept: {why}");
    }
}

/// What `keep_checks` kept for `uid`'s save `stamp`, in the folder the
/// engine keeps results in; none where nothing was kept, or no folder.
pub fn checks_kept(uid: &str, stamp: &str) -> Option<cad_core::properties::BodyChecks> {
    let dir = cad_model::Options::from_env().results_cache?;
    if uid.is_empty() || stamp.is_empty() {
        return None;
    }
    let bytes = std::fs::read(entry(&dir, uid, stamp).with_extension(CHECKS)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// The folder held to `budget`: the entries read or written longest ago let
/// go until the rest fit, and what a writer left half done an hour ago.
pub(crate) fn hold_to(dir: &Path, budget: u64) {
    let Ok(listing) = std::fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    let mut entries: Vec<(SystemTime, u64, PathBuf)> = vec![];
    for item in listing.flatten() {
        let path = item.path();
        let Ok(meta) = item.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let when = meta.modified().unwrap_or(now);
        let name = item.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') && name.ends_with(".tmp") {
            if now.duration_since(when).unwrap_or_default() > Duration::from_secs(3600) {
                let _ = std::fs::remove_file(&path);
            }
            continue;
        }
        let kinds = [
            EXTENSION,
            // those kept before it, read by nothing now
            "results",
            CHECKS,
            FAILURES,
            crate::mesh_cache::EXTENSION,
            crate::weight_cache::EXTENSION,
        ];
        if path
            .extension()
            .is_some_and(|x| kinds.iter().any(|kind| x == *kind))
        {
            entries.push((when, meta.len(), path));
        }
    }
    let mut total: u64 = entries.iter().map(|e| e.1).sum();
    entries.sort_by_key(|e| e.0);
    for (_, size, path) in entries {
        if total <= budget {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cad-results-cache-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(path: &Path, bytes: usize, ago: Duration) {
        std::fs::write(path, vec![0u8; bytes]).unwrap();
        let f = std::fs::File::options().append(true).open(path).unwrap();
        f.set_modified(SystemTime::now() - ago).unwrap();
    }

    #[test]
    fn each_save_of_each_file_has_an_entry_of_its_own() {
        let dir = Path::new("/cache");
        assert_eq!(entry(dir, "a", "1"), entry(dir, "a", "1"));
        assert_ne!(entry(dir, "a", "1"), entry(dir, "a", "2"));
        assert_ne!(entry(dir, "a", "1"), entry(dir, "b", "1"));
        // the uid and the stamp do not run into each other
        assert_ne!(entry(dir, "a1", "2"), entry(dir, "a", "12"));
    }

    #[test]
    fn the_entries_read_longest_ago_go_past_the_budget() {
        let dir = scratch("budget");
        let hour = Duration::from_secs(3600);
        let (old, mid, new) = (
            dir.join(format!("a.{EXTENSION}")),
            dir.join(format!("b.{EXTENSION}")),
            dir.join(format!("c.{EXTENSION}")),
        );
        put(&old, 400, hour * 3);
        put(&mid, 400, hour * 2);
        put(&new, 400, hour);
        // another kind of file is not the cache's to let go
        let other = dir.join("notes.txt");
        put(&other, 4000, hour * 9);
        hold_to(&dir, 900);
        assert!(!old.exists());
        assert!(mid.exists() && new.exists() && other.exists());
        hold_to(&dir, 100);
        assert!(!mid.exists() && !new.exists());
        assert!(other.exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_a_writer_left_half_done_goes_after_an_hour() {
        let dir = scratch("half");
        let stale = dir.join(format!(".x.{EXTENSION}.1.tmp"));
        let writing = dir.join(format!(".y.{EXTENSION}.2.tmp"));
        put(&stale, 10, Duration::from_secs(7200));
        put(&writing, 10, Duration::from_secs(60));
        hold_to(&dir, u64::MAX);
        assert!(!stale.exists());
        assert!(writing.exists(), "one being written stays");
        let _ = std::fs::remove_dir_all(dir);
    }
}
