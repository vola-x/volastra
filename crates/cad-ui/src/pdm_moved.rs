//! A file added to Imbrex leaves its folder. Once Imbrex has the item, the file it went from is
//! moved into Documents › Volastra › Added to Imbrex › <date time>, kept there in case, so a file
//! on disk is never edited in place of the item. An assembly or a drawing on disk that used it
//! finds the item by its uid (`pdm_found`). The Add's dialog and tree say so before, and nothing
//! after unless a file could not be moved. A single Add moves its file at once; a tree's files move
//! when the tree finishes, so nothing it still reads is gone. A move that fails is said, and fails
//! nothing: the item is in Imbrex.

use crate::app_state::AppState;
use crate::files::file_name;
use crate::pdm_worker::Apply;
use cad_brand::{APP, PDM};
use cad_core::ids::DocId;
use cad_words::ui::pdm_moved as words;
use std::path::{Path, PathBuf};

/// The folder's name on disk. It is a stored name, so it stays English in
/// every language: a translation would make another folder.
fn folder_name() -> String {
    format!("Added to {PDM}")
}

/// Where the moved files go, as the user reads it: the folders' names on
/// disk.
pub(crate) fn place() -> String {
    format!("Documents › {APP} › {}", folder_name())
}

impl AppState {
    /// The folder moved files go into: Documents › Volastra › Added to
    /// Imbrex; a scratch folder for tests and scripts.
    pub(crate) fn pdm_moved_root(&self) -> PathBuf {
        if self.files.native {
            crate::files::documents_dir().join(APP).join(folder_name())
        } else {
            std::env::temp_dir().join("cad-added")
        }
    }

    /// The file an Add of `doc` moves: its own, outside the cache.
    pub(crate) fn pdm_moving(&self, doc: DocId) -> Option<PathBuf> {
        self.pdm_doc_path(doc).filter(|p| !self.pdm_in_cache(p))
    }

    /// What an Add says before, of the files it will move; none when none
    /// moves.
    pub(crate) fn pdm_moving_said(&self, files: &[PathBuf]) -> Option<cad_words::Text> {
        let place = place();
        match files {
            [] => None,
            [one] => Some(words::once_added_name_is_moved_to(&file_name(one), &place)),
            many => Some(words::once_added_these_count_files(many.len(), &place)),
        }
    }

    /// The files an Add's tree moves: its new rows' own files.
    pub(crate) fn pdm_tree_moving(&self) -> Vec<PathBuf> {
        use crate::pdm_tree::{Goes, State};
        let Some(t) = self.pdm.tree.as_ref() else {
            return vec![];
        };
        t.items
            .iter()
            .filter(|it| matches!(it.goes, Goes::New) && it.state != State::Added)
            .filter_map(|it| it.file.clone())
            .filter(|f| !self.pdm_in_cache(f))
            .collect()
    }

    /// `own` went to Imbrex: moved now, or once the tree going finishes.
    pub(crate) fn pdm_went_from(&mut self, own: PathBuf) {
        if !self.pdm.docs.to_move.contains(&own) {
            self.pdm.docs.to_move.push(own);
        }
        if self.pdm.tree.as_ref().is_none_or(|t| !t.running) {
            self.pdm_move_went();
        }
    }

    /// The files that went moved into one dated folder, off the UI thread;
    /// Recent forgets them.
    pub(crate) fn pdm_move_went(&mut self) {
        let files = std::mem::take(&mut self.pdm.docs.to_move);
        if files.is_empty() {
            return;
        }
        for f in &files {
            self.forget_recent(f);
        }
        let dir = self
            .pdm_moved_root()
            .join(crate::pdm_time::stamp(crate::pdm_time::now_ms()));
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.spawn_any(move |_| {
            Box::pin(async move {
                let to = dir.clone();
                let (moved, failed) = tokio::task::spawn_blocking(move || move_into(&files, &to))
                    .await
                    .unwrap_or_else(|e| (vec![], vec![(dir.clone(), e.to_string())]));
                Box::new(move |s: &mut AppState| s.pdm_moved(dir, moved, failed)) as Apply
            })
        });
    }

    /// A file not moved, said where the user looks; what was moved only
    /// logged, the dialog having said so before.
    fn pdm_moved(
        &mut self,
        dir: PathBuf,
        moved: Vec<(PathBuf, PathBuf)>,
        failed: Vec<(PathBuf, String)>,
    ) {
        if !moved.is_empty() {
            log::info!("{} added file(s) moved into {}", moved.len(), dir.display());
        }
        for (f, why) in failed {
            self.toast(
                false,
                words::name_was_not_moved(&file_name(&f)),
                // why: the system's own words
                Some(words::it_is_in_imbrex_open_it(&why)),
                Some(f),
            );
        }
    }
}

/// What moved (from, to), and what did not, with why.
type Moved = (Vec<(PathBuf, PathBuf)>, Vec<(PathBuf, String)>);

/// Moves each file into `dir`, a name taken there numbered; across disks a
/// copy, then the file removed.
fn move_into(files: &[PathBuf], dir: &Path) -> Moved {
    let mut moved = vec![];
    let mut failed = vec![];
    if let Err(e) = std::fs::create_dir_all(dir) {
        let why = e.to_string();
        return (
            vec![],
            files.iter().map(|f| (f.clone(), why.clone())).collect(),
        );
    }
    for f in files {
        // gone already (moved by hand): nothing to keep
        if !f.is_file() {
            continue;
        }
        let to = free_name(dir, f);
        if std::fs::rename(f, &to).is_ok() {
            moved.push((f.clone(), to));
            continue;
        }
        match std::fs::copy(f, &to) {
            Ok(_) => match std::fs::remove_file(f) {
                Ok(()) => moved.push((f.clone(), to)),
                Err(e) => failed.push((f.clone(), e.to_string())),
            },
            Err(e) => {
                let _ = std::fs::remove_file(&to);
                failed.push((f.clone(), e.to_string()));
            }
        }
    }
    (moved, failed)
}

/// `f`'s name in `dir`, numbered where one of that name is there: "Wheel
/// 2.volapart".
fn free_name(dir: &Path, f: &Path) -> PathBuf {
    let to = dir.join(file_name(f));
    if !to.exists() {
        return to;
    }
    let stem = f
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = f
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (2..)
        .map(|n| dir.join(format!("{stem} {n}{ext}")))
        .find(|p| !p.exists())
        .unwrap_or(to)
}
