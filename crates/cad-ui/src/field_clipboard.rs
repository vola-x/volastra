//! Cut, copy and paste in whichever field is typed in, the same in every
//! one. Every field edits through `TextField` (a value
//! field through `ValueField` over it), but each surface that holds one
//! routed ⌘X, ⌘C and ⌘V by hand, and only five did, so a paste into
//! Imbrex's invitation link, Settings' search or a tool's value went
//! nowhere. Here the field typed in is found once, in the order the keys
//! reach fields (`Shell::key`, `AppState::modal_key`,
//! `AppState::text_input_chord`), the key done on it by
//! [`TextField::clip`], and what its surface does as its text changes
//! (a search runs, a value previews) done after, as a typed key does it.
//!
//! No GPUI here: the window reads the clipboard for ⌘V and writes what a
//! cut or copy gives it (`Shell::key`; under the harness and in tests the
//! scripts' own, `AppState::script_clipboard`, never the user's).

use crate::app_state::AppState;
use crate::text_field::{Clip, TextField};

impl AppState {
    /// ⌘X, ⌘C or ⌘V (`clip`) in the field typed in now. `pasted` is the
    /// clipboard's text for ⌘V. `None`: no field is typed in, and the key
    /// is the keymap's; `Some(text)`: the field took it, `text` what goes
    /// on the clipboard (a copy or a cut of a selection).
    ///
    /// A password's field takes a paste but gives nothing to copy or cut.
    /// While a question is asked over everything, nothing below it is
    /// pasted into.
    pub fn field_clip(&mut self, clip: Clip, pasted: Option<&str>) -> Option<Option<String>> {
        if self.question_asked() {
            return None;
        }
        let one = |f: &mut TextField| Some(f.clip(clip, pasted, false).0);
        // Choose Theme…'s query, over everything (`modal_key`): the first
        // theme found tried
        if self.theme_picker.is_some() {
            let p = self.theme_picker.as_mut()?;
            let (out, changed) = p.query.clip(clip, pasted, false);
            if changed {
                p.selected = 0;
                if let Some((id, ..)) =
                    crate::theme_picker::rows(self.omarchy.current.as_ref(), &p.query.text).first()
                {
                    let id = *id;
                    let _ = self.set_theme(id);
                }
            }
            return Some(out);
        }
        // the docks' group popover and Layout menu (`docks_key`)
        if (self.docks.popover.is_some() || self.docks.menu)
            && let Some(f) = self.docks.field.as_mut()
        {
            return one(f);
        }
        // Property Templates (`templates_key`)
        if let Some((_, f)) = self
            .property_templates
            .as_mut()
            .and_then(|d| d.typing.as_mut())
        {
            return one(f);
        }
        // Imbrex's question over Settings (Sign Out…, Delete Server…), then
        // Settings' own field and search, then Imbrex's fields
        if self.pdm_way_asking() && self.pdm.view.field.is_some() {
            return self.pdm_field_clip(clip, pasted);
        }
        if let Some(v) = self.settings_view.as_mut() {
            if let Some(f) = v.field.as_mut() {
                if crate::pdm_marks::is_secret(&f.key) && clip != Clip::Paste {
                    return Some(None);
                }
                let (out, changed) = f.buf.clip(clip, pasted, false);
                if changed {
                    f.suggestion = 0;
                }
                return Some(out);
            }
            if v.searching {
                return one(&mut v.search);
            }
            // Settings over the window: nothing under it is typed in
            if !v.embedded {
                return None;
            }
        }
        if self.pdm.view.field.is_some() {
            return self.pdm_field_clip(clip, pasted);
        }
        // Get Started and New Drawing take every key but their own
        // fields' (`modal_key`)
        if self.get_started || self.new_drawing.is_some() {
            return None;
        }
        // Customise Command Bar…'s name or search (`bar_custom_key`)
        if let Some(s) = self.bar_custom.as_mut()
            && let Some((what, f)) = s.naming.as_mut()
        {
            let (out, changed) = f.clip(clip, pasted, false);
            if changed && matches!(what, crate::bar_custom::Naming::Search) {
                s.search = f.text.clone();
            }
            return Some(out);
        }
        // the command palette's query: the list from its top again
        if let Some(p) = self.palette.as_mut() {
            let (out, changed) = p.query.clip(clip, pasted, false);
            if changed {
                p.selected = 0;
            }
            return Some(out);
        }
        // a drawing's field: a note's text keeps its lines
        if let Some(d) = self.drawing_mut()
            && d.editing.is_some()
        {
            let out = match (clip, pasted) {
                (Clip::Paste, Some(text)) => {
                    d.field_paste(text);
                    None
                }
                (Clip::Paste, None) => None,
                _ => d.field_copy(clip == Clip::Cut),
            };
            self.flush_drawings();
            return Some(out);
        }
        // a name or value typed in the part's panes
        if let Some(e) = self.active_mut().and_then(|d| d.pane.typing.as_mut()) {
            let (out, changed) = e.buf.clip(clip, pasted, false);
            if changed {
                self.preview_section_typing();
            }
            return Some(out);
        }
        // an extension's tree, a name typed
        if let Some(typing) = self.ext_tab_mut().and_then(|t| t.typing.as_mut()) {
            return one(&mut typing.buf);
        }
        // a value typed: a feature tool's, then the Mate tool's, Move or
        // Rotate Component's or the Curves', then Freestyle's
        if let Some(t) = self.active_mut().and_then(|d| d.feature_tool.as_mut())
            && let Some(out) = t.entry_clip(clip, pasted)
        {
            self.flush_feature();
            return Some(out);
        }
        if let Some(f) = self.assembly_entry_mut() {
            return Some(value_clip(f, clip, pasted));
        }
        if let Some(f) = self
            .active_mut()
            .and_then(|d| d.freestyle.as_mut())
            .and_then(|f| f.typed.as_mut())
        {
            return Some(value_clip(f, clip, pasted));
        }
        // a sketch's value, a dimension's or a tool's (a part's, a
        // drawing's, or one a feature's pane shows)
        let pane = self.active().is_some_and(|d| d.pane_editor().is_some());
        let e = self.typing_editor_mut().filter(|e| e.typing())?;
        let out = match (clip, pasted) {
            (Clip::Paste, Some(text)) => {
                e.field_paste(text);
                None
            }
            (Clip::Paste, None) => None,
            _ => e.field_copy(clip == Clip::Cut),
        };
        if pane {
            self.flush_pane_sketches();
        } else {
            self.after_sketch_keys();
        }
        Some(out)
    }

    /// The clipboard's key in Imbrex's field typed in: what it typed is
    /// the dialog's at once, and a search finds, an invitation's link is
    /// asked about, as when it is typed (`pdm_text_changed`). A
    /// message keeps its lines.
    fn pdm_field_clip(&mut self, clip: Clip, pasted: Option<&str>) -> Option<Option<String>> {
        let f = self.pdm.view.field.as_mut()?;
        if f.secret && clip != Clip::Paste {
            return Some(None);
        }
        let lines = crate::pdm_view::is_message(&f.key);
        let (out, changed) = f.buf.clip(clip, pasted, lines);
        if changed {
            let (k, t) = (f.key.clone(), f.buf.text.clone());
            self.pdm.view.texts.insert(k.clone(), t);
            self.pdm_text_changed(&k);
        }
        Some(out)
    }

    /// A question over everything is asked (Delete's, Discard's, Quit
    /// Other's, a file's close and replace…): its keys are its own, and
    /// a field under it takes no paste.
    fn question_asked(&self) -> bool {
        self.files.import_from
            || self.files.replace.is_some()
            || self.confirm_close.is_some()
            || self.library_view.asking
            || self.delete_question.is_some()
            || self.look_question.is_some()
            || self.discard_question.is_some()
            || self.moved_question().is_some()
            || self.convert_question.is_some()
            || self.pdm.quit_others.is_some()
            || self.pdm.servers.ask.is_some()
            || matches!(
                self.pdm.view.dialog,
                Some(crate::pdm_dialogs::Dialog::MovedOn { .. })
            )
    }
}

/// The clipboard's key in a value typed (`ValueField`): a paste on one
/// line, its error gone once its text changed.
fn value_clip(
    f: &mut crate::value_field::ValueField,
    clip: Clip,
    pasted: Option<&str>,
) -> Option<String> {
    match clip {
        Clip::Copy => f.copied(),
        Clip::Cut => f.cut(),
        Clip::Paste => {
            if let Some(p) = pasted {
                f.paste(p);
            }
            None
        }
    }
}
