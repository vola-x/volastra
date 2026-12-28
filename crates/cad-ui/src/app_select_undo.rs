//! Selections as steps of Undo in Freeform: a click, a box, Select All, Esc and a
//! tree row each make one step, `SELECT_STEP`, whose Undo puts back what was
//! selected before and whose Redo what was after. The selection is the
//! document's, the Curves' editor following it (`app_curves`), so one list
//! holds both. Display-only, as Hide and Show are (`SHOWN_STEPS`): it never
//! makes the part unsaved or a change to commit. Only the user's own
//! gestures make one, never what a command selects as it acts (Duplicate's
//! copy, a deletion's going), nor picks while a tool, a transform or a
//! gesture on the Curves runs (a drawing tool armed and idle is none). A child module of `app_state`.

use super::*;
use cad_words::ui::app_select_undo as words;

/// The name of a selection's step in Undo.
pub const SELECT_STEP: cad_words::Msg = words::SELECT;

/// The commands that only select: each one gesture.
pub const SELECTING: [&str; 9] = [
    "selection.set",
    "selection.clear",
    "selection.all",
    "selection.body",
    "sketch.select_chain",
    // the selection changed to another kind: at once for
    // Bodies, else in the engine's answer, which is a step as it comes
    "selection.to_points",
    "selection.to_edges",
    "selection.to_faces",
    "selection.to_bodies",
];

impl OpenDocument {
    /// Whether a change of selection now is a step of its own: Freeform, the
    /// model, nothing running that takes picks or holds a step open.
    fn selection_steps(&self) -> bool {
        self.is_free()
            && matches!(self.mode, Mode::Model)
            && self.feature_tool.is_none()
            && self.curves_move.is_none()
            && self.curves_fit.is_none()
            && self.ref_image_tool.is_none()
            && self.freestyle.is_none()
            && self.curves_gesture.is_none()
            && self.state.part.is_some()
            // a drawing tool armed in the Curves takes no picks until it
            // places a point; mid-curve, it does
            && self.editor.as_ref().is_none_or(|e| {
                !e.tool.as_ref().is_some_and(|t| t.busy())
                    && matches!(e.mode, crate::sketch_edit::EditMode::Select)
            })
    }
}

impl AppState {
    /// `f`, a gesture that may select: what it changed of the selection is
    /// one step of the part's Undo (`SELECT_STEP`). Nested, the outermost
    /// keeps it.
    pub(crate) fn selecting<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        if self.selecting {
            return f(self);
        }
        let before = self
            .active()
            .filter(|d| d.selection_steps())
            .map(|d| (d.id, d.selection.clone()));
        self.selecting = true;
        let r = f(self);
        self.selecting = false;
        if let Some((doc, before)) = before {
            self.keep_selection(doc, before);
        }
        r
    }

    /// The selection changed from `before`: one step, named `SELECT_STEP`,
    /// the change the app's (`AppStep::Selected`), the engine keeping its
    /// number (`part.library_step`), as `keep_shown` does.
    fn keep_selection(&mut self, doc: DocId, before: Selection) {
        let Some(d) = self.active().filter(|d| d.id == doc) else {
            return;
        };
        // a click that began a gesture on the Curves (a drag) is that
        // gesture's
        if !d.selection_steps() || d.selection.items == before.items {
            return;
        }
        let after = d.selection.clone();
        let number = self.next_library_step;
        self.next_library_step += 1;
        self.library_steps
            .insert(number, crate::part_state::AppStep::Selected(before, after));
        let params = cad_protocol::methods::part::LibraryStepParams {
            doc,
            name: SELECT_STEP.into(),
            step: number,
            renames: vec![],
        };
        // the view changed at once: the engine's step holds nothing
        self.worker
            .submit_as(crate::busy::Task::Background, move |k| {
                match block(k.part_library_step(params)) {
                    Ok(tree) => KernelReply::PartChanged { doc, tree },
                    Err(e) => KernelReply::Failed {
                        doc: Some(doc),
                        what: SELECT_STEP.into(),
                        message: human_text(&e),
                        leave_sketch: false,
                    },
                }
            });
    }

    /// A selection's step undone or redone: `to` selected again, what of it
    /// is gone left out, the Curves' editor following.
    pub(crate) fn restore_selection(&mut self, doc: DocId, to: &Selection) {
        let Some(d) = self.doc_mut(doc) else {
            return;
        };
        let objects = &d.state.objects;
        let mut to = to.clone();
        to.items.retain(|i| objects.contains_key(&i.object));
        d.selection = to;
        d.why = None;
        self.measure_selection(doc);
        self.ask_element_ids(doc);
        self.curves_follow_selection();
    }
}
