//! Leaving a merge. A merge keeps what the user
//! selected with the tab it runs in and nowhere else, so Esc, Cancel, closing
//! the tab and quitting ask first where something was selected; with nothing
//! selected there is nothing to lose, and nothing is asked. However it is
//! left, a branch locked for the merge alone is let go.

use crate::app_state::AppState;
use crate::kit::c;
use crate::pdm_dialogs::Dialog;
use crate::pdm_marks::{Btn, btn};
use cad_core::ids::DocId;
use cad_words::ui::pdm_merge_leave as words;
use gpui::prelude::*;
use gpui::{AnyElement, Entity, FontWeight, div, px};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// What the merge is left for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaving {
    /// The part, as ever.
    Merge,
    /// Its tab closes.
    Tab,
    /// The app quits.
    App,
}

/// A merge cancelled as the app quits: `locked`, the part whose branch was
/// locked for it, still to be let go. Neither is waited for past `until`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct QuitWaits {
    locked: Option<DocId>,
    until: Instant,
}

const QUIT_WAITS: Duration = Duration::from_secs(3);

impl AppState {
    /// How many conflicts have a side selected in the merge running in `doc`:
    /// what leaving it loses.
    fn merge_selected(&self, doc: DocId) -> usize {
        self.merge_of(doc).map_or(0, |m| m.answers.len())
    }

    /// Asks before the merge in `doc` is left; false where it has nothing to
    /// lose, or none runs.
    pub(crate) fn merge_asks(&mut self, doc: DocId, leaving: Leaving) -> bool {
        if self.merge_selected(doc) == 0 {
            return false;
        }
        let drawing = crate::pdm_docs::as_drawing(doc);
        if let Some(i) = drawing.and_then(|id| self.drawings.iter().position(|d| d.id == id)) {
            self.show_drawing(i);
        } else if let Some(i) = self.documents.iter().position(|d| d.id == doc) {
            self.show_part(i);
        }
        self.pdm.view.dialog = Some(Dialog::LeaveMerge { doc, leaving });
        true
    }

    /// As the app quits: the first merge that would lose something is asked
    /// about.
    pub(crate) fn merge_asks_quitting(&mut self) -> bool {
        self.merge_docs()
            .into_iter()
            .any(|doc| self.merge_asks(doc, Leaving::App))
    }

    /// `pdm.merge_cancel`: Cancel, asking first unless `{"force": true}`.
    pub(crate) fn merge_cancel(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let force = args.get("force").and_then(Value::as_bool) == Some(true);
        let doc = self.merge_showing();
        if !force && doc.is_some_and(|doc| self.merge_asks(doc, Leaving::Merge)) {
            return Ok(());
        }
        self.merge_end(false)
    }

    /// The merge in `doc` is over: a question about leaving it goes, where an
    /// agent finished or cancelled it meanwhile.
    pub(crate) fn merge_over(&mut self, doc: DocId) {
        let view = &mut self.pdm.view;
        if matches!(&view.dialog, Some(Dialog::LeaveMerge { doc: d, .. }) if *d == doc) {
            view.dialog = None;
        }
    }

    /// The question's answer: the merge is left.
    pub(crate) fn merge_leave(
        &mut self,
        doc: DocId,
        leaving: Leaving,
    ) -> Result<(), cad_words::Text> {
        self.pdm.view.dialog = None;
        match leaving {
            Leaving::Merge => self.merge_end(false),
            Leaving::Tab => {
                // a drawing is as it was before the merge: its own work is
                // still asked about
                let drawing = crate::pdm_docs::as_drawing(doc)
                    .and_then(|id| self.drawings.iter().position(|d| d.id == id));
                if let Some(i) = drawing {
                    self.merge_closing(doc);
                    return self.run_result("file.close", json!({ "drawing": i }));
                }
                self.run_result("file.close", json!({ "doc": doc.0, "merge": "leave" }))
            }
            // taken back before anything can be saved of it
            Leaving::App => {
                let merging = self.merge_of(doc);
                let locked = merging.filter(|m| m.took && m.clean).map(|_| doc);
                self.merge_end(false)?;
                self.files.quit_after_merge = Some(QuitWaits {
                    locked,
                    until: Instant::now() + QUIT_WAITS,
                });
                Ok(())
            }
        }
    }

    /// Whether a merge cancelled to quit is still being taken back; once it
    /// is, the app goes on quitting, asking what it asks.
    pub(crate) fn merge_holds_quit(&mut self) -> bool {
        let Some(w) = self.files.quit_after_merge else {
            return false;
        };
        let undoing = self.worker.every_busy().any(|b| b.pending());
        let locked = |d| self.pdm_access(d).is_editing();
        if (undoing || w.locked.is_some_and(locked)) && Instant::now() < w.until {
            return true;
        }
        self.files.quit_after_merge = None;
        if let Err(why) = self.run_result("file.quit", json!({ "update": self.updates.after_quit }))
        {
            self.say_status(why, true);
        }
        false
    }

    /// The tab of `doc` closes, a merge running in it: the branch locked for
    /// the merge is let go while the tab can still say which it is. One saved
    /// with the merge in it, then gone back to, holds work: its lock stays.
    pub(crate) fn merge_closing(&mut self, doc: DocId) {
        let Some(m) = self.merge_take(doc) else {
            return;
        };
        self.merge_over(doc);
        if m.took
            && m.clean
            && let Err(why) = self.pdm_unlock(&json!({ "doc": doc.0, "discard": true }))
        {
            log::warn!(
                "the branch locked for a merge stays locked: {}",
                why.english()
            );
        }
    }

    /// The conflicts left in a merge finished in `doc` and not committed yet,
    /// and the branch merged, whose side a commit leaves out.
    pub(crate) fn merge_not_resolved(&self, doc: DocId) -> Option<(usize, String)> {
        let (_, from) = self.merge_waiting(doc)?;
        let left = self.merge_kept(doc)?.left;
        (left > 0).then_some((left, from))
    }
}

/// The question, over the merge.
pub fn dialog(st: &Entity<AppState>, state: &AppState) -> Option<AnyElement> {
    let Some(Dialog::LeaveMerge { doc, leaving }) = state.pdm.view.dialog.clone() else {
        return None;
    };
    let t = &state.theme;
    let (title, go) = match leaving {
        Leaving::Merge => (
            words::CANCEL_THE_MERGE.text().to_owned(),
            words::CANCEL_MERGE,
        ),
        Leaving::Tab => (
            words::cancel_the_merge_and_close(&state.merge_doc_name(doc)?).to_string(),
            words::CANCEL_MERGE_AND_CLOSE,
        ),
        Leaving::App => (
            words::CANCEL_THE_MERGE_AND_QUIT.text().to_owned(),
            words::CANCEL_MERGE_AND_QUIT,
        ),
    };
    let mut scrim = t.ui.shadow;
    scrim.a = 0.5;
    Some(
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(c(scrim))
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .w(px(400.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .p(px(18.))
                    .rounded(crate::kit::radius(12.))
                    .bg(c(t.ui.bg_surface))
                    .border_1()
                    .border_color(c(t.ui.border))
                    .shadow(crate::kit::float_shadow(t, 12., 36.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(t.ui.text_strong))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c(t.ui.text_muted))
                            .child(
                                words::what_you_selected_will_be_lost(&state.merge_selected(doc))
                                    .to_string(),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .child(btn(
                                st,
                                t,
                                "merge-leave-stay",
                                words::KEEP_MERGING.text(),
                                None,
                                Btn::Outline,
                                "pdm.dismiss",
                                json!({}),
                            ))
                            .child(btn(
                                st,
                                t,
                                "merge-leave-go",
                                go.text(),
                                None,
                                Btn::Danger,
                                "pdm.dialog",
                                json!({ "what": "go" }),
                            )),
                    ),
            )
            .into_any_element(),
    )
}
