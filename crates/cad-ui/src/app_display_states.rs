//! Display states in a part: the commands of the
//! Outliner's Display states section, what shows when a state shows, and
//! the finish a body shows in it. The model is `cad_core::display_states`.
//!
//! The settled design:
//! - Which state shows is display-only, and so are Hide and Show on top of
//!   it: nothing to save, nothing to commit. They are held: the state
//!   showing counts what differs from it ("1 change"), Update writes it in,
//!   and Revert puts the state back. Showing another state drops what was
//!   not updated, and the status bar says so; Undo brings it back (Show and
//!   Revert are steps of what shows, `SHOWN_STEPS`).
//! - A change to the list or to a state is a change to the part, one step
//!   of its Undo through `part.library_step` (`AppStep::States`): New
//!   (what shows, copied), Update, Rename, Duplicate, Delete, Make the
//!   Default, and a finish applied while a state shows.
//!
//! A child module of `app_state` (declared there).

use super::*;
use crate::part_state::{AppStep, PartField, StatesStep};
use cad_core::display_states::{DisplayState, StateId};
use cad_core::document::Body;
use cad_words::StepName;
use cad_words::ui::app_display_states as words;

/// Showing a state: a step of what shows, display-only.
pub const SHOW_STEP: &str = cad_core::assembly::SHOW_STATE_STEP;
/// Revert: the state showing shown as it is, what differed dropped.
pub const REVERT_STEP: &str = cad_core::assembly::REVERT_STATE_STEP;
/// The steps that change the part's states.
pub const NEW_STEP: cad_words::Msg = words::NEW_DISPLAY_STATE;
pub const UPDATE_STEP: cad_words::Msg = words::UPDATE_DISPLAY_STATE;
pub const RENAME_STEP: cad_words::Msg = words::RENAME_DISPLAY_STATE;
pub const DUPLICATE_STEP: cad_words::Msg = words::DUPLICATE_DISPLAY_STATE;
pub const DELETE_STEP: cad_words::Msg = words::DELETE_DISPLAY_STATE;
pub const DEFAULT_STEP: cad_words::Msg = words::MAKE_THE_DEFAULT_DISPLAY_STATE;

impl OpenDocument {
    /// The state showing (the default where it is gone).
    pub fn state_showing(&self) -> &DisplayState {
        self.display.resolve(self.showing)
    }

    /// The bodies hidden now, by lasting id.
    pub fn hidden_bodies(&self) -> BTreeSet<ObjectName> {
        self.hidden
            .iter()
            .filter_map(|k| k.as_str().strip_prefix("body:").map(ObjectName::from))
            .collect()
    }

    /// The part's bodies' lasting ids.
    pub fn body_ids(&self) -> Vec<ObjectName> {
        self.bodies().iter().map(|b| b.id.clone()).collect()
    }

    /// How many of the part's bodies show otherwise than the state
    /// showing has them: Hide and Show held on top of it.
    pub fn state_changes(&self) -> usize {
        if self.state.assembly.is_some() {
            return self.assembly_changes();
        }
        let now = self.hidden_bodies();
        self.state_showing()
            .changes(&now, self.bodies().iter().map(|b| &b.id))
    }

    /// The finish `b` shows: the one the state showing sets, else its own;
    /// a piece taken off a body, that body's (`DisplayState::finish_of_body`).
    pub fn finish_of<'a>(&'a self, b: &'a Body) -> Option<&'a str> {
        self.state_showing().finish_of_body(b, self.bodies())
    }

    /// Whether any of the part's states sets finish `name`, or a body has
    /// it as its own: it is in use.
    pub fn finish_in_use(&self, name: &str) -> bool {
        // by the entry, written as its id or a name
        let lib = self.library();
        let same = |f: &str| lib.same(cad_core::materials::LookKind::Finish, f, name);
        self.display.finishes_set().any(same)
            || self
                .bodies()
                .iter()
                .any(|b| b.finish.as_deref().is_some_and(same))
    }

    /// State `id` shows: the bodies it hides are hidden, the rest shown
    /// (sketches and planes stay as they are); what was held on top of the
    /// state before goes.
    pub(crate) fn show_state(&mut self, id: StateId) {
        let state = self.display.resolve(id);
        let (id, hide) = (state.id, state.hidden.clone());
        self.showing = id;
        let bodies = self.body_ids();
        let (gone, back): (Vec<ObjectName>, Vec<ObjectName>) =
            bodies.into_iter().partition(|b| hide.contains(b));
        self.set_bodies_visible(&back, true);
        self.set_bodies_visible(&gone, false);
    }

    /// The part as its default state shows it, in its bodies' materials and
    /// the finishes that state gives them: what a thumbnail is drawn from,
    /// whatever shows now. The looks are the library's, never a material's
    /// being edited (`pane.preview`). An assembly as its default state
    /// shows it (`assembly_state:: default_picture`).
    pub fn default_picture(&self) -> cad_render::scene::Scene {
        if self.state.assembly.is_some() {
            return crate::assembly_state::default_picture(self);
        }
        let default = self.display.default_state();
        // (Interference Analysis shows what is hidden)
        let as_is = self.showing == default.id
            && self.state_changes() == 0
            && !crate::interference::active(self);
        let mut picture = if as_is {
            self.scene.picture()
        } else {
            let hidden: BTreeSet<ObjectName> = self
                .bodies()
                .iter()
                .filter(|b| default.hidden.contains(&b.id))
                .map(|b| b.name.clone())
                .collect();
            self.scene.picture_hiding(&hidden)
        };
        let looks = crate::part_state::body_looks(self.bodies(), &self.library, default);
        crate::part_state::set_looks(&mut picture.objects, &looks);
        crate::interference::leave_out(self, &mut picture);
        picture
    }

    /// The configuration a part's or an assembly's thumbnail is drawn as,
    /// where it is not the one showing: its
    /// default, which the engine meshes apart (`pdm_docs::AsDefault`). None
    /// for one showing its default, or of one configuration.
    pub(crate) fn picture_configuration(&self) -> Option<cad_core::ids::ConfigurationId> {
        let model = self.state.part.is_some() || self.state.assembly.is_some();
        if !model || !self.many_configurations() {
            return None;
        }
        let default = self.configurations().iter().find(|c| c.default)?;
        (!default.showing).then_some(default.id)
    }

    /// The part as `m`, its default configuration meshed apart, shows in its
    /// default display state: the bodies that state hides left out, each in
    /// its material there and the finish the state gives it, from the
    /// library. What [`Self::default_picture`] is while that
    /// configuration shows.
    pub(crate) fn picture_as(&self, m: &crate::pdm_docs::AsDefault) -> cad_render::scene::Scene {
        if self.state.assembly.is_some() {
            return crate::pdm_merge_assembly::picture_as(self, m);
        }
        let mut scene = self.version_scene(m);
        let looks = version_looks(&m.bodies, self.display.default_state(), &self.library);
        crate::part_state::set_looks(&mut scene.objects, &looks);
        scene.picture()
    }

    /// `m` as [`Self::picture_as`] shows it, its bodies without their looks.
    pub(crate) fn version_scene(&self, m: &crate::pdm_docs::AsDefault) -> cad_render::scene::Scene {
        let default = self.display.default_state();
        let mut scene = cad_render::scene::Scene::new();
        scene.set_hidden_bodies(
            m.bodies
                .iter()
                .filter(|b| default.hidden.contains(&b.id))
                .map(|b| b.id.clone())
                .collect(),
        );
        // the part's object, by its name in the protocol
        scene.upsert(&ObjectName::from("Part"), &m.shape);
        scene
    }

    /// What a step of the states keeps of the part: its states and what
    /// shows.
    pub(crate) fn states_now(&self) -> StatesStep {
        StatesStep {
            display: self.display.clone(),
            shown: self.shown_now(),
        }
    }

    /// Undo or Redo of a step of the states put back.
    pub(crate) fn set_states(&mut self, to: &StatesStep) {
        self.display = to.display.clone();
        self.set_shown(&to.shown);
    }
}

/// The looks of a version's bodies: their materials and the finishes `state`
/// gives them, from `library`.
pub(crate) fn version_looks<'a>(
    bodies: &'a [cad_protocol::methods::configuration::MeshBody],
    state: &cad_core::display_states::DisplayState,
    library: &cad_core::materials::Library,
) -> std::collections::HashMap<&'a ObjectName, Option<cad_render::looks::LookParams>> {
    (bodies.iter())
        .map(|b| {
            // a body made from another shows what the state sets of that
            // one
            let finish = state.finish_following(&b.id, b.finish.as_deref(), |id| {
                if id == &b.id {
                    return b.from.as_ref();
                }
                bodies.iter().find(|x| &x.id == id)?.from.as_ref()
            });
            let look = library
                .look(b.material.as_deref(), finish)
                .map(|l| cad_render::looks::LookParams::from_look(&l));
            (&b.id, look)
        })
        .collect()
}

/// The `state` argument, else the state showing.
fn state_arg(d: &OpenDocument, args: &Value) -> Result<StateId, cad_words::Text> {
    match args.get("state").and_then(Value::as_u64) {
        Some(id) => {
            let id = id as StateId;
            d.display
                .state(id)
                .map(|s| s.id)
                .ok_or_else(|| words::NO_SUCH_DISPLAY_STATE.into())
        }
        None => Ok(d.state_showing().id),
    }
}

/// The name a command gives a state, where it gives one.
pub(crate) fn name_arg(args: &Value) -> Option<&str> {
    args.get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|n| !n.is_empty())
}

/// What a new state is called: as given, where no other is, else the next.
pub(crate) fn new_name(d: &OpenDocument, given: Option<&str>) -> Result<String, cad_words::Text> {
    match given {
        Some(n) if !d.display.name_free(n, None) => {
            Err(words::there_is_already_a_display_state(&n))
        }
        Some(n) => Ok(n.to_owned()),
        None => Ok(d.display.next_name()),
    }
}

impl AppState {
    /// The Display states section's commands; `None` for anything else.
    pub(crate) fn display_state_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        if !id.starts_with("display_state.") {
            return None;
        }
        // an algorithmic part's file is its script alone:
        // showing a state stays, nothing that changes the states
        if id != "display_state.show"
            && id != "display_state.fold"
            && self.active().is_some_and(|d| d.state.algo.is_some())
        {
            return Some(Err(crate::app_script_file::NOT_KEPT.into()));
        }
        let r = match self.active() {
            // an assembly's: the same list, what shows the
            // engine's
            Some(d) if d.state.assembly.is_some() => match id {
                "display_state.show" => self.show_assembly_state(args),
                "display_state.revert" => self.revert_assembly_state(),
                "display_state.new" => self.new_assembly_state(args),
                "display_state.update" => self.update_assembly_state(args),
                "display_state.rename" => self.rename_state(args),
                "display_state.duplicate" => self.duplicate_display_state(args),
                "display_state.delete" => self.delete_display_state(args),
                "display_state.make_default" => self.make_default_display_state(args),
                "display_state.fold" => {
                    let d = self.active_mut()?;
                    d.pane.states_folded = !d.pane.states_folded;
                    Ok(())
                }
                _ => return None,
            },
            Some(d) if d.state.part.is_some() => match id {
                "display_state.show" => self.show_display_state(args),
                "display_state.revert" => self.revert_display_state(),
                "display_state.new" => self.new_display_state(args),
                "display_state.update" => self.update_display_state(args),
                "display_state.rename" => self.rename_state(args),
                "display_state.duplicate" => self.duplicate_display_state(args),
                "display_state.delete" => self.delete_display_state(args),
                "display_state.make_default" => self.make_default_display_state(args),
                "display_state.fold" => {
                    let d = self.active_mut()?;
                    if args.get("section").and_then(Value::as_str) == Some("bodies") {
                        d.pane.bodies_folded = !d.pane.bodies_folded;
                    } else {
                        d.pane.states_folded = !d.pane.states_folded;
                    }
                    Ok(())
                }
                _ => return None,
            },
            _ => Err(words::OPEN_A_PART_FIRST.into()),
        };
        Some(r)
    }

    /// A change to the part's states (`f`), one step of its Undo called
    /// `step`, the part changed: not in what the PDM holds read-only, nor
    /// while a sketch or a tool holds a step of the engine's open.
    pub(crate) fn change_states(
        &mut self,
        step: impl Into<StepName>,
        f: impl FnOnce(&mut OpenDocument) -> Result<(), cad_words::Text>,
    ) -> Result<(), cad_words::Text> {
        let step = step.into();
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let doc = d.id;
        // an assembly's: its own step, what shows the engine's
        if d.state.assembly.is_some() {
            return self.change_assembly_states(step, false, f);
        }
        if d.session().is_some() || d.feature_tool.is_some() {
            return Err(FINISH_FIRST.into());
        }
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why.into());
        }
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let before = d.states_now();
        f(d)?;
        let after = d.states_now();
        if after == before {
            return Ok(());
        }
        crate::part_state::sync_scene(d);
        let number = self.next_library_step;
        self.next_library_step += 1;
        self.library_steps
            .insert(number, AppStep::States(Box::new(before), Box::new(after)));
        self.send_library_step(doc, step, number, vec![]);
        // the assemblies using it show its states as they are now
        self.refresh_linked_all();
        Ok(())
    }

    /// A click on a state's row: it shows. What was held on top of the
    /// state showing goes, and the status bar says so.
    fn show_display_state(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let id = state_arg(d, args)?;
        if id == d.state_showing().id && d.state_changes() == 0 {
            return Ok(());
        }
        let (was, dropped) = (d.state_showing().name.clone(), d.state_changes());
        let before = d.shown_now();
        d.show_state(id);
        crate::part_state::sync_scene(d);
        let name = d.state_showing().name.clone();
        self.keep_shown(before, StepName::plain(SHOW_STEP));
        let said = match dropped {
            0 => words::name_shows(&name),
            n => words::name_shows_the_n_changes_to(&n, &name, &was),
        };
        self.say_status(said, false);
        Ok(())
    }

    /// Revert: the state showing as it is, what was held on top of it
    /// gone.
    fn revert_display_state(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        if d.state_changes() == 0 {
            return Ok(());
        }
        let before = d.shown_now();
        let id = d.state_showing().id;
        d.show_state(id);
        crate::part_state::sync_scene(d);
        self.keep_shown(before, StepName::plain(REVERT_STEP));
        Ok(())
    }

    /// +: a new state holding what shows (the bodies hidden now, the
    /// finishes of the state showing), last in the list; it shows, its
    /// name in its row ready to type over, unless `name` gives it.
    fn new_display_state(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let given = name_arg(args);
        let mut made = None;
        self.change_states(NEW_STEP, |d| {
            let hidden = d.hidden_bodies();
            let finishes = d.state_showing().finishes.clone();
            let name = new_name(d, given)?;
            let id = d.display.add(&name, hidden, finishes);
            d.showing = id;
            made = given.is_none().then_some((id, name));
            Ok(())
        })?;
        if let (Some((id, name)), Some(d)) = (made, self.active_mut()) {
            d.pane.states_folded = false;
            d.begin_typing(PartField::StateName(id), name);
        }
        Ok(())
    }

    /// Update: what is hidden now goes into the state showing (or
    /// `state`, which shows).
    fn update_display_state(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let id = state_arg(d, args)?;
        if id != d.state_showing().id {
            return Err(words::name_is_not_showing(&d.display.resolve(id).name));
        }
        if d.state_changes() == 0 {
            return Ok(());
        }
        self.change_states(UPDATE_STEP, |d| {
            let now = d.hidden_bodies();
            let ids = d.body_ids();
            d.display.update(id, &now, &ids).map_err(|e| e.text())
        })
    }

    /// Rename: with `name` at once, else typed in its row.
    fn rename_state(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let Some(name) = name_arg(args) else {
            return self.begin_state_rename(args);
        };
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let id = state_arg(d, args)?;
        if !d.display.name_free(name, Some(id)) {
            return Err(words::there_is_already_a_display_state_2(&name));
        }
        self.change_states(RENAME_STEP, |d| {
            d.display.rename(id, name).map_err(|e| e.text())
        })
    }

    /// Rename (the menu, F2, a double-click): the name in its row,
    /// selected.
    fn begin_state_rename(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let id = state_arg(d, args)?;
        let name = d.display.resolve(id).name.clone();
        d.pane.states_folded = false;
        d.begin_typing(PartField::StateName(id), name);
        // the states' panel shows, in whichever dock holds it
        self.dock_show(crate::docks::PanelId::DisplayStates);
        Ok(())
    }

    /// The name typed in a state's row kept: refused where it is empty or
    /// another's, the field staying open and saying why.
    pub(crate) fn commit_state_name(
        &mut self,
        id: StateId,
        text: String,
    ) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let Some(now) = d.display.state(id).map(|s| s.name.clone()) else {
            return Ok(());
        };
        if text.is_empty() || text == now {
            return Ok(());
        }
        if !d.display.name_free(&text, Some(id)) {
            let why = words::there_is_already_a_display_state_3(&text);
            d.begin_typing(PartField::StateName(id), text);
            if let Some(t) = d.pane.typing.as_mut() {
                t.buf.click(t.buf.text.len(), 1, false);
            }
            d.pane.name_error = Some(why.clone());
            return Err(why);
        }
        self.change_states(RENAME_STEP, |d| {
            d.display.rename(id, &text).map_err(|e| e.text())
        })
    }

    fn duplicate_display_state(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let id = state_arg(d, args)?;
        self.change_states(DUPLICATE_STEP, |d| {
            d.display.duplicate(id).map(|_| ()).map_err(|e| e.text())
        })
    }

    /// Delete, never the default: deleted while it shows, the state before
    /// it shows in its place.
    fn delete_display_state(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let id = state_arg(d, args)?;
        self.change_states(DELETE_STEP, |d| {
            let instead = d.display.delete(id).map_err(|e| e.text())?;
            if d.showing == id {
                d.show_state(instead);
            }
            Ok(())
        })
    }

    fn make_default_display_state(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_FIRST))?;
        let id = state_arg(d, args)?;
        self.change_states(DEFAULT_STEP, |d| {
            d.display.set_default(id).map_err(|e| e.text())
        })
    }

    /// A finish applied to `bodies` (by lasting id) goes into the state
    /// showing, one step of the part's Undo named as the engine names
    /// Apply's ("Apply Gloss Paint", "Apply Raw").
    pub(crate) fn apply_finish_in_state(
        &mut self,
        bodies: Vec<ObjectName>,
        finish: Option<String>,
    ) -> Result<(), cad_words::Text> {
        let step = words::apply_unwrap_or(self.finish_shown(finish.as_deref()));
        self.change_states(step, |d| {
            let id = d.state_showing().id;
            d.display
                .set_finish(id, &bodies, finish.as_deref())
                .map_err(|e| e.text())
        })
    }

    /// A click on a body's chip in the Outliner: its finish in the state
    /// showing (`menus::body_finish`).
    pub fn open_finish_menu(&mut self, body: ObjectName, at: (f32, f32)) {
        let Some(d) = self
            .active()
            .filter(|d| d.feature_tool.is_none() && matches!(d.mode, Mode::Model))
        else {
            return;
        };
        let entries = crate::menus::body_finish(d, &body);
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    /// A right-click on a state's row: what it offers.
    pub fn open_state_menu(&mut self, id: StateId, at: (f32, f32)) {
        let Some(d) = self
            .active()
            .filter(|d| d.feature_tool.is_none() && matches!(d.mode, Mode::Model))
        else {
            return;
        };
        let entries = crate::menus::display_state_row(d, id);
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }
}

/// "1 change", "3 changes".
pub fn changes(n: usize) -> String {
    words::n_changes(&n).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The mock's sample part, its first body's lasting id.
    fn part() -> (AppState, ObjectName) {
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        s.worker.submit(|k| {
            let info = block(k.doc_open(std::path::Path::new("/tmp/g1h4-sample.vola"))).unwrap();
            KernelReply::ShowcaseBuilt {
                tree: block(k.doc_tree(info.id)).unwrap(),
                problem: None,
            }
        });
        s.settle();
        let body = s.active().unwrap().bodies()[0].id.clone();
        (s, body)
    }

    fn run(s: &mut AppState, id: &str, args: Value) -> Result<(), cad_words::Text> {
        let spec = s.commands.get(id).unwrap().id;
        let r = s.execute(spec, args);
        s.settle();
        r
    }

    fn doc(s: &AppState) -> &OpenDocument {
        s.active().unwrap()
    }

    fn hide(s: &mut AppState, body: &ObjectName) {
        run(
            s,
            "body.toggle_visible",
            json!({ "body": body.to_string() }),
        )
        .unwrap();
    }

    /// Hide is held on top of the state showing:
    /// the part is not changed by it; Update writes it into the state, one
    /// step that changes the part; Undo takes it back out.
    #[test]
    fn a_hide_is_held_until_update_and_only_update_changes_the_part() {
        let (mut s, body) = part();
        assert_eq!(doc(&s).display.states.len(), 1);
        assert_eq!(doc(&s).state_changes(), 0);
        hide(&mut s, &body);
        assert_eq!(doc(&s).state_changes(), 1);
        assert!(!AppState::part_unsaved(doc(&s)), "a Hide is display-only");
        run(&mut s, "display_state.update", Value::Null).unwrap();
        let d = doc(&s);
        assert_eq!(d.state_changes(), 0);
        assert!(d.display.default_state().hidden.contains(&body));
        assert!(AppState::part_unsaved(d), "Update changes the part");
        assert_eq!(
            d.state.undo.first().map(String::as_str),
            Some(UPDATE_STEP.text())
        );
        run(&mut s, "edit.undo", Value::Null).unwrap();
        let d = doc(&s);
        assert!(!d.display.default_state().hidden.contains(&body));
        assert_eq!(d.state_changes(), 1, "the Hide is still held");
    }

    /// Revert shows the state as it is; showing another drops what was
    /// held, and Undo brings it back: both display-only.
    #[test]
    fn revert_and_showing_another_drop_what_was_held() {
        let (mut s, body) = part();
        let key = crate::part_state::body_key(&body);
        hide(&mut s, &body);
        run(&mut s, "display_state.revert", Value::Null).unwrap();
        assert!(!doc(&s).hidden.contains(&key));
        assert_eq!(doc(&s).state_changes(), 0);
        hide(&mut s, &body);
        run(&mut s, "display_state.duplicate", Value::Null).unwrap();
        let other = doc(&s).display.states[1].id;
        run(&mut s, "display_state.show", json!({ "state": other })).unwrap();
        let d = doc(&s);
        assert_eq!(d.showing, other);
        assert!(!d.hidden.contains(&key), "what was held went");
        run(&mut s, "edit.undo", Value::Null).unwrap();
        let d = doc(&s);
        assert_eq!(d.showing, d.display.default);
        assert!(d.hidden.contains(&key), "and Undo brought it back");
    }

    /// + copies what shows into a new state, which shows, its name open to
    /// type over; it is a change to the part, and Undo takes it out.
    #[test]
    fn a_new_state_holds_what_shows() {
        let (mut s, body) = part();
        hide(&mut s, &body);
        run(&mut s, "display_state.new", Value::Null).unwrap();
        let d = doc(&s);
        assert_eq!(d.display.states.len(), 2);
        let new = d.display.states[1].clone();
        assert_eq!(new.name, "Display State2");
        assert_eq!(d.showing, new.id);
        assert!(new.hidden.contains(&body));
        assert_eq!(d.state_changes(), 0);
        assert_eq!(
            d.pane.typing.as_ref().map(|t| t.target.clone()),
            Some(PartField::StateName(new.id))
        );
        assert!(AppState::part_unsaved(d));
        s.commit_typing();
        run(&mut s, "edit.undo", Value::Null).unwrap();
        assert_eq!(doc(&s).display.states.len(), 1);
    }

    /// The default stays: its Delete is refused until another is the
    /// default. A state deleted while it shows gives way to the one before.
    #[test]
    fn the_default_is_never_deleted() {
        let (mut s, _) = part();
        let first = doc(&s).display.default;
        run(&mut s, "display_state.new", Value::Null).unwrap();
        s.commit_typing();
        let second = doc(&s).display.states[1].id;
        assert!(run(&mut s, "display_state.delete", json!({ "state": first })).is_err());
        run(
            &mut s,
            "display_state.make_default",
            json!({ "state": second }),
        )
        .unwrap();
        assert!(doc(&s).display.is_default(second));
        run(&mut s, "display_state.delete", json!({ "state": first })).unwrap();
        assert_eq!(doc(&s).display.states.len(), 1);
        assert!(run(&mut s, "display_state.delete", json!({ "state": second })).is_err());
    }

    /// A finish applied goes into the state showing: the body's own stays,
    /// another state shows the body's own, and it is a change to the part.
    #[test]
    fn a_finish_goes_into_the_state_showing() {
        let (mut s, body) = part();
        run(&mut s, "display_state.new", Value::Null).unwrap();
        s.commit_typing();
        run(
            &mut s,
            "look.apply",
            json!({ "kind": "finish", "name": "Gloss Paint", "bodies": [body.to_string()] }),
        )
        .unwrap();
        let d = doc(&s);
        let b = d.body_by_id(&body).unwrap();
        // kept by id
        assert_eq!(
            d.finish_of(b),
            d.library()
                .id_of(cad_core::materials::LookKind::Finish, "Gloss Paint")
        );
        assert_eq!(b.finish, None, "the body's own finish stays");
        assert_eq!(
            d.state.undo.first().map(String::as_str),
            Some("Apply Gloss Paint")
        );
        let default = d.display.default;
        run(&mut s, "display_state.show", json!({ "state": default })).unwrap();
        let d = doc(&s);
        assert_eq!(d.finish_of(d.body_by_id(&body).unwrap()), None);
        // the file carries the finish the state sets
        let sections = s.part_sections(doc(&s));
        assert!(sections.contains_key(crate::files::section::DISPLAY_STATES));
    }
}
