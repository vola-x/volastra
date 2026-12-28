//! The engine's options: explicit values the engine is started with,
//! instead of FreeCAD's preference keys (about thirty steer its core's
//! behaviour, read from a user's configuration wherever the code happens to
//! be; A.1). Nothing here is read from a file behind the engine's back: the
//! launcher's environment sets them ([`Options::from_env`]), and a test
//! sets them by hand.
//!
//! FreeCAD's keys that steer what this crate and `cad-files` replace
//! (checked in `src/App`, `src/Mod/Part/App`, `src/Mod/Sketcher/App` of
//! 26.3), and what became of each:
//!
//! | FreeCAD key | here |
//! |---|---|
//! | `Document/MaxUndoSize`, `UndoLimit` (patch 0011) | [`Options::undo_budget`]: bytes, counted, no count of steps |
//! | `Document/CanAbortRecompute` | always: a cancel token per task |
//! | `Document/EnableAsyncRecompute`, `FineGrainedRecompute` | gone: one scheduler, a DAG on the pool, [`Options::threads`] |
//! | `Document/GeoFeatureSubgraphs` | gone: links have scopes ([`crate::Scope`]) |
//! | `Document/NoPartialLoading` | gone: a document is read whole or refused |
//! | `Document/DuplicateLabels`, `AutoNameDynamicProperty` | gone: names are the engine's, labels the user's |
//! | `Document/CreateBackupFiles`, `BackupPolicy`, `CountBackupFiles`, `UseFCBakExtension`, `SaveBackupDateFormat` | gone: a save is a temporary file renamed, nothing left beside it |
//! | `Document/CompressionLevel` | fixed: fast deflate (`cad-files`) |
//! | `Document/SaveThumbnail` | the app's: it sends one or none |
//! | `Document/SaveBinaryBrep` | always binary (OCCT's BinTools) |
//! | `Document/CheckExtension` | the engine's own extension, always |
//! | `Document/prefAuthor`, `prefCompany`, `prefLicense*`, `prefSetAuthorOnSave` | gone: no such metadata |
//! | `General/TempPath` | the journal's folder, [`Options::journal_dir`] |
//! | `Part/General/CheckModel`, `BooleanFuzzy`, `RefineModel`, `CopySubShape`, `MakeInternals` | the feature library's, per feature |
//! | `Sketcher/General/DefaultSolver`, `Iteration`, `ArcFitTolerance` | the solver's own |
//! | `Units/UserSchema`, `Decimals`, `FracInch` | the app's: the engine's values are millimetres and degrees |
//!
//! Plus what FreeCAD had no key for: how many results a rebuild keeps per
//! object for undo ([`Options::results_kept`]), where the results an open
//! built again are kept for the next open ([`Options::results_cache`]), and
//! whether a save keeps
//! every feature's result or only the bodies' (open decision 3 of the
//! plan, [`Options::save_feature_results`]).

use std::path::PathBuf;

/// What the engine is started with.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// Threads a rebuild uses; 0: one per core.
    pub threads: usize,
    /// Bytes the undo log may hold (each value counted once); the oldest
    /// steps go past it.
    pub undo_budget: usize,
    /// Results a rebuild keeps per object for an undo or redo to take back
    /// without building.
    pub results_kept: usize,
    /// Where each document's journal is written (none: not journaled, as
    /// in tests that need none).
    pub journal_dir: Option<PathBuf>,
    /// A save keeps every feature's result, so opening builds nothing
    /// (FreeCAD keeps every feature's shape); else only the bodies'.
    pub save_feature_results: bool,
    /// Where the results an open had to build again are kept, by the save
    /// of the file they were built for, so the next open of that save reads
    /// them (none: not kept, as in tests).
    pub results_cache: Option<PathBuf>,
    /// Bytes that folder may hold; the entries read longest ago go past it.
    pub results_cache_budget: u64,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            threads: 0,
            undo_budget: crate::history::BUDGET,
            results_kept: 8,
            journal_dir: None,
            save_feature_results: true,
            results_cache: None,
            results_cache_budget: 2 << 30,
        }
    }
}

impl Options {
    /// The options the launcher's environment gives:
    /// `CAD_ENGINE_THREADS`, `CAD_ENGINE_UNDO_MB`,
    /// `CAD_ENGINE_RESULTS_KEPT`, `CAD_ENGINE_JOURNAL` (a
    /// folder), `CAD_ENGINE_SAVE_FEATURES` (`0` for bodies only),
    /// `CAD_ENGINE_CACHE` (a folder) and `CAD_ENGINE_CACHE_MB`. A
    /// value that does not read is the default's.
    pub fn from_env() -> Options {
        Self::from_vars(|k| std::env::var(k).ok())
    }

    /// The same, from any source of variables.
    pub fn from_vars(var: impl Fn(&str) -> Option<String>) -> Options {
        let d = Options::default();
        let num = |k: &str| var(k).and_then(|v| v.trim().parse::<usize>().ok());
        Options {
            threads: num("CAD_ENGINE_THREADS").unwrap_or(d.threads),
            // megabytes too many to count in bytes are all there is, never
            // a wrap to a small budget
            undo_budget: num("CAD_ENGINE_UNDO_MB")
                .map_or(d.undo_budget, |mb| mb.saturating_mul(1 << 20)),
            results_kept: num("CAD_ENGINE_RESULTS_KEPT")
                .filter(|n| *n > 0)
                .unwrap_or(d.results_kept),
            journal_dir: var("CAD_ENGINE_JOURNAL")
                .filter(|v| !v.trim().is_empty())
                .map(PathBuf::from),
            save_feature_results: var("CAD_ENGINE_SAVE_FEATURES")
                .map_or(d.save_feature_results, |v| v.trim() != "0"),
            results_cache: var("CAD_ENGINE_CACHE")
                .filter(|v| !v.trim().is_empty())
                .map(PathBuf::from),
            results_cache_budget: num("CAD_ENGINE_CACHE_MB").map_or(d.results_cache_budget, |mb| {
                (mb as u64).saturating_mul(1 << 20)
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_come_from_the_environment_or_their_defaults() {
        let o = Options::from_vars(|k| match k {
            "CAD_ENGINE_THREADS" => Some("3".into()),
            "CAD_ENGINE_UNDO_MB" => Some("64".into()),
            "CAD_ENGINE_RESULTS_KEPT" => Some("zero".into()),
            "CAD_ENGINE_JOURNAL" => Some("/tmp/j".into()),
            "CAD_ENGINE_SAVE_FEATURES" => Some("0".into()),
            _ => None,
        });
        assert_eq!(o.threads, 3);
        assert_eq!(o.undo_budget, 64 << 20);
        assert_eq!(o.results_kept, 8, "a value that does not read");
        assert_eq!(o.journal_dir, Some(PathBuf::from("/tmp/j")));
        assert!(!o.save_feature_results);
        assert_eq!(Options::from_vars(|_| None), Options::default());
    }
}
