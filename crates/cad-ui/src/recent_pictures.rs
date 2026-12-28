//! Recent's pictures of the files on this computer (the
//! start page's Oculus: Recent with every row's picture). A file's
//! picture is drawn after the app saves it, and once a file opened has
//! its model, as the PDM's working copies' are (`pdm_work`): off the
//! UI thread, into a folder of the app's own, one file each, named by its
//! path; Recent shows the one there is, its kind's icon until then.

use crate::app_state::AppState;
use crate::pdm_docs::{THUMB_PX, Thumb};
use cad_core::ids::DocId;
use cad_words::ui::recent_pictures as words;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// What a draw sends back: the file's path, the draw's number, and the
/// picture written beside its place (none: nothing to draw), or why not.
type Drawn = (String, u64, Result<Option<PathBuf>, cad_words::Text>);

/// The pictures drawn here, by the file's path.
#[derive(Debug)]
pub struct RecentPictures {
    /// Draws asked for: one that answers after a later one was asked is
    /// let go (two saves close together, the first drawn last).
    asked: HashMap<String, u64>,
    /// Bumped whenever a file's picture changes on disk: the views load
    /// it again, since GPUI keeps an image by its path.
    shown: HashMap<String, u64>,
    /// Whether a file's picture is on disk, as last looked: read once a
    /// row asks, so a frame never looks at the disk twice.
    there: RefCell<HashMap<String, bool>>,
    /// Parts opened whose picture waits for their first model.
    pub(crate) on_load: BTreeSet<DocId>,
    done_tx: crossbeam_channel::Sender<Drawn>,
    done: crossbeam_channel::Receiver<Drawn>,
}

impl Default for RecentPictures {
    fn default() -> Self {
        let (done_tx, done) = crossbeam_channel::unbounded();
        RecentPictures {
            asked: HashMap::new(),
            shown: HashMap::new(),
            there: RefCell::default(),
            on_load: BTreeSet::new(),
            done_tx,
            done,
        }
    }
}

impl RecentPictures {
    /// The next draw for `path`: its number.
    fn ask(&mut self, path: &str) -> u64 {
        let n = self.asked.entry(path.to_owned()).or_default();
        *n += 1;
        *n
    }

    /// Whether draw `n` is still the last asked for `path`.
    fn last(&self, path: &str, n: u64) -> bool {
        self.asked.get(path) == Some(&n)
    }
}

/// A file's picture's name in the folder: its path hashed (FNV-1a, which
/// stays the same from one build to the next, as std's hasher need not).
fn file_name(path: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in path.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}.png")
}

/// Draws a file's picture beside its place under a name of draw `n`'s, so
/// a picture half written is never shown and two draws never write one
/// file.
fn draw(
    thumb: Option<Thumb>,
    folder: &Path,
    path: &str,
    n: u64,
) -> Result<Option<PathBuf>, cad_words::Text> {
    let Some(thumb) = thumb else {
        return Ok(None);
    };
    let png = thumb.pngs(&[THUMB_PX])?.remove(0);
    std::fs::create_dir_all(folder)
        .map_err(|e| words::folder_cannot_be_made_e(&e, &folder.display()))?;
    let from = folder.join(format!("{}.{n}.part", file_name(path)));
    std::fs::write(&from, png).map_err(|e| words::from_cannot_be_written_e(&e, &from.display()))?;
    Ok(Some(from))
}

impl AppState {
    /// Where Recent's pictures are kept: beside the settings, or, where
    /// the settings are not kept (the harness, tests), a folder of this
    /// run's in the temporary folder.
    fn recent_pictures_folder(&self) -> Option<PathBuf> {
        if self.settings_persist {
            crate::settings::support_dir().map(|d| d.join("recent-pictures"))
        } else {
            Some(std::env::temp_dir().join(format!("cad-recent-pictures-{}", std::process::id())))
        }
    }

    /// A file's picture, when one is drawn: its file and how often it
    /// changed (what the view keys the image on).
    pub fn recent_picture(&self, path: &str) -> Option<(PathBuf, u64)> {
        let file = self.recent_pictures_folder()?.join(file_name(path));
        let p = &self.files.pictures;
        let there = *p
            .there
            .borrow_mut()
            .entry(path.to_owned())
            .or_insert_with(|| file.is_file());
        there.then(|| (file, p.shown.get(path).copied().unwrap_or(0)))
    }

    /// `doc`'s picture drawn for Recent, as its file `path`: a part as its
    /// default display state shows it, an assembly, a drawing's first
    /// sheet. The PDM's items have theirs.
    pub(crate) fn recent_picture_draw(&mut self, doc: DocId, path: &Path) {
        let Some(folder) = self.recent_pictures_folder() else {
            return;
        };
        let thumb = self.pdm_thumbnail_as(doc, None);
        let key = path.display().to_string();
        let n = self.files.pictures.ask(&key);
        let done = self.files.pictures.done_tx.clone();
        let wake = self.worker.waker();
        let spawned = std::thread::Builder::new()
            .name("cad-recent-picture".into())
            .spawn(move || {
                let drawn = draw(thumb, &folder, &key, n);
                let _ = done.send((key, n, drawn));
                let _ = wake.unbounded_send(());
            });
        if let Err(e) = spawned {
            log::warn!("Recent's picture was not drawn: {e}");
        }
    }

    /// A part opened from a file: its picture is drawn once its model has
    /// come ([`Self::recent_picture_loaded`]).
    pub(crate) fn recent_picture_on_load(&mut self, doc: DocId) {
        self.files.pictures.on_load.insert(doc);
    }

    /// A part's model came: its picture, when it waited for it.
    pub(crate) fn recent_picture_loaded(&mut self, doc: DocId) {
        if !self.files.pictures.on_load.remove(&doc) {
            return;
        }
        if let Some(path) = self.doc(doc).and_then(|d| d.state.path.clone()) {
            self.recent_picture_draw(doc, &path);
        }
    }

    /// The draws answered: each put in place when it is still the last
    /// asked for its file, else let go. One that failed (no GPU) leaves
    /// the picture there was. Whether any changed.
    pub(crate) fn take_recent_pictures(&mut self) -> bool {
        let mut changed = false;
        while let Ok((key, n, drawn)) = self.files.pictures.done.try_recv() {
            let last = self.files.pictures.last(&key, n);
            match drawn {
                Ok(Some(from)) => {
                    let to = from.with_file_name(file_name(&key));
                    if last && std::fs::rename(&from, &to).is_ok() {
                        let p = &mut self.files.pictures;
                        *p.shown.entry(key.clone()).or_default() += 1;
                        p.there.borrow_mut().insert(key, true);
                        changed = true;
                    } else {
                        let _ = std::fs::remove_file(&from);
                    }
                }
                // nothing shown: the picture there was stays
                Ok(None) => {}
                Err(e) => log::warn!("Recent's picture was not drawn: {e}"),
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_keeps_its_picture_name_and_two_files_do_not_share_one() {
        assert_eq!(file_name("/a/b.vola"), file_name("/a/b.vola"));
        assert_ne!(file_name("/a/b.vola"), file_name("/a/c.vola"));
        assert!(file_name("/a/b.vola").ends_with(".png"));
    }

    #[test]
    fn only_the_last_draw_asked_for_is_put_in_place() {
        let mut p = RecentPictures::default();
        let first = p.ask("/a.vola");
        let second = p.ask("/a.vola");
        assert!(!p.last("/a.vola", first));
        assert!(p.last("/a.vola", second));
        let other = p.ask("/b.vola");
        assert!(p.last("/b.vola", other));
    }
}
