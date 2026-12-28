//! Section views in the app: the
//! Section tool's OK and Cancel, the section showing and its pill's Save and
//! Exit, and the kept sections (`cad_core::section_views`) listed under
//! Sections in the Outliner: Activate, Edit, Rename and Delete.
//!
//! - The section showing (`Evaluate::section`) is display-only, as a display
//!   state showing is: never a change to the document, never undone.
//! - A kept section is document data: the part's or assembly's file keeps
//!   them (`SECTIONS_SECTION`) and each change to the list is one step of its
//!   Undo (`AppStep::Sections`).
//! - The section showing is a kept one while it is as that one was kept
//!   (`OpenDocument::kept_showing`): changed in the tool, it is a section of
//!   its own again, and the pill offers Save.
//!
//! A child module of `app_state` (declared there).

use super::*;
use crate::evaluate::{EvalPanel, Section, SectionRef};
use crate::part_state::PartField;
use cad_core::section_views::{KeptSection, KeptSections, SectionAt, SectionId, SectionMode};
use cad_words::StepName;
use cad_words::ui::app_section_views as words;
use serde_json::json;

/// The section of a document's file listing its kept sections.
pub const SECTIONS_SECTION: &str = "section_views";

/// The Outliner's key saying its Sections are folded.
pub const FOLDED_KEY: &str = "__sections_folded";

impl Section {
    /// A kept section as the view shows it.
    pub fn from_kept(k: &KeptSection) -> Self {
        let reference = match &k.at {
            SectionAt::Plane { plane } => SectionRef::Plane(plane.clone()),
            SectionAt::Standard { plane } => SectionRef::Standard(*plane),
            SectionAt::Face {
                label,
                origin,
                normal,
            } => SectionRef::Face {
                label: label.clone(),
                origin: *origin,
                normal: *normal,
            },
        };
        Section {
            reference,
            mode: k.mode,
            offset: k.offset,
            flipped: k.flipped,
            tilt: k.tilt,
            drift: DVec3::from_array(k.drift),
        }
    }

    /// This section kept, as `id` named `name`.
    pub fn kept_as(&self, id: SectionId, name: String) -> KeptSection {
        let at = match &self.reference {
            SectionRef::Plane(plane) => SectionAt::Plane {
                plane: plane.clone(),
            },
            SectionRef::Standard(plane) => SectionAt::Standard { plane: *plane },
            SectionRef::Face {
                label,
                origin,
                normal,
            } => SectionAt::Face {
                label: label.clone(),
                origin: *origin,
                normal: *normal,
            },
        };
        KeptSection {
            id,
            name,
            at,
            offset: self.offset,
            flipped: self.flipped,
            tilt: self.tilt,
            drift: self.drift.to_array(),
            mode: self.mode,
        }
    }

    /// Whether it is `k` as kept.
    pub fn is_kept(&self, k: &KeptSection) -> bool {
        *self == Section::from_kept(k)
    }
}

impl OpenDocument {
    /// The kept section showing: the one the section on was shown from or
    /// kept as, while it is as that one is kept.
    pub fn kept_showing(&self) -> Option<SectionId> {
        let id = self.evaluate.section_kept?;
        let k = self.kept_sections.get(id)?;
        self.evaluate
            .section
            .as_ref()
            .is_some_and(|s| s.is_kept(k))
            .then_some(id)
    }

    /// Whether the Section tool runs.
    pub fn section_tool_open(&self) -> bool {
        self.evaluate.panel == Some(EvalPanel::Section)
    }

    /// Whether kept section `k` cuts at a plane the document no longer has
    /// (deleted, or behind the rollback bar).
    pub fn kept_section_lost(&self, k: &KeptSection) -> bool {
        match &k.at {
            SectionAt::Plane { plane } => self.plane_of(plane).is_none(),
            SectionAt::Standard { .. } | SectionAt::Face { .. } => false,
        }
    }

    /// Why this document cannot keep a section, if it cannot.
    fn sections_refused(&self) -> Option<cad_words::Text> {
        if self.state.part.is_none() && self.state.assembly.is_none() {
            return Some(words::OPEN_A_PART_OR_AN_ASSEMBLY_FIRST.into());
        }
        if self.state.algo.is_some() {
            return Some(words::AN_ALGORITHMIC_PART_CANNOT_KEEP_A.into());
        }
        if self.state.template {
            return Some(words::A_SKETCH_ENTITY_TEMPLATE_CANNOT_KEEP.into());
        }
        None
    }
}

/// Which kept section a command is about: `section`, its number.
fn section_arg(d: &OpenDocument, args: &Value) -> Result<SectionId, cad_words::Text> {
    let id = args
        .get("section")
        .and_then(Value::as_u64)
        .map(|n| n as SectionId)
        .ok_or(cad_words::Text::from(words::SAY_WHICH_SECTION))?;
    if d.kept_sections.get(id).is_none() {
        return Err(words::NO_SUCH_SECTION.into());
    }
    Ok(id)
}

impl AppState {
    /// The Section tool's and the kept sections' commands; `None` for any
    /// other.
    pub(crate) fn section_views_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let r = match id {
            "evaluate.section_accept" => self.section_accept(),
            "evaluate.section_cancel" => self.section_cancel(),
            "evaluate.section_exit" => self.section_exit(),
            "evaluate.section_save" => self.section_save(),
            // {"mode": "fast" | "precise"}
            "evaluate.section_mode" => {
                let Some(mode) = args
                    .get("mode")
                    .and_then(Value::as_str)
                    .and_then(SectionMode::from_id)
                else {
                    return Some(Err(words::FAST_OR_PRECISE.into()));
                };
                let d = self.active_mut()?;
                match d.evaluate.section.as_mut() {
                    Some(s) => {
                        s.mode = mode;
                        Ok(())
                    }
                    None => Err(words::SELECT_A_PLANE_OR_A_FLAT.into()),
                }
            }
            // the plane's × in the tool: nothing cuts until another is picked
            "evaluate.section_unpick" => {
                let d = self.active_mut()?;
                if !d.section_tool_open() {
                    return Some(Err(words::START_SECTION_VIEW_FIRST.into()));
                }
                d.evaluate.section = None;
                Ok(())
            }
            "evaluate.section_activate" => self.section_activate(args),
            "evaluate.section_edit" => self.section_edit(args),
            "evaluate.section_rename" => self.section_rename(args),
            "evaluate.section_delete" => self.section_delete(args),
            _ => return None,
        };
        Some(r)
    }

    /// Why the Section tool's OK waits, if it does: nothing picked to cut at.
    pub fn section_ok_waits(&self) -> Option<cad_words::Msg> {
        let d = self.active()?;
        (d.section_tool_open() && d.evaluate.section.is_none())
            .then_some(words::SELECT_A_PLANE_OR_A_FLAT)
    }

    /// Whether the Section tool runs in the document showing.
    pub fn section_tool_running(&self) -> bool {
        self.active().is_some_and(OpenDocument::section_tool_open)
    }

    /// A value being typed into the tool's panel goes in first.
    fn section_typed(&mut self) {
        let typing = self
            .active()
            .and_then(|d| d.pane.typing.as_ref())
            .is_some_and(|e| {
                matches!(
                    e.target,
                    PartField::SectionOffset | PartField::SectionTilt(_)
                )
            });
        if typing {
            self.commit_part_typing();
        }
    }

    /// OK: the tool closes and the section stays on; one edited from the
    /// Outliner is written back, one step of the document's Undo.
    fn section_accept(&mut self) -> Result<(), cad_words::Text> {
        if !self.section_tool_running() {
            return Ok(());
        }
        self.section_typed();
        if let Some(why) = self.section_ok_waits() {
            return Err(why.into());
        }
        let d = self.active_mut().ok_or(cad_words::Text::from(
            words::OPEN_A_PART_OR_AN_ASSEMBLY_FIRST,
        ))?;
        let tool = d.evaluate.section_tool.take();
        d.evaluate.panel = None;
        let editing = tool
            .and_then(|t| t.editing)
            .filter(|id| d.kept_sections.get(*id).is_some());
        let (Some(id), Some(s)) = (editing, d.evaluate.section.clone()) else {
            return Ok(());
        };
        d.evaluate.section_kept = Some(id);
        let name = d
            .kept_sections
            .get(id)
            .map(|k| k.name.clone())
            .unwrap_or_default();
        let kept = s.kept_as(id, name);
        self.change_kept_sections(words::EDIT_SECTION, |k| k.put(kept))
    }

    /// Cancel: a value being typed goes first; then the tool closes, what
    /// showed before it opened showing again.
    pub(crate) fn section_cancel(&mut self) -> Result<(), cad_words::Text> {
        let Some(d) = self.active_mut() else {
            return Ok(());
        };
        let typing = d.pane.typing.as_ref().is_some_and(|e| {
            matches!(
                e.target,
                PartField::SectionOffset | PartField::SectionTilt(_)
            )
        });
        if typing {
            d.pane.typing = None;
            if let Some(before) = d.evaluate.before_typing.take() {
                d.evaluate.section = Some(before);
            }
            return Ok(());
        }
        if !d.section_tool_open() {
            return Ok(());
        }
        if let Some(tool) = d.evaluate.section_tool.take() {
            d.evaluate.section = tool.before;
            d.evaluate.section_kept = tool.before_kept;
        }
        d.evaluate.panel = None;
        Ok(())
    }

    /// Exit, on the pill: the whole model again.
    fn section_exit(&mut self) -> Result<(), cad_words::Text> {
        let d = self.active_mut().ok_or(cad_words::Text::from(
            words::OPEN_A_PART_OR_AN_ASSEMBLY_FIRST,
        ))?;
        if d.section_tool_open() {
            d.evaluate.panel = None;
        }
        d.evaluate.section_tool = None;
        d.evaluate.section = None;
        d.evaluate.section_kept = None;
        Ok(())
    }

    /// Save, on the pill: the section showing kept under the next name
    /// (Section1, Section2…), one step of the document's Undo.
    fn section_save(&mut self) -> Result<(), cad_words::Text> {
        let d = self.active().ok_or(cad_words::Text::from(
            words::OPEN_A_PART_OR_AN_ASSEMBLY_FIRST,
        ))?;
        if let Some(why) = d.sections_refused() {
            return Err(why);
        }
        let Some(s) = d.evaluate.section.clone() else {
            return Err(words::SECTION_THE_MODEL_FIRST.into());
        };
        if d.kept_showing().is_some() {
            return Err(words::THIS_SECTION_IS_SAVED_ALREADY.into());
        }
        if d.section_tool_open() {
            return Err(FINISH_FIRST.into());
        }
        let mut list = d.kept_sections.clone();
        let id = list.new_id();
        let kept = s.kept_as(id, list.next_name());
        let next = list.next;
        self.change_kept_sections(words::SAVE_SECTION, |k| {
            k.next = k.next.max(next);
            k.put(kept);
        })?;
        if let Some(d) = self.active_mut() {
            d.evaluate.section_kept = Some(id);
        }
        Ok(())
    }

    /// Activate (its menu, a double-click on its row): the kept section
    /// shows, as it was kept.
    fn section_activate(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self.active().ok_or(cad_words::Text::from(
            words::OPEN_A_PART_OR_AN_ASSEMBLY_FIRST,
        ))?;
        let id = section_arg(d, args)?;
        if d.section_tool_open() {
            return Err(FINISH_FIRST.into());
        }
        let k = d.kept_sections.get(id).cloned().expect("found above");
        if d.kept_section_lost(&k) {
            return Err(words::its_plane_is_missing_edit_name(&k.name));
        }
        let d = self.active_mut().ok_or(cad_words::Text::from(
            words::OPEN_A_PART_OR_AN_ASSEMBLY_FIRST,
        ))?;
        d.evaluate.section = Some(Section::from_kept(&k));
        d.evaluate.section_kept = Some(id);
        Ok(())
    }

    /// Edit (its menu): the Section tool opens on the kept section, which
    /// shows; OK writes it back, Cancel puts back what showed.
    fn section_edit(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self.active().ok_or(cad_words::Text::from(
            words::OPEN_A_PART_OR_AN_ASSEMBLY_FIRST,
        ))?;
        let id = section_arg(d, args)?;
        if d.section_tool_open() {
            if d.evaluate.section_tool.as_ref().and_then(|t| t.editing) == Some(id) {
                return Ok(());
            }
            return Err(FINISH_FIRST.into());
        }
        if let Some(why) = d.sections_refused() {
            return Err(why);
        }
        let doc = d.id;
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why.into());
        }
        let d = self.active_mut().ok_or(cad_words::Text::from(
            words::OPEN_A_PART_OR_AN_ASSEMBLY_FIRST,
        ))?;
        let k = d.kept_sections.get(id).cloned().expect("found above");
        d.evaluate.section_tool = Some(crate::evaluate::SectionTool {
            before: d.evaluate.section.clone(),
            before_kept: d.evaluate.section_kept,
            editing: Some(id),
        });
        d.evaluate.panel = Some(EvalPanel::Section);
        d.pane.look_selected = None;
        // its plane gone: the box waits for another (Re-attach)
        d.evaluate.section = (!d.kept_section_lost(&k)).then(|| Section::from_kept(&k));
        d.evaluate.section_kept = Some(id);
        Ok(())
    }

    /// Rename (its menu): its name typed in its row.
    fn section_rename(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self.active_mut().ok_or(cad_words::Text::from(
            words::OPEN_A_PART_OR_AN_ASSEMBLY_FIRST,
        ))?;
        let id = section_arg(d, args)?;
        let name = d
            .kept_sections
            .get(id)
            .map(|k| k.name.clone())
            .unwrap_or_default();
        d.pane.name_error = None;
        d.begin_typing(PartField::SectionName(id), name);
        Ok(())
    }

    /// The name typed in a kept section's row: kept where it is free, one
    /// step of the document's Undo.
    pub(crate) fn commit_section_name(
        &mut self,
        id: SectionId,
        text: String,
    ) -> Result<(), cad_words::Text> {
        let d = self.active_mut().ok_or(cad_words::Text::from(
            words::OPEN_A_PART_OR_AN_ASSEMBLY_FIRST,
        ))?;
        let Some(now) = d.kept_sections.get(id).map(|k| k.name.clone()) else {
            return Ok(());
        };
        if text.is_empty() || text == now {
            return Ok(());
        }
        if !d.kept_sections.name_free(&text, Some(id)) {
            let why = words::there_is_already_a_section_named_name(&text);
            d.begin_typing(PartField::SectionName(id), text);
            if let Some(t) = d.pane.typing.as_mut() {
                t.buf.click(t.buf.text.len(), 1, false);
            }
            d.pane.name_error = Some(why.clone());
            return Err(why);
        }
        self.change_kept_sections(words::RENAME_SECTION, |k| {
            if let Some(s) = k.sections.iter_mut().find(|s| s.id == id) {
                s.name = text;
            }
        })
    }

    /// Delete (its menu): one step of the document's Undo. Showing, it
    /// stays shown, as a section not kept.
    fn section_delete(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self.active().ok_or(cad_words::Text::from(
            words::OPEN_A_PART_OR_AN_ASSEMBLY_FIRST,
        ))?;
        let id = section_arg(d, args)?;
        if d.section_tool_open() {
            return Err(FINISH_FIRST.into());
        }
        self.change_kept_sections(words::DELETE_SECTION, |k| k.remove(id))
    }

    /// A change to the document's kept sections (`f`), one step of its Undo
    /// called `step`, the document changed: never in what Imbrex holds
    /// read-only.
    fn change_kept_sections(
        &mut self,
        step: impl Into<StepName>,
        f: impl FnOnce(&mut KeptSections),
    ) -> Result<(), cad_words::Text> {
        let step = step.into();
        let d = self.active().ok_or(cad_words::Text::from(
            words::OPEN_A_PART_OR_AN_ASSEMBLY_FIRST,
        ))?;
        if let Some(why) = d.sections_refused() {
            return Err(why);
        }
        let doc = d.id;
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why.into());
        }
        let d = self.active_mut().ok_or(cad_words::Text::from(
            words::OPEN_A_PART_OR_AN_ASSEMBLY_FIRST,
        ))?;
        let before = d.kept_sections.clone();
        f(&mut d.kept_sections);
        let after = d.kept_sections.clone();
        if after == before {
            return Ok(());
        }
        let number = self.next_library_step;
        self.next_library_step += 1;
        self.library_steps.insert(
            number,
            crate::part_state::AppStep::Sections(Box::new(before), Box::new(after)),
        );
        self.send_library_step(doc, step, number, vec![]);
        Ok(())
    }

    /// A kept section's menu, from its row in the Outliner.
    pub fn open_section_menu(&mut self, id: SectionId, at: (f32, f32)) {
        let Some(d) = self.active() else { return };
        let Some(k) = d.kept_sections.get(id) else {
            return;
        };
        if !matches!(d.mode, Mode::Model) || d.feature_tool.is_some() {
            return;
        }
        use crate::menus::{MenuEntry, MenuItem};
        let args = json!({ "section": id });
        let lost = d.kept_section_lost(k);
        let showing = d.kept_showing() == Some(id);
        let mut entries: Vec<MenuEntry> = Vec::new();
        if showing {
            entries.push(
                MenuItem::new(
                    words::EXIT.text(),
                    "section-view",
                    "evaluate.section_exit",
                    Value::Null,
                )
                .no_keys()
                .into(),
            );
        } else if !lost {
            entries.push(
                MenuItem::new(
                    words::ACTIVATE.text(),
                    "section-view",
                    "evaluate.section_activate",
                    args.clone(),
                )
                .no_keys()
                .into(),
            );
        }
        entries.push(
            MenuItem::new(
                if lost {
                    words::RE_ATTACH.text()
                } else {
                    words::EDIT.text()
                },
                "edit",
                "evaluate.section_edit",
                args.clone(),
            )
            .no_keys()
            .into(),
        );
        entries.push(
            MenuItem::new(
                words::RENAME.text(),
                "pencil",
                "evaluate.section_rename",
                args.clone(),
            )
            .no_keys()
            .into(),
        );
        entries.push(MenuEntry::Separator);
        entries.push(
            MenuItem::new(
                words::DELETE.text(),
                "trash",
                "evaluate.section_delete",
                args,
            )
            .no_keys()
            .into(),
        );
        self.menu = Some(crate::menus::OpenMenu::new(at, entries));
    }

    /// The keys while the tool runs and nothing is typed: Enter is OK, Esc
    /// Cancel. Other keys are the app's.
    pub(crate) fn section_key(&mut self, key: &str) -> bool {
        if !self.section_tool_running() {
            return false;
        }
        match key {
            "enter" => {
                self.run("evaluate.section_accept", Value::Null);
                true
            }
            "escape" => {
                self.run("evaluate.section_cancel", Value::Null);
                true
            }
            _ => false,
        }
    }

    /// What a document's file keeps of its kept sections: none, taken out
    /// of a file that had them.
    pub(crate) fn section_views_data(d: &OpenDocument) -> (&'static str, Value) {
        if d.kept_sections.is_empty() {
            (SECTIONS_SECTION, Value::Null)
        } else {
            (SECTIONS_SECTION, json!(d.kept_sections))
        }
    }

    /// A document's kept sections as its file has them.
    pub(crate) fn section_views_from_file(
        d: &mut OpenDocument,
        sections: &BTreeMap<String, Value>,
    ) {
        d.kept_sections = sections
            .get(SECTIONS_SECTION)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
    }
}
