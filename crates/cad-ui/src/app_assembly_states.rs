//! Display states in an assembly: the assembly's own states, each
//! component's part state and a finish over its part's. The model is
//! `cad_core::display_states`; the Display states panel and its commands
//! are the part's (`display_states_view`, `app_display_states`), which
//! come here for an assembly.
//!
//! What shows of a component now is the engine's (`Component::visible`,
//! `hidden`), kept by Hide and Show as before; the state
//! showing is held under it, as a part's is: the panel counts what differs,
//! Update writes it in, Revert and showing another state make the engine
//! show the state again (one step of what shows, in a transaction with the
//! app's own step, so Undo takes both back).
//!
//! Which of its part's states a component shows, and a finish set over its
//! part's, are the state showing's, written into it as a part's finish is: a
//! change to the assembly. What the part's state hides inside it, and the
//! finishes it sets, are the part's: applied as the component is drawn
//! (`assembly_state::sync_scene`), so an edit of the part's states shows in
//! every assembly using it at once, and nothing of them is in the engine. A
//! sub-assembly's component shows one of the sub-assembly's own states the
//! same way, applied down through it (`assembly_edit::Linked::drawn`).
//!
//! A child module of `app_state` (declared there).

use super::*;
use crate::assembly_edit::Linked;
use crate::part_state::AppStep;
use cad_core::assembly::{Assembly, Component, HiddenItem, PartLink};
use cad_core::display_states::{DisplayState, DisplayStates, StateId};
use cad_core::materials::Library;
use cad_words::StepName;
use cad_words::ui::app_assembly_states as words;
use std::rc::Rc;

/// A component's part state picked (its menu's Display State ›).
pub const PART_STATE_STEP: cad_words::Msg = words::SHOW_PARTS_DISPLAY_STATE;
/// A component's finish set back to its part's (its menu's Finish ›).
pub const FINISH_AS_PART_STEP: cad_words::Msg = words::FINISH_AS_THE_PART;

/// A change to what shows in an assembly, as the engine makes it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ShowOp {
    /// Whole components shown or hidden.
    Visible(Vec<ObjectName>, bool),
    /// Something inside a component hidden or shown in this use.
    Inside(ObjectName, HiddenItem, bool),
}

impl OpenDocument {
    /// What an assembly from before display states starts with: Default,
    /// holding what shows now, so it opens as it was.
    pub(crate) fn assembly_states_now(a: &Assembly) -> DisplayStates {
        let mut s = DisplayStates::new(BTreeSet::new());
        let id = s.default;
        if let Some(state) = s.states.iter_mut().find(|x| x.id == id) {
            for c in &a.components {
                state.update_component(&c.name, c.visible, &c.hidden);
            }
        }
        s
    }

    /// What the assembly shows of `c`'s part, as last found.
    pub fn linked_of(&self, c: &Component) -> Option<&Linked> {
        self.assembly.as_ref()?.linked.get(&c.part.key())
    }

    /// Which of its part's states `c` shows in the state showing: its own,
    /// else none (the part's default).
    pub fn shows_of(&self, c: &ObjectName) -> Option<StateId> {
        self.state_showing().shows.get(c).copied()
    }

    /// The state of its part `c` shows, if its part has states to say.
    pub fn part_state_of(&self, c: &Component) -> Option<&DisplayState> {
        self.linked_of(c)?.state(self.shows_of(&c.name))
    }

    /// What `c` shows of what is in it, the state its part or sub-assembly
    /// shows applied down through it, with the finish set
    /// over it in the state showing.
    pub fn drawn_of(&self, c: &Component) -> Option<crate::assembly_edit::Drawn> {
        let l = self.linked_of(c)?;
        Some(l.drawn(
            c.sub.as_deref(),
            self.shows_of(&c.name),
            self.state_showing().finish_over(&c.name, c.seed()),
            self.state_showing().body_finishes_over(&c.name, c.seed()),
        ))
    }

    /// The name of the state `c` shows of its part or sub-assembly where it
    /// is not its default: the tag on its row ("Lid off").
    pub fn part_state_tag(&self, c: &Component) -> Option<String> {
        self.linked_of(c)?.tag(self.shows_of(&c.name))
    }

    /// How many things show otherwise than the assembly's state showing
    /// has them: Hide and Show held on top of it.
    pub(crate) fn assembly_changes(&self) -> usize {
        let Some(a) = self.state.assembly.as_ref() else {
            return 0;
        };
        let state = self.state_showing();
        a.components
            .iter()
            .map(|c| state.component_changes(&c.name, c.visible, &c.hidden))
            .sum()
    }

    /// What shows now as a state: what is hidden, with the finishes and
    /// part states of the state showing (an assembly's New).
    pub(crate) fn assembly_now(&self) -> DisplayState {
        let showing = self.state_showing();
        let mut s = DisplayState {
            finishes: showing.finishes.clone(),
            shows: showing.shows.clone(),
            ..Default::default()
        };
        if let Some(a) = self.state.assembly.as_ref() {
            for c in &a.components {
                s.update_component(&c.name, c.visible, &c.hidden);
            }
        }
        s
    }

    /// What the engine is asked so what shows is as `target` has it.
    pub(crate) fn ops_to_show(&self, target: &DisplayState) -> Vec<ShowOp> {
        let Some(a) = self.state.assembly.as_ref() else {
            return vec![];
        };
        let (mut show, mut hide) = (vec![], vec![]);
        let mut inside = vec![];
        for c in &a.components {
            let (visible, want) = target.component_shows(&c.name);
            if visible != c.visible {
                if visible {
                    show.push(c.name.clone());
                } else {
                    hide.push(c.name.clone());
                }
            }
            for i in want.iter().filter(|i| !c.hidden.contains(i)) {
                inside.push(ShowOp::Inside(c.name.clone(), i.clone(), true));
            }
            for i in c.hidden.iter().filter(|i| !want.contains(*i)) {
                inside.push(ShowOp::Inside(c.name.clone(), i.clone(), false));
            }
        }
        let mut ops = vec![];
        if !show.is_empty() {
            ops.push(ShowOp::Visible(show, true));
        }
        if !hide.is_empty() {
            ops.push(ShowOp::Visible(hide, false));
        }
        ops.extend(inside);
        ops
    }

    /// The finish body `b` of component `c` shows in the state showing: the
    /// one set over its part's here, else its part state's, else its own.
    pub fn component_finish<'a>(
        &'a self,
        c: &ObjectName,
        part_state: Option<&'a DisplayState>,
        b: &'a cad_core::assembly::LinkedBody,
    ) -> Option<&'a str> {
        match self.state_showing().finishes.get(c) {
            Some(set) => set.as_deref(),
            None => match part_state {
                Some(s) => s.finish_of(&b.id, b.finish.as_deref()),
                None => b.finish.as_deref(),
            },
        }
    }
}

impl AppState {
    /// What assembly `doc` shows of each part its components use, found
    /// again: a part open here says its own (its states as they are now,
    /// its bodies' looks, what it sees of the library); else its file's, as
    /// the engine read it (`Assembly::parts`). A sub-assembly's the same, and
    /// of its own parts, to any depth.
    pub(crate) fn refresh_linked(&mut self, doc: DocId) {
        let Some(d) = self.doc(doc) else {
            return;
        };
        let Some(a) = d.state.assembly.as_ref() else {
            return;
        };
        let mut linked = BTreeMap::new();
        for c in a.components.iter().filter(|c| !c.part.missing) {
            let key = c.part.key();
            if linked.contains_key(&key) {
                continue;
            }
            let l = self.linked_for(doc, &key, Some(&c.part), a.parts.get(&key), 0);
            linked.insert(key, l);
        }
        if let Some(v) = self.doc_mut(doc).and_then(|d| d.assembly.as_mut()) {
            v.linked = linked;
            v.linked_generation += 1;
        }
        if let Some(d) = self.doc_mut(doc) {
            crate::assembly_state::sync_scene(d);
        }
        self.pane_gen += 1;
    }

    /// What a use in `doc` shows of the part or sub-assembly of `key`
    /// (`link`, where the use says it; else found by its key): its own, open
    /// here, else as `file` has it.
    fn linked_for(
        &self,
        doc: DocId,
        key: &str,
        link: Option<&PartLink>,
        file: Option<&cad_core::assembly::LinkedPart>,
        depth: usize,
    ) -> Linked {
        let open = self.documents.iter().find(|o| {
            o.id != doc
                && (o.state.part.is_some() || o.state.assembly.is_some())
                && match link {
                    // by its file, so never a copy of it
                    Some(l) => crate::assembly_state::is_linked(&o.state.path, &o.state.uid, l),
                    None => {
                        o.state
                            .path
                            .as_ref()
                            .is_some_and(|p| p.display().to_string() == key)
                            || o.state.uid.as_deref() == Some(key)
                    }
                }
        });
        let mut bodies = file.map(|f| f.bodies.clone()).unwrap_or_default();
        let deeper = depth < crate::assembly_edit::MAX_DEPTH;
        match open {
            Some(o) if o.state.part.is_some() => {
                // its looks as it has them now
                for b in &mut bodies {
                    if let Some(own) = o.bodies().iter().find(|x| x.id == b.id) {
                        b.material = own.material.clone();
                        b.finish = own.finish.clone();
                        b.from = own.from.clone();
                    }
                }
                Linked {
                    states: Some(o.display.clone()),
                    exploded: Default::default(),
                    bodies,
                    library: o.library.clone(),
                    parts: BTreeMap::new(),
                }
            }
            Some(o) => {
                // a sub-assembly open here: its states as they are now, and
                // its parts as it sees them
                let mut parts = BTreeMap::new();
                if let Some(a) = o.state.assembly.as_ref().filter(|_| deeper) {
                    for c in a.components.iter().filter(|c| !c.part.missing) {
                        let key = c.part.key();
                        if parts.contains_key(&key) {
                            continue;
                        }
                        let l = self.linked_for(
                            o.id,
                            &key,
                            Some(&c.part),
                            a.parts.get(&key),
                            depth + 1,
                        );
                        parts.insert(key, l);
                    }
                }
                Linked {
                    states: Some(o.display.clone()),
                    exploded: o.exploded.clone(),
                    bodies,
                    library: self.library.clone(),
                    parts,
                }
            }
            None => {
                let states = file
                    .and_then(|f| f.display_states.clone())
                    .and_then(|v| serde_json::from_value::<DisplayStates>(v).ok())
                    .map(DisplayStates::tidy);
                let own = file
                    .and_then(|f| f.materials.clone())
                    .and_then(|v| serde_json::from_value::<Library>(v).ok());
                let library = match own {
                    Some(own) if !own.is_empty() => Rc::new(self.library.with_own(&own)),
                    _ => self.library.clone(),
                };
                let parts = file
                    .filter(|_| deeper)
                    .map(|f| {
                        f.parts
                            .iter()
                            .map(|(k, lp)| {
                                (
                                    k.clone(),
                                    self.linked_for(doc, k, None, Some(lp), depth + 1),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let exploded = file
                    .and_then(|f| f.exploded.clone())
                    .and_then(|v| serde_json::from_value(v).ok())
                    .unwrap_or_default();
                Linked {
                    states,
                    exploded,
                    bodies,
                    library,
                    parts,
                }
            }
        }
    }

    /// Every open assembly's parts found again: a part's states or looks
    /// changed, or a part opened or closed.
    pub(crate) fn refresh_linked_all(&mut self) {
        let docs: Vec<DocId> = self
            .documents
            .iter()
            .filter(|d| d.state.assembly.is_some())
            .map(|d| d.id)
            .collect();
        for doc in docs {
            self.refresh_linked(doc);
        }
    }

    /// One change of the assembly's own as a step of its Undo: the app's
    /// step `number` (`part.library_step`), and what the engine shows made
    /// as `ops` say, in one transaction called `step`.
    pub(crate) fn send_assembly_step(
        &mut self,
        doc: DocId,
        step: impl Into<StepName>,
        number: u64,
        ops: Vec<ShowOp>,
    ) {
        let step = step.into();
        let have = self.fresh_meshes(doc);
        let mesh = self.view_mesh();
        let name = step.to_owned();
        self.worker.submit_as(Task::Background, move |k| {
            let got = block(async {
                k.transaction_begin(doc, name.clone()).await?;
                let made: Result<(), cad_kernel::KernelError> = async {
                    k.part_library_step(cad_protocol::methods::part::LibraryStepParams {
                        doc,
                        name: name.clone(),
                        step: number,
                        renames: vec![],
                    })
                    .await?;
                    for op in ops {
                        match op {
                            ShowOp::Visible(comps, on) => {
                                k.assembly_set_visible(doc, comps, on).await?;
                            }
                            ShowOp::Inside(c, item, hide) => {
                                k.assembly_set_hidden(doc, c, item, hide).await?;
                            }
                        }
                    }
                    Ok(())
                }
                .await;
                match made {
                    Ok(()) => k.transaction_commit(doc).await?,
                    Err(e) => {
                        let _ = k.transaction_abort(doc).await;
                        return Err(e);
                    }
                }
                let tree = k.doc_tree(doc).await?;
                let meshes = crate::assembly_state::meshes_for(k, mesh, doc, &tree, &have).await;
                Ok::<_, cad_kernel::KernelError>((tree, meshes))
            });
            match got {
                Ok((tree, meshes)) => KernelReply::Assembly {
                    doc,
                    reply: crate::assembly_state::AssemblyReply::Changed {
                        tree: Box::new(tree),
                        made: vec![],
                        meshes,
                    },
                },
                Err(e) => KernelReply::Assembly {
                    doc,
                    reply: crate::assembly_state::AssemblyReply::Failed {
                        what: name.said(),
                        message: crate::app_state::human_text(&e),
                    },
                },
            }
        });
    }

    /// The assembly's states changed by `f`: one step of its Undo called
    /// `step`, a change to the assembly unless `step` is one of what shows
    /// (`SHOWN_STEPS`). Where another state shows after it, or `revert`,
    /// what shows is made as the state showing has it, in the same step.
    pub(crate) fn change_assembly_states(
        &mut self,
        step: impl Into<StepName>,
        revert: bool,
        f: impl FnOnce(&mut OpenDocument) -> Result<(), cad_words::Text>,
    ) -> Result<(), cad_words::Text> {
        let step = step.into();
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let doc = d.id;
        if self.assembly_tool_running() {
            return Err(FINISH_FIRST.into());
        }
        if !crate::part_state::is_shown_step(step.as_str())
            && let Some(why) = self.pdm_refuse_change(doc)
        {
            return Err(why.into());
        }
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let before = d.states_now();
        let was = d.showing;
        f(d)?;
        let after = d.states_now();
        let ops = if revert || d.showing != was {
            let target = d.state_showing().clone();
            d.ops_to_show(&target)
        } else {
            vec![]
        };
        if after == before && ops.is_empty() {
            return Ok(());
        }
        crate::assembly_state::sync_scene(d);
        let number = self.next_library_step;
        self.next_library_step += 1;
        let kept = if crate::part_state::is_shown_step(step.as_str()) {
            AppStep::Shown(before.shown, after.shown)
        } else {
            AppStep::States(Box::new(before), Box::new(after))
        };
        let shown_only = matches!(kept, AppStep::Shown(..));
        self.library_steps.insert(number, kept);
        self.send_assembly_step(doc, step, number, ops);
        // an assembly using this one shows its states as they are now
        if !shown_only {
            self.refresh_linked_all();
        }
        self.pane_gen += 1;
        Ok(())
    }

    /// The components the menu or the selection names: `components`, else
    /// `component`, else those selected.
    fn components_arg(&self, args: &Value) -> Vec<ObjectName> {
        if let Some(list) = args.get("components").and_then(Value::as_array) {
            return list
                .iter()
                .filter_map(Value::as_str)
                .map(ObjectName::from)
                .collect();
        }
        if let Some(c) = args.get("component").and_then(Value::as_str) {
            return vec![ObjectName::from(c)];
        }
        self.active()
            .map(crate::assembly_state::selected_components)
            .unwrap_or_default()
    }

    /// `assembly.component_state {component(s), state}`: which of its
    /// part's states each shows, in the state showing (its part's default
    /// kept as none, so it follows the part's default).
    pub(crate) fn set_component_state(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let comps = self.components_arg(args);
        if comps.is_empty() {
            return Err(words::SELECT_A_COMPONENT_FIRST.into());
        }
        let state =
            args.get("state")
                .and_then(Value::as_u64)
                .ok_or(cad_words::Text::from(words::WHICH_DISPLAY_STATE))? as StateId;
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let a = d
            .state
            .assembly
            .as_ref()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let mut picks = vec![];
        for name in &comps {
            let c = a
                .component(name)
                .ok_or(cad_words::Text::from(words::THAT_COMPONENT_IS_GONE))?;
            let states = d
                .linked_of(c)
                .and_then(|l| l.states.as_ref())
                .ok_or_else(|| words::label_has_no_display_states_to(&c.label))?;
            let s = states
                .state(state)
                .ok_or_else(|| words::label_has_no_such_display_state(&c.label))?;
            picks.push((name.clone(), (!states.is_default(s.id)).then_some(s.id)));
        }
        self.change_assembly_states(PART_STATE_STEP, false, |d| {
            let id = d.state_showing().id;
            let st = d
                .display
                .states
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or(cad_words::Text::from(words::NO_SUCH_DISPLAY_STATE))?;
            for (c, pick) in picks {
                match pick {
                    Some(s) => st.shows.insert(c, s),
                    None => st.shows.remove(&c),
                };
            }
            Ok(())
        })
    }

    /// `assembly.component_finish {component(s), finish}`: a finish set over
    /// each one's part's in the state showing (`finish` null: Raw); with
    /// `"part": true`, its part's again.
    pub(crate) fn set_component_finish(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let comps = self.components_arg(args);
        if comps.is_empty() {
            return Err(words::SELECT_A_COMPONENT_FIRST.into());
        }
        let as_part = args.get("part").and_then(Value::as_bool) == Some(true);
        let finish = args
            .get("finish")
            .and_then(Value::as_str)
            .map(str::to_owned);
        if let Some(f) = &finish
            && self
                .active()
                .is_none_or(|d| !d.library().has(cad_core::materials::LookKind::Finish, f))
        {
            return Err(words::there_is_no_finish_called_f(&f));
        }
        // kept as its id, asked for by a name too
        let finish = match (finish, self.active()) {
            (Some(f), Some(d)) => Some(d.look_typed(cad_core::materials::LookKind::Finish, &f)?),
            (f, _) => f,
        };
        let step = match (&finish, as_part) {
            (_, true) => cad_words::Text::from(FINISH_AS_PART_STEP),
            (Some(f), _) => words::apply_f(self.finish_shown(Some(f))),
            (None, _) => words::APPLY_RAW.into(),
        };
        self.change_assembly_states(step, false, |d| {
            let id = d.state_showing().id;
            let st = d
                .display
                .states
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or(cad_words::Text::from(words::NO_SUCH_DISPLAY_STATE))?;
            for c in comps {
                if as_part {
                    st.finishes.remove(&c);
                } else {
                    st.finishes.insert(c, finish.clone());
                }
            }
            Ok(())
        })
    }

    /// A click on a state's row in an assembly: it shows, the engine
    /// showing what it says; what was held on top of the state showing
    /// goes, and the status bar says so.
    pub(crate) fn show_assembly_state(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let id = match args.get("state").and_then(Value::as_u64) {
            Some(id) => d
                .display
                .state(id as StateId)
                .map(|s| s.id)
                .ok_or(cad_words::Text::from(words::NO_SUCH_DISPLAY_STATE))?,
            None => d.state_showing().id,
        };
        let dropped = d.assembly_changes();
        if id == d.state_showing().id && dropped == 0 {
            return Ok(());
        }
        let was = d.state_showing().name.clone();
        let step = crate::app_state::display_states::SHOW_STEP;
        self.change_assembly_states(StepName::plain(step), true, |d| {
            d.showing = id;
            Ok(())
        })?;
        let name = self
            .active()
            .map(|d| d.state_showing().name.clone())
            .unwrap_or_default();
        let said = match dropped {
            0 => words::name_shows(&name),
            n => words::name_shows_the_n_changes_to(&n, &name, &was),
        };
        self.say_status(said, false);
        Ok(())
    }

    /// Revert in an assembly: the state showing as it is, what was held on
    /// top of it gone.
    pub(crate) fn revert_assembly_state(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        if d.assembly_changes() == 0 {
            return Ok(());
        }
        let step = crate::app_state::display_states::REVERT_STEP;
        self.change_assembly_states(StepName::plain(step), true, |_| Ok(()))
    }

    /// + in an assembly: a new state holding what shows (what is hidden now,
    /// the state showing's finishes and part states), last in the list; it
    /// shows, its name in its row ready to type over, unless `name` gives it.
    pub(crate) fn new_assembly_state(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let given = crate::app_state::display_states::name_arg(args);
        let mut made = None;
        let step = crate::app_state::display_states::NEW_STEP;
        self.change_assembly_states(step, false, |d| {
            let like = d.assembly_now();
            let name = crate::app_state::display_states::new_name(d, given)?;
            let id = d.display.add_like(&name, like);
            d.showing = id;
            made = given.is_none().then_some((id, name));
            Ok(())
        })?;
        if let (Some((id, name)), Some(d)) = (made, self.active_mut()) {
            d.pane.states_folded = false;
            d.begin_typing(crate::part_state::PartField::StateName(id), name);
        }
        Ok(())
    }

    /// Update in an assembly: what shows of every component now goes into
    /// the state showing.
    pub(crate) fn update_assembly_state(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        if let Some(id) = args.get("state").and_then(Value::as_u64)
            && id as StateId != d.state_showing().id
        {
            return Err(words::name_is_not_showing(
                &d.display.resolve(id as StateId).name,
            ));
        }
        if d.assembly_changes() == 0 {
            return Ok(());
        }
        let step = crate::app_state::display_states::UPDATE_STEP;
        self.change_assembly_states(step, false, |d| {
            let id = d.state_showing().id;
            let now: Vec<(ObjectName, bool, Vec<HiddenItem>)> = d
                .state
                .assembly
                .iter()
                .flat_map(|a| &a.components)
                .map(|c| (c.name.clone(), c.visible, c.hidden.clone()))
                .collect();
            let st = d
                .display
                .states
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or(cad_words::Text::from(words::NO_SUCH_DISPLAY_STATE))?;
            for (c, visible, hidden) in now {
                st.update_component(&c, visible, &hidden);
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::{Duration, Instant};

    fn state() -> AppState {
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        settle(&mut s);
        s
    }

    fn settle(s: &mut AppState) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while s.jobs_in_flight() > 0 && Instant::now() < deadline {
            s.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(2));
        }
        s.tick(Instant::now() + Duration::from_secs(10));
    }

    fn run(s: &mut AppState, id: &str, args: Value) {
        let spec = s.commands.get(id).unwrap().id;
        s.execute(spec, args)
            .unwrap_or_else(|e| panic!("{id}: {e}"));
        settle(s);
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("cad-ui-asm-states-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Two parts saved (Plate, with a second display state; Block) and a new
    /// assembly with both in; the components' names.
    fn assembled(name: &str) -> (AppState, std::path::PathBuf, ObjectName, ObjectName) {
        let dir = scratch(name);
        let mut s = state();
        run(&mut s, "display_state.new", Value::Null);
        s.commit_typing();
        run(&mut s, "display_state.show", json!({ "state": 1 }));
        run(
            &mut s,
            "file.save",
            json!({ "path": dir.join("Plate.vola") }),
        );
        run(&mut s, "file.new", Value::Null);
        run(
            &mut s,
            "file.save",
            json!({ "path": dir.join("Block.vola") }),
        );
        run(&mut s, "file.new_assembly", Value::Null);
        run(&mut s, "assembly.insert", json!({ "part": 0 }));
        run(&mut s, "assembly.insert", json!({ "part": 1 }));
        let a = s.active().unwrap().state.assembly.clone().unwrap();
        let (plate, block) = (a.components[0].name.clone(), a.components[1].name.clone());
        (s, dir, plate, block)
    }

    fn component<'a>(s: &'a AppState, name: &ObjectName) -> &'a Component {
        s.active()
            .unwrap()
            .state
            .assembly
            .as_ref()
            .unwrap()
            .component(name)
            .unwrap()
    }

    fn changes(s: &AppState) -> usize {
        s.active().unwrap().state_changes()
    }

    /// A component shows its part's default, untagged; one
    /// of its part's other states picked from its menu goes into the
    /// assembly's state showing, tagged on its row; Undo takes it back.
    #[test]
    fn a_component_shows_the_part_state_picked_for_it() {
        let (mut s, _dir, plate, _) = assembled("part-state");
        let d = s.active().unwrap();
        let c = component(&s, &plate).clone();
        let states = d.linked_of(&c).and_then(|l| l.states.as_ref()).unwrap();
        assert_eq!(states.states.len(), 2, "the part open here says its own");
        assert_eq!(d.part_state_tag(&c), None);
        run(
            &mut s,
            "assembly.component_state",
            json!({ "component": plate.to_string(), "state": 2 }),
        );
        let d = s.active().unwrap();
        assert_eq!(d.part_state_tag(&c).as_deref(), Some("Display State2"));
        assert_eq!(d.state_showing().shows.get(&plate), Some(&2));
        assert!(
            d.state
                .undo
                .first()
                .is_some_and(|n| PART_STATE_STEP.made(n))
        );
        assert!(s.part_changed(d), "a change to the assembly");
        // its part's default again: none kept, so it follows the default
        run(
            &mut s,
            "assembly.component_state",
            json!({ "component": plate.to_string(), "state": 1 }),
        );
        assert!(s.active().unwrap().state_showing().shows.is_empty());
        run(&mut s, "edit.undo", Value::Null);
        let d = s.active().unwrap();
        assert_eq!(d.part_state_tag(&c).as_deref(), Some("Display State2"));
    }

    /// Hide and Show in an assembly are held on top of its state showing:
    /// counted, kept by Update, dropped by Revert and by showing another
    /// state (made in the engine, display-only), Undo bringing them back.
    #[test]
    fn hide_and_show_in_an_assembly_are_held_on_its_state() {
        let (mut s, _dir, plate, _) = assembled("held");
        run(&mut s, "display_state.new", Value::Null);
        s.commit_typing();
        let service = s.active().unwrap().state_showing().id;
        assert_eq!(changes(&s), 0, "a new state holds what shows");
        run(
            &mut s,
            "assembly.toggle_visible",
            json!({ "component": plate.to_string() }),
        );
        assert!(!component(&s, &plate).visible);
        assert_eq!(changes(&s), 1);
        run(&mut s, "display_state.update", Value::Null);
        assert_eq!(changes(&s), 0);
        assert!(s.active().unwrap().state_showing().hidden.contains(&plate));
        // Default shows it: the engine shows the component again
        run(&mut s, "display_state.show", json!({ "state": 1 }));
        assert!(component(&s, &plate).visible);
        assert_eq!(changes(&s), 0);
        // a step of what shows (newest first), nothing to commit
        let d = s.active().unwrap();
        let last = d.state.undo.first().cloned().unwrap_or_default();
        assert!(cad_core::assembly::is_view_step(&last), "{last}");
        run(&mut s, "display_state.show", json!({ "state": service }));
        assert!(!component(&s, &plate).visible);
        // shown for now, then Revert
        run(
            &mut s,
            "assembly.toggle_visible",
            json!({ "component": plate.to_string() }),
        );
        assert_eq!(changes(&s), 1);
        run(&mut s, "display_state.revert", Value::Null);
        assert!(!component(&s, &plate).visible);
        assert_eq!(changes(&s), 0);
        run(&mut s, "edit.undo", Value::Null);
        assert!(component(&s, &plate).visible, "Undo brings the change back");
        assert_eq!(changes(&s), 1);
    }

    /// A finish over a component's part's goes into the state showing, as
    /// its part's own finish would; Reset Finish takes it out; Undo too.
    #[test]
    fn a_finish_over_a_parts_goes_into_the_state_showing() {
        let (mut s, _dir, _, block) = assembled("finish");
        let name = block.to_string();
        // typed by its name, kept by its id
        let kind = cad_core::materials::LookKind::Finish;
        let finish = s.library.ids(kind)[0].clone();
        let called = s.library.name_of(kind, &finish).unwrap().to_owned();
        run(
            &mut s,
            "assembly.component_finish",
            json!({ "component": name, "finish": called }),
        );
        let d = s.active().unwrap();
        assert_eq!(
            d.state_showing().finishes.get(&block),
            Some(&Some(finish.clone()))
        );
        assert!(
            d.state
                .undo
                .first()
                .is_some_and(|n| n == &format!("Apply {called}"))
        );
        run(
            &mut s,
            "assembly.component_finish",
            json!({ "component": name, "part": true }),
        );
        assert!(s.active().unwrap().state_showing().finishes.is_empty());
        run(&mut s, "edit.undo", Value::Null);
        assert_eq!(
            s.active().unwrap().state_showing().finishes.get(&block),
            Some(&Some(finish))
        );
    }

    /// A copy shows in every state as what it copies does
    /// (its part state and finish), but in the state showing as it shows now;
    /// one Undo takes it out of the states with the copy.
    #[test]
    fn a_copy_shows_in_every_state_as_its_original() {
        let (mut s, _dir, plate, block) = assembled("copy-states");
        // kept by its id
        let finish = s.library.ids(cad_core::materials::LookKind::Finish)[0].clone();
        run(
            &mut s,
            "assembly.component_finish",
            json!({ "component": plate.to_string(), "finish": finish }),
        );
        run(
            &mut s,
            "assembly.component_state",
            json!({ "component": plate.to_string(), "state": 2 }),
        );
        // another state, the plate hidden in it
        let first = s.active().unwrap().state_showing().id;
        run(&mut s, "display_state.new", Value::Null);
        s.commit_typing();
        let other = s.active().unwrap().state_showing().id;
        run(
            &mut s,
            "assembly.toggle_visible",
            json!({ "component": plate.to_string() }),
        );
        run(&mut s, "display_state.update", Value::Null);
        run(&mut s, "display_state.show", json!({ "state": first }));
        assert!(component(&s, &plate).visible);
        let states_were = s.active().unwrap().display.clone();
        let undo = s.active().unwrap().state.undo.len();

        run(
            &mut s,
            "selection.set",
            json!({ "object": plate.to_string() }),
        );
        run(&mut s, "edit.copy", Value::Null);
        run(&mut s, "edit.paste", Value::Null);
        run(&mut s, "assembly.place_accept", Value::Null);
        let d = s.active().unwrap();
        let copy = d.state.assembly.as_ref().unwrap().components[2]
            .name
            .clone();
        let showing = d.state_showing();
        assert_eq!(showing.finishes.get(&copy), Some(&Some(finish.clone())));
        assert_eq!(showing.shows.get(&copy), Some(&2));
        assert!(!showing.hidden.contains(&copy));
        let there = d.display.state(other).unwrap();
        assert!(there.hidden.contains(&copy), "hidden where the plate is");
        assert_eq!(there.finishes.get(&copy), there.finishes.get(&plate));
        assert_eq!(changes(&s), 0, "nothing held on top of the state");
        assert_eq!(d.state.undo.len(), undo + 1, "{:?}", d.state.undo);
        assert!(!d.display.state(other).unwrap().hidden.contains(&block));

        run(&mut s, "edit.undo", Value::Null);
        let d = s.active().unwrap();
        assert_eq!(d.state.assembly.as_ref().unwrap().components.len(), 2);
        assert_eq!(d.display, states_were, "the states as they were");
    }

    /// An assembly's states save in its file and open again, the one
    /// showing too.
    #[test]
    fn an_assemblys_states_save_and_open_again() {
        let (mut s, dir, plate, _) = assembled("save");
        run(&mut s, "display_state.new", Value::Null);
        s.commit_typing();
        run(
            &mut s,
            "assembly.toggle_visible",
            json!({ "component": plate.to_string() }),
        );
        run(&mut s, "display_state.update", Value::Null);
        let path = dir.join("Mount.vola");
        run(&mut s, "file.save", json!({ "path": path }));
        let saved = s.active().unwrap().display.clone();
        run(&mut s, "file.close", Value::Null);
        run(&mut s, "file.open", json!({ "path": path }));
        let d = s.active().unwrap();
        assert!(d.state.assembly.is_some());
        assert_eq!(d.display, saved);
        assert_eq!(d.state_showing().name, "Display State2");
        assert_eq!(d.state_changes(), 0);
    }
}
