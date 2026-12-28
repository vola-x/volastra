//! A document that cannot be changed here, looked at: a released or committed version, or a branch that
//! is not locked here, someone else's among them. Its features, sketches,
//! mates and patterns open in their panels with every control greyed, so
//! how it was made can be read; nothing of it changes, and nothing offers to
//! start a branch but the banner over the view.
//!
//! What is opened so is marked `viewing` (`FeatureTool`, `SketchSession`,
//! `MateTool`, `PatternTool`, `RefImageTool`; a sketch's editor `read_only`): the engine is
//! asked for no step of Undo, and closing it keeps and discards nothing.
//! Once the document can be changed (a branch started, its branch locked)
//! what is open is opened to change, where it is. A child module of
//! `app_state` (declared there). GPUI-free.

use super::*;

/// What the document showing refuses, worked out once for what is drawn
/// (a bar, a menu, a panel): which commands change it, and why they cannot
/// where it cannot be changed here.
#[derive(Clone, Debug, Default)]
pub struct ReadOnly {
    /// Why it cannot be changed here: `None` where it can.
    why: Option<cad_words::Text>,
    drawing: bool,
    /// Its next Undo or Redo changes only what shows, or there is none.
    undo_shows: bool,
    redo_shows: bool,
    /// Something of it is open to change, its lock gone since.
    changing: bool,
}

impl ReadOnly {
    /// Whether the document cannot be changed here.
    pub fn on(&self) -> bool {
        self.why.is_some()
    }

    /// Why it cannot be changed here, as a greyed control's tooltip says it.
    pub fn why(&self) -> Option<String> {
        self.why.as_ref().map(ToString::to_string)
    }

    /// Why `id` is refused on it, if it is.
    pub fn refuses(&self, id: &str) -> Option<&cad_words::Text> {
        use crate::pdm_docs::{changes_drawing, opens_to_look, refused_to_look};
        let why = self.why.as_ref()?;
        let refused = if self.drawing {
            changes_drawing(id)
        } else {
            match id {
                "edit.undo" if self.undo_shows => false,
                "edit.redo" if self.redo_shows => false,
                _ if opens_to_look(id) => self.changing && !CANCELS.contains(&id),
                _ => refused_to_look(id),
            }
        };
        refused.then_some(why)
    }
}

/// What closes something open without keeping it.
const CANCELS: &[&str] = &[
    "feature.cancel",
    "mate.cancel",
    "pattern.cancel",
    "ref_image.cancel",
    "sketch.discard",
];

/// What was open as a document's file was read again, to open again from
/// the new one ([`AppState::open_again`]).
#[derive(Clone, Debug)]
pub enum OpenAgain {
    Feature(ObjectName),
    Sketch(ObjectName),
    Mate(ObjectName),
    Pattern(ObjectName),
}

/// What is open in a document's panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Open {
    Nothing,
    /// Only to look at.
    Viewed,
    /// To change it.
    Changed,
}

impl OpenDocument {
    fn opened(&self) -> Open {
        let viewing = [
            self.feature_tool.as_ref().map(|t| t.viewing),
            self.ref_image_tool.as_ref().map(|t| t.viewing),
            self.session().map(|s| s.viewing),
            self.assembly
                .as_ref()
                .and_then(|v| v.mate.as_ref())
                .map(|t| t.viewing),
            self.assembly
                .as_ref()
                .and_then(|v| v.pattern.as_ref())
                .map(|t| t.viewing),
        ];
        match viewing.iter().flatten().next() {
            None => Open::Nothing,
            Some(true) => Open::Viewed,
            Some(false) => Open::Changed,
        }
    }

    /// Whether one is open to change it.
    pub fn changing(&self) -> bool {
        self.opened() == Open::Changed
    }

    /// Whether a feature, a sketch, a mate or a pattern of it is open only to
    /// look at.
    pub fn viewing(&self) -> bool {
        self.opened() == Open::Viewed
    }

    /// Lets go of what is open, its file being read again from a newer one
    /// (its branch's owner committed, or the branch was continued from its
    /// latest): the panel showed the version before, and its values kept
    /// would put those back over the newer ones. Kept in `open_again` until
    /// the document is back.
    pub(crate) fn let_go_open(&mut self) {
        // one being made new is not in the file: it goes
        let sketch = self
            .session()
            .filter(|s| !s.is_new)
            .and_then(|s| s.sketch.clone());
        if self.session().is_some() {
            self.mode = Mode::Model;
            self.editor = None;
        }
        let feature = self
            .feature_tool
            .take()
            .filter(|t| t.editing.is_some())
            .and_then(|t| t.feature);
        self.end_pane_sketches(false);
        self.ref_image_tool = None;
        self.before_tool = None;
        self.tool_shown = false;
        let (mate, pattern) = self.assembly.as_mut().map_or((None, None), |v| {
            (
                v.mate
                    .take()
                    .filter(|t| t.editing.is_some())
                    .and_then(|t| t.mate),
                v.pattern.take().and_then(|t| t.editing).map(|(n, _)| n),
            )
        });
        let open = feature
            .map(OpenAgain::Feature)
            .or(sketch.map(OpenAgain::Sketch))
            .or(mate.map(OpenAgain::Mate))
            .or(pattern.map(OpenAgain::Pattern));
        if open.is_some() {
            self.open_again = open;
        }
    }
}

impl AppState {
    /// Whether the document showing has something open only to look at.
    pub fn viewing(&self) -> bool {
        self.drawing().is_none() && self.active().is_some_and(OpenDocument::viewing)
    }

    /// Whether `doc` cannot be changed here, or not yet (its branch being
    /// brought up to date): what opens in it opens to look at.
    pub(crate) fn only_looks(&self, doc: DocId) -> bool {
        self.pdm.on()
            && (!self.pdm_access(doc).editable()
                || self.pdm_catching_up(doc)
                || self.merging_in(doc))
    }

    /// Why the document showing cannot be changed here, for a control drawn
    /// greyed ([`crate::kit::inert`]); `None` where it can.
    pub fn locked_why(&self) -> Option<gpui::SharedString> {
        self.read_only().why().map(Into::into)
    }

    /// What the document showing refuses now ([`ReadOnly`]).
    pub fn read_only(&self) -> ReadOnly {
        let why = self
            .pdm_active_doc()
            .and_then(|doc| self.pdm_change_refused(doc));
        if why.is_none() {
            return ReadOnly::default();
        }
        let shows = |steps: &[String]| {
            // most recent first: the next to go
            steps
                .first()
                .is_none_or(|s| crate::part_state::is_shown_step(s))
        };
        let d = self.active().filter(|_| self.drawing().is_none());
        ReadOnly {
            why,
            drawing: self.drawing().is_some(),
            undo_shows: d.is_some_and(|d| shows(&d.state.undo)),
            redo_shows: d.is_some_and(|d| shows(&d.state.redo)),
            changing: d.is_some_and(OpenDocument::changing),
        }
    }

    /// Enter, a right-click or Exit Sketch (`id`) would keep what is open to
    /// change in a document that cannot be changed here any more, its lock
    /// gone since: said, and it stays open, so nothing typed or drawn is
    /// lost. Its Cancel goes on.
    pub(crate) fn refuse_to_keep(&mut self, id: &str) -> bool {
        let Some(why) = self.read_only().refuses(id).cloned() else {
            return false;
        };
        self.pdm_light_banner();
        self.say(why, true);
        true
    }

    /// Each tick: the Curves' editor in Freeform takes changes only where the
    /// document does, and what is open to look at opens to change once the
    /// document can be changed here (New Branch From, Continue). `true` when
    /// something changed.
    pub(crate) fn follow_access(&mut self) -> bool {
        if !self.pdm.on() {
            return false;
        }
        if let Some(id) = self.drawing().map(|e| e.id) {
            let only_looks = self.only_looks(crate::pdm_docs::drawing_doc(id));
            let Some(e) = self.drawing_mut() else {
                return false;
            };
            let mut changed = e.read_only != only_looks;
            e.read_only = only_looks;
            if let Some(h) = e.sketch.as_mut() {
                changed |= h.editor.read_only != only_looks;
                h.editor.read_only = only_looks;
            }
            return changed;
        }
        let Some(doc) = self.active().map(|d| d.id) else {
            return false;
        };
        let only_looks = self.only_looks(doc);
        let mut changed = false;
        if let Some(d) = self.active_mut()
            && matches!(d.mode, Mode::Model)
            && let Some(e) = d.editor.as_mut()
            && e.read_only != only_looks
        {
            e.read_only = only_looks;
            changed = true;
        }
        // its file read again first, where its branch has moved on
        if only_looks || !self.viewing() || self.held_task().is_some() {
            return changed;
        }
        self.open_to_change(doc);
        true
    }

    /// Opens what [`OpenDocument::let_go_open`] let go of `doc` from the
    /// version it shows now, where the document is in front and still has
    /// it: to look at, or to change where it can be changed now.
    pub(crate) fn open_again(&mut self, doc: DocId) {
        let Some(what) = self.doc_mut(doc).and_then(|d| d.open_again.take()) else {
            return;
        };
        let front = self.drawing().is_none() && self.active().is_some_and(|d| d.id == doc);
        let Some(d) = self.active().filter(|_| front) else {
            return;
        };
        let has = |n: &ObjectName| d.state.objects.contains_key(n);
        match what {
            OpenAgain::Feature(n) if has(&n) => {
                if let Err(why) = self.edit_feature(n) {
                    self.say(why, true);
                }
            }
            OpenAgain::Sketch(n) if has(&n) => self.edit_sketch(n, Instant::now()),
            OpenAgain::Mate(n) => self.run("assembly.edit_mate", serde_json::json!({ "mate": n })),
            OpenAgain::Pattern(n) => {
                self.run("assembly.edit_pattern", serde_json::json!({ "pattern": n }))
            }
            OpenAgain::Feature(_) | OpenAgain::Sketch(_) => {}
        }
    }

    /// What is open to look at in `doc`, opened to change where it is.
    fn open_to_change(&mut self, doc: DocId) {
        let Some(d) = self.doc_mut(doc) else { return };
        if let Some(v) = d.assembly.as_mut() {
            if let Some(t) = v.mate.as_mut() {
                t.viewing = false;
            }
            if let Some(t) = v.pattern.as_mut() {
                t.viewing = false;
            }
        }
        if let Some(t) = d.ref_image_tool.as_mut() {
            t.viewing = false;
            return;
        }
        if let Some(t) = d.feature_tool.as_mut() {
            // one that does not build opens anew: opening to change is what
            // mends it
            let anew = t.error.is_some().then(|| t.feature.clone()).flatten();
            t.viewing = false;
            if let Some(feature) = anew {
                self.finish_feature();
                if let Err(why) = self.edit_feature(feature) {
                    self.say(why, true);
                }
            }
            return;
        }
        if let Some(s) = d.session_mut().filter(|s| s.viewing && !s.closing) {
            s.viewing = false;
            let (Some(name), label) = (s.sketch.clone(), s.label.clone()) else {
                return;
            };
            self.ask_sketch(doc, name, label, false);
        }
    }
}
