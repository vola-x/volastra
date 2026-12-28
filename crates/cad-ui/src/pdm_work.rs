//! A working copy's picture:
//! a version's is drawn only at its commit, and lists show the latest
//! Production release's, so a part worked on here looked as it was
//! released. Each save of a working copy draws its picture again, off the
//! UI thread, into its branch's folder in the cache beside its file
//! (`thumbnail.png`, `picture.png`; never uploaded, gone with the file it
//! was drawn from, `crate::pdm_link::cache`), and wherever the PDM shows
//! the item on this computer it shows that, marked as the work here
//! (`pdm_marks`). No GPUI.
//!
//! Only an item with a working copy here, a branch locked from this
//! computer, shows one: not whatever the cache holds, which also has the
//! versions opened to look at and the components of assemblies opened,
//! often older than the latest release. Until its first save a working
//! copy shows the version it stands on.

use crate::app_state::AppState;
use crate::pdm_docs::{PICTURE_PX, THUMB_PX, Thumb};
use crate::pdm_link::layout::{PICTURE, THUMBNAIL};
use crate::pdm_worker::Apply;
use cad_core::ids::DocId;
use cad_words::ui::pdm_work as words;
use futures::FutureExt as _;
use pdm_protocol::{BranchId, ItemSummary, VersionId};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The working copies' pictures drawn here, by branch.
#[derive(Clone, Debug, Default)]
pub struct WorkPictures {
    /// Draws asked for: one that answers after a later one was asked is
    /// not put in place (two saves close together, the first drawn last).
    asked: HashMap<BranchId, u64>,
    /// Bumped whenever the picture in a branch's folder changes, drawn or
    /// gone: the views load it again, since GPUI keeps an image by its
    /// path and the file keeps its name.
    shown: HashMap<BranchId, u64>,
}

impl WorkPictures {
    /// A branch's picture changed on disk.
    pub(crate) fn changed(&mut self, branch: BranchId) {
        *self.shown.entry(branch).or_default() += 1;
    }

    /// The next draw for `branch`: its number.
    fn ask(&mut self, branch: BranchId) -> u64 {
        let n = self.asked.entry(branch).or_default();
        *n += 1;
        *n
    }

    /// Whether draw `n` is still the last asked for `branch`.
    fn last(&self, branch: BranchId, n: u64) -> bool {
        self.asked.get(&branch) == Some(&n)
    }
}

/// An item's working copy on this computer, as its pictures show it.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkHere {
    /// The branch it is on.
    pub branch: BranchId,
    /// Its branch's folder in the cache: the pictures are in it.
    pub folder: PathBuf,
    /// How often its picture changed ([`WorkPictures`]): what the views
    /// key the image they load on.
    pub shown: u64,
    /// The version it stands on, when the item's branches are loaded:
    /// its picture until the first save draws one.
    pub stands_on: Option<VersionId>,
}

impl WorkHere {
    pub fn thumbnail(&self) -> PathBuf {
        self.folder.join(THUMBNAIL)
    }

    pub fn picture(&self) -> PathBuf {
        self.folder.join(PICTURE)
    }
}

/// What a draw made.
#[derive(Debug)]
enum Drawn {
    /// Nothing to draw (no bodies shown): the picture goes, and the
    /// version's shows instead.
    Nothing,
    /// Each picture written beside its place, to be renamed into it:
    /// (written, its place).
    Pictures(Vec<(PathBuf, PathBuf)>),
}

impl AppState {
    /// `item`'s working copy here, when the user holds one of its
    /// branches' locks as last taken or committed from this computer
    /// (where its working copy is up to date; a lock is the person's). Read from the summary and the settings only:
    /// the lists ask it for every row, every frame.
    pub fn pdm_work_here(&self, s: &ItemSummary) -> Option<WorkHere> {
        let me = self.pdm.me.as_ref()?;
        let lock = s
            .locks
            .iter()
            .find(|k| k.user.id == me.user.id && self.pdm_this_computer(k.device.id))?;
        let folder = self
            .pdm_cache_root()?
            .join(s.id.0.to_string())
            .join(lock.branch.0.to_string());
        let stands_on = self
            .pdm
            .details
            .get(&s.id)
            .and_then(|d| d.item.as_ref())
            .and_then(|i| i.branches.iter().find(|b| b.id == lock.branch))
            .map(|b| b.head);
        Some(WorkHere {
            branch: lock.branch,
            folder,
            shown: self.pdm.work.shown.get(&lock.branch).copied().unwrap_or(0),
            stands_on,
        })
    }

    /// A save finished: a working copy's picture is drawn again, off the
    /// UI thread, and put beside it once drawn. Any other file draws
    /// nothing. A part showing another configuration than its default has
    /// its default meshed by the engine first.
    pub(crate) fn pdm_draw_work(&mut self, doc: DocId) {
        if self.pdm_link(doc).filter(|l| l.editing).is_none() {
            return;
        }
        if let Some(id) = self
            .doc(doc)
            .and_then(crate::app_state::OpenDocument::picture_configuration)
        {
            let mesh = self.view_mesh();
            self.worker
                .submit_as(crate::busy::Task::Background, move |k| {
                    let pictured = crate::app_state::block(crate::pdm_docs::AsDefault::of(
                        k,
                        doc,
                        Some(id),
                        mesh,
                    ));
                    crate::app_state::KernelReply::PdmWorkPictured { doc, pictured }
                });
            return;
        }
        self.pdm_draw_work_as(doc, None);
    }

    /// [`Self::pdm_draw_work`] with the default configuration as the
    /// engine meshed it, where another shows.
    pub(crate) fn pdm_draw_work_as(
        &mut self,
        doc: DocId,
        pictured: Option<Box<crate::pdm_docs::AsDefault>>,
    ) {
        let Some(l) = self.pdm_link(doc).filter(|l| l.editing) else {
            return;
        };
        let (item, Some(branch)) = (l.item, l.branch()) else {
            return;
        };
        let Some(root) = self.pdm_cache_root() else {
            return;
        };
        let folder = root.join(item.0.to_string()).join(branch.0.to_string());
        let thumb = self.pdm_thumbnail_as(doc, pictured.as_deref());
        let n = self.pdm.work.ask(branch);
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        // no connection's: a picture is drawn offline too
        w.spawn_any(move |_| {
            async move {
                let drawn = tokio::task::spawn_blocking(move || draw(thumb, &folder, n))
                    .await
                    .unwrap_or_else(|e| Err(cad_words::Text::verbatim(e.to_string())));
                Box::new(move |s: &mut AppState| s.pdm_work_drawn(branch, n, drawn)) as Apply
            }
            .boxed()
        });
    }

    /// A draw answered: put in place when it is still the last asked for,
    /// else let go. One that failed (no GPU) leaves the picture there was.
    fn pdm_work_drawn(&mut self, branch: BranchId, n: u64, drawn: Result<Drawn, cad_words::Text>) {
        let last = self.pdm.work.last(branch, n);
        let changed = match drawn {
            Ok(Drawn::Pictures(written)) => {
                let mut placed = false;
                for (from, to) in written {
                    // the folder gone meanwhile (the branch deleted): nothing
                    if last && std::fs::rename(&from, &to).is_ok() {
                        placed = true;
                    } else {
                        let _ = std::fs::remove_file(&from);
                    }
                }
                placed
            }
            Ok(Drawn::Nothing) => {
                let folder = self.pdm_work_folder(branch).filter(|_| last);
                for name in [THUMBNAIL, PICTURE] {
                    if let Some(f) = &folder {
                        let _ = std::fs::remove_file(f.join(name));
                    }
                }
                folder.is_some()
            }
            Err(e) => {
                log::warn!("the working copy's picture was not drawn: {e}");
                false
            }
        };
        if changed {
            self.pdm.work.changed(branch);
        }
    }

    /// The folder of `branch`'s working copy, from a document open on it.
    fn pdm_work_folder(&self, branch: BranchId) -> Option<PathBuf> {
        let l = self
            .pdm
            .docs
            .links
            .values()
            .find(|l| l.branch() == Some(branch))?;
        Some(
            self.pdm_cache_root()?
                .join(l.item.0.to_string())
                .join(branch.0.to_string()),
        )
    }
}

/// Draws a working copy's picture at both sizes into `folder`, each
/// beside its place under a name of draw `n`'s, so a picture half written
/// is never shown and two draws never write one file.
fn draw(thumb: Option<Thumb>, folder: &Path, n: u64) -> Result<Drawn, cad_words::Text> {
    let Some(thumb) = thumb else {
        return Ok(Drawn::Nothing);
    };
    let pngs = thumb.pngs(&[THUMB_PX, PICTURE_PX])?;
    let mut written = Vec::new();
    for (name, png) in [THUMBNAIL, PICTURE].into_iter().zip(pngs) {
        let from = folder.join(format!("{name}.{n}.part"));
        if let Err(e) = std::fs::write(&from, png) {
            for (w, _) in &written {
                let _ = std::fs::remove_file(w);
            }
            return Err(words::from_cannot_be_written_e(&e, &from.display()));
        }
        written.push((from, folder.join(name)));
    }
    Ok(Drawn::Pictures(written))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_draw_asked_for_is_put_in_place() {
        let mut w = WorkPictures::default();
        let b = BranchId::new();
        let first = w.ask(b);
        let second = w.ask(b);
        assert!(!w.last(b, first));
        assert!(w.last(b, second));
        // another branch's draws are its own
        let other = BranchId::new();
        let n = w.ask(other);
        assert!(w.last(other, n));
        assert!(w.last(b, second));
    }

    #[test]
    fn a_draw_answered_out_of_turn_is_let_go_and_the_last_put_in_place() {
        let mut s = crate::files::tests::state();
        let b = BranchId::new();
        let dir = crate::files::tests::scratch("work-picture");
        std::fs::create_dir_all(&dir).unwrap();
        let written = |n: u64| {
            let from = dir.join(format!("{THUMBNAIL}.{n}.part"));
            std::fs::write(&from, format!("draw {n}")).unwrap();
            Drawn::Pictures(vec![(from, dir.join(THUMBNAIL))])
        };
        let first = s.pdm.work.ask(b);
        let second = s.pdm.work.ask(b);
        // the second answers first
        s.pdm_work_drawn(b, second, Ok(written(second)));
        assert_eq!(s.pdm.work.shown.get(&b), Some(&1));
        s.pdm_work_drawn(b, first, Ok(written(first)));
        assert_eq!(
            std::fs::read_to_string(dir.join(THUMBNAIL)).unwrap(),
            format!("draw {second}")
        );
        assert!(!dir.join(format!("{THUMBNAIL}.{first}.part")).exists());
        // the views were told once, for the one put in place
        assert_eq!(s.pdm.work.shown.get(&b), Some(&1));
        // one that failed leaves it, and tells nobody
        let third = s.pdm.work.ask(b);
        s.pdm_work_drawn(b, third, Err(cad_words::Text::verbatim("no GPU")));
        assert!(dir.join(THUMBNAIL).is_file());
        assert_eq!(s.pdm.work.shown.get(&b), Some(&1));
    }

    #[test]
    fn nothing_to_draw_writes_nothing() {
        let dir = crate::files::tests::scratch("work-picture-none");
        assert!(matches!(draw(None, &dir, 1), Ok(Drawn::Nothing)));
        assert!(!dir.join(THUMBNAIL).exists());
    }
}
