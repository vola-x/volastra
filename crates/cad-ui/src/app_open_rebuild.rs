//! A part rebuilding as it opens: the held rebuild that
//! follows a deferred open, what the engine says of it as it goes, its end,
//! and closing the part while it runs. Any other rebuild the app holds for
//! shows the same while the hold does: begun when the
//! engine says how far it is, ended when the job the app waits on is
//! answered. The state and its words are `open_rebuild`'s.

use super::*;
use crate::open_rebuild::{Kind, Rebuild};
use cad_protocol::methods::doc::RebuildDue;
use cad_protocol::methods::events::RebuildProgress;
use cad_words::ui::app_open_rebuild as words;

impl AppState {
    /// Part `id`, open on what its file kept, builds what `due` says in
    /// its own lane, holding that part alone.
    pub(crate) fn begin_open_rebuild(&mut self, id: DocId, due: &RebuildDue, file: &str) {
        let now = Instant::now();
        let Some(d) = self.doc_mut(id) else { return };
        d.rebuild = Some(Rebuild::new(due, file, now));
        // what the file kept is drawn first: the rebuild starts once its
        // meshes are in (`open_rebuild_go`), else they would wait behind it
        if !d.loading {
            self.open_rebuild_go(id);
        }
    }

    /// The saved geometry of part `id` is in: what is due builds now, if it
    /// has not started.
    pub(crate) fn open_rebuild_go(&mut self, id: DocId) {
        let Some(r) = self.doc_mut(id).and_then(|d| d.rebuild.as_mut()) else {
            return;
        };
        if r.sent || !r.running() {
            return;
        }
        r.sent = true;
        // nothing of the rest of the app waits on it: its own pill, faint
        // panes and picks off are the part's alone (`AppState::run`)
        let task = Task::Background;
        let was = self.worker.lane;
        self.worker.lane = crate::engines::engine_of(id);
        self.worker.submit_as(task, move |k| {
            KernelReply::Files(crate::files::FileReply::Rebuilt {
                doc: id,
                tree: block(k.doc_rebuild(id))
                    .map(Box::new)
                    .map_err(|e| human_text(&e)),
            })
        });
        self.worker.lane = was;
    }

    /// What the engine said of a rebuild (`doc.progress`).
    pub(super) fn open_rebuild_heard(&mut self, params: Value) {
        let Ok(p) = serde_json::from_value::<RebuildProgress>(params) else {
            return;
        };
        let asked = self
            .worker
            .busy(crate::engines::engine_of(p.doc))
            .waited_since();
        let Some(d) = self.doc_mut(p.doc) else { return };
        match d.rebuild.as_mut() {
            Some(r) if r.running() => r.heard(&p),
            // any other rebuild while the app waits on the part's engine; one said after that job was answered is
            // past, and begins nothing, nor does one's last word (all built)
            // read after its job, while the next waits
            _ => {
                if let Some(asked) = asked
                    && p.built.len() < p.total as usize
                {
                    let failing = d
                        .failures()
                        .into_iter()
                        .map(|n| n.as_str().to_owned())
                        .collect();
                    d.rebuild = Some(Rebuild::held(&p, asked, failing));
                }
            }
        }
    }

    /// The rebuild of part `doc` ended: its tree in and its meshes asked
    /// again, the card saying so. A part closed meanwhile is gone: nothing
    /// to do.
    pub(crate) fn open_rebuilt(
        &mut self,
        doc: DocId,
        tree: Result<Box<DocumentState>, cad_words::Text>,
    ) {
        let now = Instant::now();
        // what a click said while it rebuilt is no longer so
        if self
            .status
            .as_ref()
            .is_some_and(|(s, _)| s.id() == Some("ui-app-state-still-rebuilding-label"))
        {
            self.status = None;
        }
        let Some(d) = self.doc_mut(doc) else { return };
        let Some(rebuild) = d.rebuild.as_ref().filter(|r| r.opening()) else {
            return;
        };
        match tree {
            Ok(tree) => {
                let failed: Vec<(String, String)> = rebuild
                    .due
                    .iter()
                    .filter_map(|name| tree.objects.iter().find(|(n, _)| n.as_str() == name))
                    .filter(|(_, o)| {
                        matches!(o.status, cad_core::document::ObjectStatus::Error { .. })
                    })
                    .map(|(n, o)| (n.as_str().to_owned(), o.label.clone()))
                    .collect();
                if let Some(r) = d.rebuild.as_mut() {
                    r.finish(now, failed);
                }
                self.apply_reply(KernelReply::Tree { doc, tree: *tree });
                // opened, not changed: as built now is as saved
                if let Some(d) = self.doc_mut(doc) {
                    d.saved = crate::files::SavedMark::of(d);
                }
            }
            Err(message) => {
                if let Some(r) = d.rebuild.as_mut() {
                    r.finish(now, vec![]);
                }
                let label = d.state.label.clone();
                self.toast(
                    false,
                    words::label_could_not_be_rebuilt(&label),
                    Some(message.into()),
                    None,
                );
                if let Some(d) = self.doc_mut(doc) {
                    d.rebuild = None;
                }
            }
        }
    }

    /// The finished cards that have said what they had to go, and each
    /// held rebuild shown once its hold shows and ended once the job it was
    /// part of is answered; whether any rebuild's card or pill changes as
    /// time passes (it animates).
    pub(super) fn open_rebuild_tick(&mut self, now: Instant) -> bool {
        let mut changed = false;
        // what the status bar said of a held rebuild that a card now says
        let mut card = None;
        for d in &mut self.documents {
            let busy = self.worker.busy(crate::engines::engine_of(d.id));
            if let Some(r) = d.rebuild.as_mut().filter(|r| !r.opening() && r.running()) {
                if !r.shown && busy.held().is_some() {
                    r.shown = true;
                }
                if busy.waited_since().is_none() {
                    // answered, its tree taken: what it broke, as the status
                    // bar counts it (`take_tree`)
                    let failed: Vec<(String, String)> = match &r.kind {
                        Kind::Held { failing_before } => d
                            .state
                            .part
                            .iter()
                            .flat_map(|b| &b.features)
                            .filter(|f| {
                                !f.kind.is_sketch()
                                    && matches!(f.status, ObjectStatus::Error { .. })
                                    && !failing_before.contains(f.name.as_str())
                                    && r.due.iter().any(|n| n == f.name.as_str())
                            })
                            .map(|f| (f.name.as_str().to_owned(), f.label.clone()))
                            .collect(),
                        Kind::Opening => vec![],
                    };
                    let took = now.saturating_duration_since(r.started);
                    // a time under `busy::TIME_AFTER` would only flicker past;
                    // one stopped, failed or gone with its engine is not
                    // rebuilt, and what the hold's Stop or the failure said
                    // stands alone
                    if r.shown
                        && r.complete()
                        && (!failed.is_empty() || took >= crate::busy::TIME_AFTER)
                    {
                        card = Some(!failed.is_empty());
                        r.finish(now, failed);
                    } else {
                        d.rebuild = None;
                    }
                    changed = true;
                }
            }
            if d.rebuild.as_ref().is_some_and(|r| r.said(now)) {
                d.rebuild = None;
                changed = true;
            }
            changed |= d.rebuild.is_some();
        }
        // the card says it, once: what failed (in the triangle's words, as
        // an error) or Rebuild's "Rebuilt" goes from the status bar
        if let Some(failed) = card
            && self.status.as_ref().is_some_and(|(s, care)| {
                // in whichever language it was said
                if failed {
                    *care
                } else {
                    cad_words::ui::app_state::REBUILT.made(&s.render())
                }
            })
        {
            self.status = None;
        }
        changed
    }

    /// The part showing, rebuilding or just finished, while its marks,
    /// pill or card show (a held rebuild only once its hold shows).
    pub fn open_rebuild_shown(&self) -> Option<&Rebuild> {
        self.active()
            .and_then(|d| d.rebuild.as_ref())
            .filter(|r| r.shown)
    }

    /// The part showing is still rebuilding as it opened: its hold lets its
    /// close through (`AppState::run`). A held rebuild is the hold's.
    pub(crate) fn open_rebuild_running(&self) -> bool {
        self.open_rebuild_shown()
            .is_some_and(Rebuild::opening_running)
    }

    /// The part showing's held rebuild, while its hold shows it: the hold's
    /// pill is the rebuild's.
    pub fn held_rebuild(&self) -> Option<&Rebuild> {
        self.open_rebuild_shown()
            .filter(|r| !r.opening() && r.running())
    }

    /// The finished card's Close: it goes.
    pub(crate) fn open_rebuild_dismiss(&mut self) {
        if let Some(d) = self.active_mut() {
            d.rebuild = None;
        }
    }

    /// Part `id` closes while it rebuilds as it opened (Stop, its tab's
    /// close): nothing waits on the rebuild. Its engine holds nothing else,
    /// so it goes at once; else the engine is told to stop, and closes the
    /// part once it has. Whether its engine went with it.
    pub(crate) fn stop_open_rebuild(&mut self, id: DocId) -> bool {
        let n = crate::engines::engine_of(id);
        let alone = self
            .documents
            .iter()
            .filter(|d| crate::engines::engine_of(d.id) == n)
            .count()
            == 1;
        let pool = self.worker.pool.as_ref();
        if alone && pool.is_some_and(|p| p.kills(n)) {
            if let Some(p) = pool {
                p.forget(n);
            }
            log::info!("closing a part while it rebuilds: its engine {n} stops");
            return true;
        }
        log::info!("closing a part while it rebuilds: engine {n} told to stop");
        match pool.and_then(|p| p.client(n)) {
            Some(client) => client.kernel_stop(),
            None => {
                let was = self.worker.lane;
                self.worker.lane = n;
                self.worker.submit_as(Task::Background, |k| {
                    k.kernel_stop();
                    KernelReply::Closed
                });
                self.worker.lane = was;
            }
        }
        false
    }
}
