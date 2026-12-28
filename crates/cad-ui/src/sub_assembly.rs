//! Make Sub-assembly and Dissolve Sub-assembly, the tools:
//! which components, the name, and what the engine says will happen, asked
//! again as they change. Nothing changes until OK, which is one undo step.
//! The panels are `sub_assembly_view.rs`; the work is the engine's
//! (`cad-engine/src/assembly/sub.rs`).

use crate::app_state::{AppState, KernelReply, OpenDocument, block};
use crate::assembly_state::AssemblyReply;
use crate::busy::Task;
use crate::part_state::PartField;
use cad_core::assembly::{Assembly, Component};
use cad_core::exploded::{self, ExplodedViews};
use cad_core::ids::{DocId, ObjectName};
use cad_protocol::assembly as pa;
use cad_words::Text;
use cad_words::ui::sub_assembly as words;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The tools' names, for the menus too.
pub use words::{DISSOLVE_SUB_ASSEMBLY as DISSOLVE, MAKE_SUB_ASSEMBLY as MAKE};

/// Which of the two is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Make,
    Dissolve,
}

/// What the engine says would happen.
#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    Make(pa::MakeSubPlan),
    Dissolve(pa::DissolvePlan),
}

/// The tool open.
#[derive(Clone, Debug, PartialEq)]
pub struct SubTool {
    pub which: Which,
    /// The components chosen, a pattern's by its seeds; Dissolve's one.
    pub components: Vec<ObjectName>,
    pub name: String,
    /// The one fixed inside, once chosen; until then the plan's.
    pub fixed: Option<ObjectName>,
    pub plan: Option<Plan>,
    pub error: Option<Text>,
    /// The plan asked for last: an answer to one before it is dropped.
    pub asked: u64,
}

impl SubTool {
    /// Why OK waits.
    pub fn waits(&self) -> Option<Text> {
        match self.which {
            Which::Make if self.components.is_empty() => Some(words::SELECT_AT_LEAST_TWO.into()),
            Which::Dissolve if self.components.is_empty() => {
                Some(words::SELECT_A_SUB_ASSEMBLY.into())
            }
            _ if self.error.is_some() => self.error.clone(),
            Which::Make if self.name.trim().is_empty() => Some(words::GIVE_IT_A_NAME.into()),
            _ if self.plan.is_none() => Some(words::STILL_READING.into()),
            _ => None,
        }
    }

    /// The status bar's line: what it waits for, else what a click does.
    pub fn hint(&self) -> String {
        let (title, now) = match self.which {
            Which::Make => (MAKE, words::CLICK_TO_ADD_OR_REMOVE),
            Which::Dissolve => (DISSOLVE, words::CLICK_TO_CHOOSE_ANOTHER),
        };
        let now = self.waits().unwrap_or_else(|| now.into());
        cad_words::app::label_value(title.text(), now).to_string()
    }

    pub fn make_plan(&self) -> Option<&pa::MakeSubPlan> {
        match &self.plan {
            Some(Plan::Make(p)) => Some(p),
            _ => None,
        }
    }

    /// Every component lit in the view: all that goes in, or the one that is
    /// dissolved.
    pub fn lit(&self) -> &[ObjectName] {
        self.make_plan().map_or(&self.components, |p| &p.components)
    }
}

/// The seeds of the pattern `c` is a seed or a copy of; itself where it is in
/// none.
fn whole_pattern(a: &Assembly, c: &Component) -> Vec<ObjectName> {
    let of = c.pattern.as_ref().map(|x| &x.pattern);
    a.patterns
        .iter()
        .find(|p| of == Some(&p.name) || p.seeds.contains(&c.name))
        .map_or_else(|| vec![c.name.clone()], |p| p.seeds.clone())
}

/// `Sub-assembly1`, or the next number no component has.
fn default_name(a: &Assembly) -> String {
    (1..)
        .map(|n| format!("{}{n}", words::SUB_ASSEMBLY.english()))
        .find(|l| a.components.iter().all(|c| c.label != *l))
        .expect("a number not used")
}

impl AppState {
    pub fn sub_tool(&self) -> Option<&SubTool> {
        self.active_assembly()
            .and_then(|d| d.assembly.as_ref())
            .and_then(|v| v.sub.as_ref())
    }

    fn sub_tool_mut(&mut self) -> Option<&mut SubTool> {
        self.view_mut().and_then(|v| v.sub.as_mut())
    }

    /// The tool's commands, and the two that open it.
    pub(crate) fn sub_assembly_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), Text>> {
        let name = |k: &str| {
            args.get(k)
                .and_then(Value::as_str)
                .map(|n| ObjectName(n.to_owned()))
        };
        Some(match id {
            "assembly.make_sub_assembly" => self.open_sub_tool(Which::Make, name("component")),
            "assembly.dissolve_sub_assembly" => {
                self.open_sub_tool(Which::Dissolve, name("component"))
            }
            // {"component"}: out of the box
            "assembly.sub_unpick" => match name("component") {
                Some(n) => self.sub_toggle(&n),
                None => Ok(()),
            },
            "assembly.sub_name" => {
                let Some(now) = self.sub_tool().map(|t| t.name.clone()) else {
                    return Some(Err(words::NOT_OPEN.into()));
                };
                if let Some(d) = self.active_mut() {
                    d.begin_typing(PartField::SubAssemblyName, now);
                }
                Ok(())
            }
            // {"component"}: the one fixed inside
            "assembly.sub_fixed" => {
                if let Some(t) = self.sub_tool_mut() {
                    t.fixed = name("component");
                }
                self.sub_ask();
                Ok(())
            }
            "assembly.sub_accept" => self.sub_accept(),
            "assembly.sub_cancel" => {
                self.close_sub_tool();
                Ok(())
            }
            _ => return None,
        })
    }

    pub(crate) fn close_sub_tool(&mut self) {
        if let Some(d) = self.active_mut() {
            if d.pane
                .typing
                .as_ref()
                .is_some_and(|e| e.target == PartField::SubAssemblyName)
            {
                d.pane.typing = None;
            }
            if let Some(v) = d.assembly.as_mut() {
                v.sub = None;
            }
        }
    }

    pub(crate) fn commit_sub_assembly_name(&mut self, text: String) -> Result<(), Text> {
        if let Some(t) = self.sub_tool_mut()
            && !text.is_empty()
        {
            t.name = text;
        }
        Ok(())
    }

    /// Opens on `named`, else on what is selected.
    fn open_sub_tool(&mut self, which: Which, named: Option<ObjectName>) -> Result<(), Text> {
        if self.sub_tool().is_some_and(|t| t.which == which) {
            return Ok(());
        }
        let doc = self.assembly_doc()?;
        // one tool at a time
        if self.sub_waits(doc) {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        let d = self
            .active_assembly()
            .ok_or(Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let a = d
            .state
            .assembly
            .as_ref()
            .ok_or(Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let selected: Vec<ObjectName> = match named {
            Some(n) => vec![n],
            None => d.selection.items.iter().map(|i| i.object.clone()).collect(),
        };
        let mut components: Vec<ObjectName> = vec![];
        for c in selected.iter().filter_map(|n| a.component(n)) {
            match which {
                Which::Make => {
                    for n in whole_pattern(a, c) {
                        if !components.contains(&n) {
                            components.push(n);
                        }
                    }
                }
                Which::Dissolve if c.sub.is_some() && components.is_empty() => {
                    components.push(c.name.clone());
                }
                Which::Dissolve => {}
            }
        }
        // a pattern's row selected: its seeds
        for p in a.patterns.iter().filter(|p| selected.contains(&p.name)) {
            if which == Which::Make {
                components.extend(p.seeds.clone());
            }
        }
        components.dedup();
        let name = default_name(a);
        if let Some(d) = self.active_mut() {
            d.selection.items.clear();
            if let Some(v) = d.assembly.as_mut() {
                v.inner_picks.clear();
                v.datum_picks.clear();
                v.mate = None;
                v.inserting = false;
                v.sub = Some(SubTool {
                    which,
                    components,
                    name,
                    fixed: None,
                    plan: None,
                    error: None,
                    asked: 0,
                });
            }
        }
        self.sub_ask();
        Ok(())
    }

    /// A tool holds a step open, or its panel is up.
    fn sub_waits(&self, doc: DocId) -> bool {
        self.mate_previewing(doc)
            || self.pattern_tool().is_some()
            || self.assembly_transforming()
            || self.assembly_splitting()
            || self.sub_tool().is_some()
    }

    /// A click while the tool is open: a component in, or out again.
    pub(crate) fn sub_pick(&mut self, args: &Value) -> Option<Result<(), Text>> {
        self.sub_tool()?;
        let Some(object) = args.get("object").and_then(Value::as_str) else {
            // a click on nothing is a slip: the picks stay
            return Some(Ok(()));
        };
        Some(self.sub_toggle(&ObjectName::from(object)))
    }

    fn sub_toggle(&mut self, name: &ObjectName) -> Result<(), Text> {
        let a = self
            .active_assembly()
            .and_then(|d| d.state.assembly.as_ref())
            .ok_or(Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let pattern = a.patterns.iter().find(|p| p.name == *name);
        let (all, sub) = match (a.component(name), pattern) {
            (Some(c), _) => (whole_pattern(a, c), c.sub.is_some()),
            (None, Some(p)) => (p.seeds.clone(), false),
            _ => return Err(words::NOT_A_COMPONENT.into()),
        };
        let t = self.sub_tool_mut().ok_or(Text::from(words::NOT_OPEN))?;
        match t.which {
            Which::Make => {
                let had = t.components.len();
                t.components.retain(|n| !all.contains(n));
                if t.components.len() == had {
                    t.components.extend(all);
                }
                if t.fixed.as_ref().is_some_and(|f| !t.components.contains(f)) {
                    t.fixed = None;
                }
            }
            Which::Dissolve if t.components.contains(name) => t.components.clear(),
            Which::Dissolve if sub => t.components = vec![name.clone()],
            Which::Dissolve => return Err(words::NOT_A_SUB_ASSEMBLY.into()),
        }
        self.sub_ask();
        Ok(())
    }

    /// Asks the engine what the tool as it stands would do.
    pub(crate) fn sub_ask(&mut self) {
        let Some(doc) = self.active_assembly().map(|d| d.id) else {
            return;
        };
        // a virtual one as its tab has it: its changes go into the assembly
        // first
        if self.sub_tool().is_some_and(|t| t.which == Which::Dissolve) {
            match self.keep_first(doc, crate::virtual_docs::Next::AskSub) {
                Ok(Some(_)) => {}
                Ok(None) => return,
                Err(why) => {
                    if let Some(t) = self.sub_tool_mut() {
                        t.error = Some(why);
                    }
                    return;
                }
            }
        }
        let unsaved = self
            .sub_tool()
            .filter(|t| t.which == Which::Dissolve)
            .and_then(|t| self.open_with_changes(t.components.first()?));
        let Some(t) = self.sub_tool_mut() else { return };
        t.asked += 1;
        t.error = None;
        // one component more or less: the plan before stays until the next is
        // here, so the panel does not blink
        if t.components.is_empty() {
            t.plan = None;
            return;
        }
        if let Some(name) = unsaved {
            t.plan = None;
            t.error = Some(words::save_it_first(&name));
            return;
        }
        let (which, asked) = (t.which, t.asked);
        let p = make_params(doc, t);
        self.worker.submit_as(Task::Background, move |k| {
            let plan = match which {
                Which::Make => block(k.assembly_make_sub_plan(p)).map(Plan::Make),
                Which::Dissolve => {
                    let component = p.components.first().cloned().unwrap_or_default();
                    block(k.assembly_dissolve_sub_plan(doc, component)).map(Plan::Dissolve)
                }
            };
            KernelReply::Assembly {
                doc,
                reply: AssemblyReply::SubPlan {
                    asked,
                    plan: Box::new(plan.map_err(|e| crate::app_state::human_text(&e))),
                },
            }
        });
    }

    /// The name of the sub-assembly `component` is, where it is open in a tab
    /// with changes its file has not.
    fn open_with_changes(&self, component: &ObjectName) -> Option<String> {
        let c = self
            .active_assembly()?
            .state
            .assembly
            .as_ref()?
            .component(component)?;
        self.documents
            .iter()
            .find(|o| crate::assembly_state::is_linked(&o.state.path, &o.state.uid, &c.part))
            .filter(|o| self.has_unsaved_work(o))
            .map(|_| c.part.label.clone())
    }

    fn sub_accept(&mut self) -> Result<(), Text> {
        self.commit_typing();
        let doc = self.assembly_doc()?;
        let t = self.sub_tool().ok_or(Text::from(words::NOT_OPEN))?;
        if let Some(why) = t.waits() {
            return Err(why);
        }
        let t = t.clone();
        // what goes in or comes out of the assembly's file as it is now
        let again = crate::virtual_docs::Next::Run("assembly.sub_accept", Value::Null);
        if self.keep_first(doc, again)?.is_none() {
            return Ok(());
        }
        let mut p = make_params(doc, &t);
        self.close_sub_tool();
        let exploded = self.exploded_after(&t);
        if t.which == Which::Make {
            p.data = crate::virtual_docs::file_section(true);
        }
        if let Some((now, sections)) = exploded {
            p.data.extend(sections);
            p.library_step = self.stage_exploded(now);
        }
        match t.which {
            Which::Make => {
                let count = t.make_plan().map_or(0, |p| p.components.len());
                if let Some(v) = self.view_mut() {
                    v.regrouped = Some((Which::Make, t.name.trim().to_owned(), count));
                }
                self.assembly_job(
                    doc,
                    words::MAKE_SUB_ASSEMBLY,
                    words::MAKING.text(),
                    move |k| block(k.assembly_make_sub(p)),
                );
            }
            Which::Dissolve => {
                let component = p.components.first().cloned().unwrap_or_default();
                let step = p.library_step;
                let count = match &t.plan {
                    Some(Plan::Dissolve(p)) => p.count,
                    _ => 0,
                };
                let shown = self
                    .active_assembly()
                    .and_then(|d| d.state.assembly.as_ref()?.component(&component))
                    .map(Component::display_name)
                    .unwrap_or_default();
                if let Some(v) = self.view_mut() {
                    v.regrouped = Some((Which::Dissolve, shown, count));
                }
                self.assembly_job(
                    doc,
                    words::DISSOLVE_SUB_ASSEMBLY,
                    words::DISSOLVING.text(),
                    move |k| block(k.assembly_dissolve_sub(doc, component, step)),
                );
            }
        }
        Ok(())
    }

    /// The exploded views as the tool's OK leaves them, and the sections the new
    /// sub-assembly's file is to have; none where they stay as they are.
    fn exploded_after(&self, t: &SubTool) -> Option<(ExplodedViews, BTreeMap<String, Value>)> {
        let d = self.active_assembly()?;
        if d.exploded.is_empty() {
            return None;
        }
        let a = d.state.assembly.as_ref()?;
        let (now, sections) = match t.plan.as_ref()? {
            Plan::Make(p) => {
                let made = exploded::Moved {
                    name: p.made.clone(),
                    label: format!("{}<1>", t.name.trim()),
                };
                let turn = p.placement.rotation().inverse();
                let (now, own) = d.exploded.gone_inside(&p.components, &made, turn);
                let mut sections = BTreeMap::new();
                if !own.is_empty() {
                    let own = serde_json::to_value(own).unwrap_or_default();
                    sections.insert(exploded::SECTION.to_owned(), own);
                }
                (now, sections)
            }
            Plan::Dissolve(p) => {
                let c = a.component(t.components.first()?)?;
                let names: Vec<(ObjectName, exploded::Moved)> = p
                    .names
                    .iter()
                    .map(|(was, name, label)| {
                        let (name, label) = (name.clone(), label.clone());
                        (was.clone(), exploded::Moved { name, label })
                    })
                    .collect();
                let none = ExplodedViews::default();
                let inside = d
                    .assembly
                    .as_ref()
                    .and_then(|v| v.linked.get(&c.part.key()))
                    .map_or(&none, |l| &l.exploded);
                let turn = c.placement.rotation();
                (
                    d.exploded.come_back(&c.name, inside, &names, turn),
                    BTreeMap::new(),
                )
            }
        };
        (now != d.exploded).then_some((now, sections))
    }

    /// Holds `now` until the assembly it is of has come (`sub_done`), as the
    /// app's step the engine keeps in the same undo step.
    fn stage_exploded(&mut self, now: ExplodedViews) -> Option<u64> {
        let number = self.next_library_step;
        let d = self.active_mut()?;
        let step = crate::part_state::AppStep::Exploded(
            Box::new(d.exploded.clone()),
            Box::new(now.clone()),
        );
        d.assembly.as_mut()?.exploded_next = Some(now);
        self.next_library_step += 1;
        self.library_steps.insert(number, step);
        Some(number)
    }

    /// The plan asked for is here.
    pub(crate) fn sub_planned(&mut self, doc: DocId, asked: u64, plan: Result<Plan, Text>) {
        let Some(t) = self
            .doc_mut(doc)
            .and_then(|d| d.assembly.as_mut())
            .and_then(|v| v.sub.as_mut())
            .filter(|t| t.asked == asked)
        else {
            return;
        };
        match plan {
            Ok(p) => t.plan = Some(p),
            Err(why) => {
                t.plan = None;
                t.error = Some(why);
            }
        }
    }

    /// Says what OK did, where the assembly after it has come.
    pub(crate) fn sub_done(&mut self, doc: DocId) {
        if let Some(d) = self.doc_mut(doc)
            && let Some(now) = d.assembly.as_mut().and_then(|v| v.exploded_next.take())
        {
            d.exploded = now;
            self.refresh_linked_all();
        }
        let Some((which, name, n)) = self
            .doc_mut(doc)
            .and_then(|d| d.assembly.as_mut())
            .and_then(|v| v.regrouped.take())
        else {
            return;
        };
        match which {
            Which::Make => {
                self.toast(
                    true,
                    words::made(n, &name),
                    Some(words::IT_IS_SAVED_IN_THE_ASSEMBLY.into()),
                    None,
                );
            }
            Which::Dissolve => self.toast(true, words::dissolved(n, &name), None, None),
        }
    }

    /// The assemblies open that use the file of what is dissolved, but the one
    /// it is dissolved in.
    pub fn others_using(&self, d: &OpenDocument, component: &ObjectName) -> Vec<String> {
        let Some(c) = d
            .state
            .assembly
            .as_ref()
            .and_then(|a| a.component(component))
        else {
            return vec![];
        };
        self.documents
            .iter()
            .filter(|o| o.id != d.id)
            .filter(|o| {
                o.state
                    .assembly
                    .iter()
                    .flat_map(|a| &a.components)
                    .any(|x| x.part.shared_key() == c.part.shared_key())
            })
            .map(|o| o.state.label.clone())
            .collect()
    }

    /// Fixed inside's list: the components chosen, the one fixed ticked.
    pub fn open_sub_fixed_menu(&mut self, at: (f32, f32)) {
        use crate::menus::{MenuItem, OpenMenu};
        let (Some(t), Some(a)) = (
            self.sub_tool(),
            self.active_assembly()
                .and_then(|d| d.state.assembly.as_ref()),
        ) else {
            return;
        };
        let now = t.make_plan().and_then(|p| p.fixed.clone());
        let entries: Vec<_> = t
            .lit()
            .iter()
            .filter_map(|n| a.component(n))
            .filter(|c| c.pattern.is_none())
            .map(|c| {
                let mut item = MenuItem::new(
                    c.display_name(),
                    "part",
                    "assembly.sub_fixed",
                    json!({ "component": c.name.as_str() }),
                )
                .no_keys();
                item.icon = None;
                item.checked = now.as_ref() == Some(&c.name);
                item.into()
            })
            .collect();
        self.menu = (!entries.is_empty()).then(|| OpenMenu::new(at, entries));
    }
}

fn make_params(doc: DocId, t: &SubTool) -> pa::MakeSubParams {
    pa::MakeSubParams {
        doc,
        components: t.components.clone(),
        name: t.name.clone(),
        fixed: t.fixed.clone(),
        data: BTreeMap::new(),
        library_step: None,
    }
}
