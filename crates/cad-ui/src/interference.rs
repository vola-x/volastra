//! Interference Analysis: which of a part's solid bodies, or
//! of an assembly's components, overlap, and with a distance which touch or
//! come that close. State, commands and what the view shows of it, GPUI-free;
//! the panel is `interference_panel.rs`. Nothing here is a feature, an undo
//! step or a change to the document.
//!
//! - **What is compared**: every solid body, or every component at the
//!   assembly's top level that is not left out of the configuration showing.
//!   A sub-assembly is one component, and nothing inside a component is
//!   compared with the rest of it. Hidden ones are compared too, and drawn
//!   while the panel is open, whatever Hide and Show say: those are untouched,
//!   and what was hidden is hidden again once it closes.
//! - **The run** is asked of the engine a page at a time, each a second or so,
//!   so nothing waits long behind it. `from` counts pairs of the model as it
//!   was, so a change ends the run; the list is then marked out of date, and
//!   never run again by itself.
//! - **A pair chosen** shows in two colours, what the two share in red, the
//!   rest see-through. The engine works out what they share again for that one
//!   pair, so a list of thousands carries no meshes.

use crate::app_state::{AppState, KernelReply, Mode, OpenDocument, block, human_text};
use crate::busy::Task;
use crate::evaluate::{EvalPanel, EvalReply, read_value};
use crate::part_state::PartField;
use cad_core::document::BodyKind;
use cad_core::ids::{DocId, ElementKind, ElementName, ObjectName};
use cad_core::units::{Quantity, Units};
use cad_protocol::attachments::TessellatedShape;
use cad_protocol::evaluate::{
    self as pe, InterferenceMeshParams, InterferencesParams, InterferencesResult, Overlap,
};
use cad_render::PickId;
use cad_render::scene::{Highlight, MeshData};
use cad_sketch::tools::FieldKind;
use cad_theme::Theme;
use cad_words::ui::interference as words;
use glam::DVec3;
use serde_json::Value;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The most a zoom to an overlap shows round it, in times the overlap's own
/// size: further out, the red is too small to find.
const MOST_ROUND: f64 = 5.5;

/// The names of what is drawn for the pair chosen, in the document's scene.
pub const PREFIX: &str = "interference:";

/// Two bodies by name, or two components.
pub type Pair = (ObjectName, ObjectName);

/// Two that overlap, touch, come near or could not be compared. One row of the
/// list, however many of their bodies do.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub pair: Pair,
    /// As the tree named them when they were compared.
    pub labels: (String, String),
    pub overlap: Option<Overlap>,
    /// How far apart, where they do not overlap; 0, they touch.
    pub distance: Option<f64>,
    pub problem: Option<cad_words::Text>,
}

impl Found {
    /// Where it goes in the list: overlaps, the biggest first, then what comes
    /// near, the nearest first, then what could not be compared.
    pub(crate) fn order(&self) -> (u8, f64) {
        match (&self.overlap, self.distance) {
            (Some(o), _) => (0, -o.volume),
            (None, Some(d)) => (1, d),
            (None, None) => (2, 0.0),
        }
    }

    /// What its row says on the right.
    pub fn value(&self, units: Units) -> String {
        match (&self.overlap, self.distance) {
            (Some(o), _) => units.show_any_size(o.volume, Quantity::Volume).to_string(),
            (None, Some(0.0)) => words::TOUCHING.text().into(),
            (None, Some(d)) => units.show(d, Quantity::Length).to_string(),
            (None, None) => words::NOT_COMPARED.text().into(),
        }
    }

    /// What the status bar says of it, chosen.
    fn said(&self, units: Units) -> String {
        let (a, b) = &self.labels;
        match (&self.overlap, self.distance) {
            (Some(o), _) => words::a_and_b_overlap_by_volume(
                &a,
                &b,
                units.show_any_size(o.volume, Quantity::Volume),
            )
            .to_string(),
            (None, Some(0.0)) => words::a_and_b_touch(&a, &b).to_string(),
            (None, Some(d)) => {
                words::a_and_b_are_show_apart(&a, &b, units.show(d, Quantity::Length)).to_string()
            }
            (None, None) => words::a_and_b_compared(
                &a,
                &b,
                self.problem
                    .clone()
                    .unwrap_or_else(|| words::NOT_COMPARED.into()),
            )
            .to_string(),
        }
    }
}

/// What the panel holds. Not saved, not undone, and begun anew each time it
/// opens, but for how near counts.
#[derive(Clone, Debug, Default)]
pub struct Interference {
    /// Which run an answer is awaited of: an answer of another is dropped.
    run: u64,
    pub running: bool,
    /// Stopped before all were compared.
    pub stopped: bool,
    pub done: u32,
    pub pairs: u32,
    pub found: Vec<Found>,
    /// How many bodies or components there are to compare.
    pub compared: u32,
    pub surfaces: usize,
    pub missing: Vec<String>,
    pub error: Option<cad_words::Text>,
    /// The model changed since it was run.
    pub stale: bool,
    /// The model as it was when the run began.
    of: Option<u64>,
    began: Option<Instant>,
    pub took: Duration,
    /// What is compared, where not everything: a part's bodies by lasting id,
    /// an assembly's components by name. One is compared with every other,
    /// several with one another.
    pub only: Vec<ObjectName>,
    /// How close counts too, mm.
    pub near: Option<f64>,
    pub chosen: Option<Pair>,
    /// The row of the box pointed at.
    pub hover: Option<ObjectName>,
    /// What the pair chosen shares, once the engine has answered.
    shared: Option<(Pair, Arc<TessellatedShape>)>,
    /// Why it has nothing to draw, where it failed.
    pub undrawn: Option<(Pair, cad_words::Text)>,
    /// What the scene was given, to give it again only when it changes.
    drawn: Option<Drawn>,
}

#[derive(Clone, Debug, PartialEq)]
struct Drawn {
    pair: Pair,
    source: u64,
    shared: bool,
}

impl Interference {
    /// Whether `who` is among what is compared.
    fn compares(&self, who: &ObjectName) -> bool {
        self.only.len() < 2 || self.only.contains(who)
    }

    /// A page of answers: one row for each two, whichever of their bodies the
    /// page was about.
    fn take(&mut self, page: &[pe::Interference], label: impl Fn(&ObjectName) -> String) {
        let mut at: std::collections::HashMap<Pair, usize> = self
            .found
            .iter()
            .enumerate()
            .map(|(i, f)| (f.pair.clone(), i))
            .collect();
        for c in page {
            let pair = (c.a.clone(), c.b.clone());
            let other = (c.b.clone(), c.a.clone());
            let i = match at.get(&pair).or_else(|| at.get(&other)) {
                Some(&i) => i,
                None => {
                    self.found.push(Found {
                        pair: pair.clone(),
                        labels: (label(&c.a), label(&c.b)),
                        overlap: None,
                        distance: None,
                        problem: None,
                    });
                    at.insert(pair, self.found.len() - 1);
                    self.found.len() - 1
                }
            };
            let f = &mut self.found[i];
            if let Some(o) = &c.overlap {
                f.overlap = Some(match f.overlap.take() {
                    None => o.clone(),
                    Some(was) => Overlap {
                        volume: was.volume + o.volume,
                        low: std::array::from_fn(|k| was.low[k].min(o.low[k])),
                        high: std::array::from_fn(|k| was.high[k].max(o.high[k])),
                    },
                });
            }
            if let Some(d) = c.distance {
                f.distance = Some(f.distance.map_or(d, |was| was.min(d)));
            }
            if c.problem.is_some() {
                f.problem.clone_from(&c.problem);
            }
        }
        self.found.sort_by(|a, b| {
            let (x, y) = (a.order(), b.order());
            x.0.cmp(&y.0).then(x.1.total_cmp(&y.1))
        });
    }

    /// Whether it has been run.
    pub fn began(&self) -> bool {
        self.began.is_some()
    }

    pub fn chosen_row(&self) -> Option<&Found> {
        let pair = self.chosen.as_ref()?;
        self.found.iter().find(|f| &f.pair == pair)
    }
}

/// Whether the analysis has the view: its panel open, with nothing over it
/// that takes the clicks (a tool, a sketch, a mate, a component going in).
pub fn active(d: &OpenDocument) -> bool {
    d.evaluate.panel == Some(EvalPanel::Interference)
        && d.feature_tool.is_none()
        && matches!(d.mode, Mode::Model)
        && d.assembly
            .as_ref()
            .is_none_or(|v| v.mate.is_none() && v.pattern.is_none() && v.placing.is_none())
}

/// Whether a part's body hidden in the Outliner is drawn all the same.
pub fn shows_body(d: &OpenDocument, body: &cad_core::document::Body) -> bool {
    active(d) && body.kind == BodyKind::Solid && d.evaluate.interference.compares(&body.id)
}

/// Whether a component is drawn whatever Hide, Isolate and the display state
/// say, and everything inside it.
pub fn shows_component(d: &OpenDocument, name: &ObjectName) -> bool {
    active(d) && d.evaluate.interference.compares(name)
}

/// What a body or a component is called.
fn called(d: &OpenDocument, name: &ObjectName) -> String {
    if let Some(a) = &d.state.assembly {
        return a
            .component(name)
            .map_or_else(|| name.to_string(), |c| c.display_name());
    }
    d.body_by_name(name)
        .or_else(|| d.body_by_id(name))
        .map_or_else(|| name.to_string(), |b| b.label.clone())
}

/// What a row of the Bodies box is called.
pub fn only_label(d: &OpenDocument, name: &ObjectName) -> String {
    called(d, name)
}

/// The model as it is, for telling that it changed: a part's mesh, an
/// assembly's components and where they are (to a ten-millionth of a
/// millimetre: solving one again moves nothing).
fn signature(d: &OpenDocument) -> u64 {
    const K: u64 = 0x517c_c1b7_2722_0a95;
    let mut h = 0u64;
    let mut put = |x: u64| h = (h.rotate_left(5) ^ x).wrapping_mul(K);
    let text = |s: &str, put: &mut dyn FnMut(u64)| {
        s.bytes().for_each(|b| put(u64::from(b)));
        put(u64::MAX);
    };
    if let Some(a) = &d.state.assembly {
        for c in a.components.iter().filter(|c| !c.out()) {
            text(c.name.as_str(), &mut put);
            let key = crate::assembly_edit::mesh_key(c);
            text(&key, &mut put);
            put(u64::from(c.part.missing));
            let made = d.assembly.as_ref().and_then(|v| v.generation.get(&key));
            put(made.copied().unwrap_or(0));
            for x in c.placement.matrix().to_cols_array() {
                put((x * 1e7).round() as i64 as u64);
            }
        }
    } else if let Some(shape) = part_object(d).and_then(|n| d.scene.source(&n)) {
        for b in &shape.result.bodies {
            put(u64::from(b.faces));
        }
        for p in &shape.positions {
            put(u64::from(p[0].to_bits()) << 32 | u64::from(p[1].to_bits()));
            put(u64::from(p[2].to_bits()));
        }
    }
    h
}

/// The part's own object in its scene: the one its bodies' faces are of.
fn part_object(d: &OpenDocument) -> Option<ObjectName> {
    let body = d.bodies().first()?;
    let o = d.scene.objects.iter().find(|o| {
        !o.name.as_str().starts_with(PREFIX)
            && d.scene.source(&o.name).is_some_and(|s| {
                s.result
                    .bodies
                    .iter()
                    .any(|b| b.body.as_ref() == Some(&body.name))
            })
    })?;
    Some(o.name.clone())
}

/// The encoded pick ids of the faces of a body (by its lasting id or its name)
/// or a component: its whole, to light.
fn faces(d: &OpenDocument, who: &ObjectName) -> Vec<u32> {
    if d.state.assembly.is_some() {
        return crate::assembly_state::component_faces(d, who);
    }
    let Some(body) = d.body_by_id(who).or_else(|| d.body_by_name(who)) else {
        return vec![];
    };
    let Some(part) = part_object(d) else {
        return vec![];
    };
    let (Some(shape), Some(slot)) = (d.scene.source(&part), d.scene.slot_of(&part)) else {
        return vec![];
    };
    // numbered body after body
    let mut first = 0;
    for b in &shape.result.bodies {
        if b.body.as_ref() == Some(&body.name) {
            return (first + 1..=first + b.faces)
                .map(|n| PickId::element(slot, ElementKind::Face, n).encode())
                .collect();
        }
        first += b.faces;
    }
    vec![]
}

/// What is in the box, lit as a selection is, while no pair is shown.
pub fn lit(d: &OpenDocument) -> Vec<u32> {
    let i = &d.evaluate.interference;
    if i.only.is_empty() || i.chosen.is_some() || !active(d) {
        return vec![];
    }
    i.only.iter().flat_map(|x| faces(d, x)).collect()
}

/// What a click under the pointer takes whole, or the row of the box pointed
/// at: lit as a hover is.
pub fn hovered(d: &OpenDocument) -> Vec<u32> {
    if !active(d) {
        return vec![];
    }
    if let Some(who) = &d.evaluate.interference.hover {
        return faces(d, who);
    }
    let Some((object, element)) = &d.hover_element else {
        return vec![];
    };
    if d.state.assembly.is_some() {
        return faces(d, object);
    }
    match d.body_of_element(object, element) {
        Some(body) => faces(d, &body),
        None => vec![],
    }
}

/// What the status bar says while the panel is open.
pub fn hint(d: &OpenDocument) -> String {
    let i = &d.evaluate.interference;
    if let Some(f) = i.chosen_row() {
        let said = f.said(d.units);
        return match f.overlap {
            Some(_) => words::said_double_click_its_row_to(&said).to_string(),
            None => said,
        };
    }
    let assembly = if d.state.assembly.is_some() {
        "yes"
    } else {
        "no"
    };
    words::interference_analysis_click_a_row_to(assembly).to_string()
}

impl AppState {
    /// The panel's commands, and the clicks in the view while it takes them;
    /// none for anything else.
    pub(crate) fn interference_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        Some(match id {
            "evaluate.interference" => self.interference_open(),
            "evaluate.interference_run" => {
                self.interference_run();
                Ok(())
            }
            "evaluate.interference_stop" => {
                let i = &mut self.active_mut()?.evaluate.interference;
                i.run += 1;
                i.stopped = i.running;
                i.running = false;
                Ok(())
            }
            "evaluate.interference_select" => self.interference_select(args),
            "evaluate.interference_zoom" => self.interference_zoom(args),
            "evaluate.interference_pick" => {
                let Some(who) = args.get("who").and_then(Value::as_str) else {
                    return Some(Err(words::WHICH_ONE.into()));
                };
                self.interference_pick(vec![ObjectName::from(who)]);
                Ok(())
            }
            "evaluate.interference_near" => {
                let d = self.active_mut()?;
                let text = d
                    .evaluate
                    .interference
                    .near
                    .map_or_else(String::new, |n| d.units.field(n, Quantity::Length));
                d.begin_typing(PartField::InterferenceNear, text);
                Ok(())
            }
            "evaluate.interference_near_clear" => {
                self.active_mut()?.evaluate.interference.near = None;
                self.interference_run();
                Ok(())
            }
            // a body or a component clicked goes in the box, or out of it
            "selection.set" | "selection.body" if self.active().is_some_and(active) => {
                let who = self.interference_clicked(args);
                self.interference_pick(who);
                Ok(())
            }
            _ => return None,
        })
    }

    fn interference_open(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_OR_AN_ASSEMBLY))?;
        if d.evaluate.panel == Some(EvalPanel::Interference) {
            self.active_mut().expect("just seen").evaluate.panel = None;
            return Ok(());
        }
        if d.state.part.is_none() && d.state.assembly.is_none() {
            return Err(words::NOTHING_HERE_HAS_BODIES_TO_COMPARE.into());
        }
        // a mate or a component going in holds a step open
        if d.assembly
            .as_ref()
            .is_some_and(|v| v.mate.is_some() || v.pattern.is_some() || v.placing.is_some())
        {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        // what is selected first is what is compared
        let only: Vec<ObjectName> = match d.state.assembly.is_some() {
            true => crate::assembly_state::selected_components(d),
            false => d
                .selected_whole_bodies()
                .iter()
                .filter(|b| b.kind == BodyKind::Solid)
                .map(|b| b.id.clone())
                .collect(),
        };
        let d = self.active_mut().expect("just seen");
        let i = &d.evaluate.interference;
        d.evaluate.interference = Interference {
            run: i.run + 1,
            near: i.near,
            only,
            ..Interference::default()
        };
        d.evaluate.panel = Some(EvalPanel::Interference);
        d.evaluate.error = None;
        // one floating panel at a time: the material's closes
        d.pane.look_selected = None;
        d.selection.clear();
        self.interference_run();
        Ok(())
    }

    /// Everything compared from the first pair.
    pub(crate) fn interference_run(&mut self) {
        let Some(d) = self.active_mut() else {
            return;
        };
        let of = signature(d);
        // what the box has and the model no longer does is left out of it
        let here: Vec<ObjectName> = match &d.state.assembly {
            Some(a) => a.components.iter().map(|c| c.name.clone()).collect(),
            None => d.bodies().iter().map(|b| b.id.clone()).collect(),
        };
        let i = &mut d.evaluate.interference;
        i.only.retain(|x| here.contains(x));
        *i = Interference {
            run: i.run + 1,
            near: i.near,
            only: std::mem::take(&mut i.only),
            running: true,
            of: Some(of),
            began: Some(Instant::now()),
            drawn: i.drawn.take(),
            ..Interference::default()
        };
        let doc = d.id;
        self.interference_ask(doc, 0);
    }

    /// The pairs from `from` on, as many as the engine compares in a second or
    /// so. Its panel says how far it is meanwhile.
    fn interference_ask(&mut self, doc: DocId, from: u32) {
        let Some(d) = self.doc(doc) else {
            return;
        };
        let i = &d.evaluate.interference;
        let (run, bodies, near) = (i.run, i.only.clone(), i.near);
        self.worker.submit_as(Task::Background, move |k| {
            let result = block(k.part_interferences(InterferencesParams {
                doc,
                bodies,
                near,
                from,
            }))
            .map_err(|e| human_text(&e));
            KernelReply::Evaluate {
                doc,
                reply: EvalReply::Interference { run, result },
            }
        });
    }

    /// A page of answers came.
    pub(crate) fn interference_page(
        &mut self,
        doc: DocId,
        run: u64,
        result: Result<InterferencesResult, cad_words::Text>,
    ) {
        let Some(d) = self.documents.iter_mut().find(|d| d.id == doc) else {
            return;
        };
        if d.evaluate.interference.run != run || !d.evaluate.interference.running {
            return;
        }
        // the panel closed, or a tool runs over it
        if !active(d) {
            d.evaluate.interference.running = false;
            d.evaluate.interference.stopped = true;
            return;
        }
        // the pairs asked for next would be another model's
        let now = signature(d);
        if d.evaluate.interference.of != Some(now) {
            self.interference_out_of_date(doc);
            return;
        }
        let r = match result {
            Ok(r) => r,
            Err(why) => {
                let i = &mut d.evaluate.interference;
                i.running = false;
                i.error = Some(why);
                return;
            }
        };
        let labels: std::collections::HashMap<ObjectName, String> = r
            .interferences
            .iter()
            .flat_map(|c| [&c.a, &c.b])
            .map(|n| (n.clone(), called(d, n)))
            .collect();
        let i = &mut d.evaluate.interference;
        i.take(&r.interferences, |n| {
            labels.get(n).cloned().unwrap_or_else(|| n.to_string())
        });
        i.pairs = r.pairs;
        i.compared = r.compared;
        i.surfaces = r.surfaces.len();
        i.missing = r.missing;
        i.done = r.next.unwrap_or(r.pairs);
        i.took = i.began.map_or(Duration::ZERO, |b| b.elapsed());
        match r.next {
            Some(next) => self.interference_ask(doc, next),
            None => i.running = false,
        }
    }

    /// The model is not the one that was compared: the list stays, marked, and
    /// is run again only when asked.
    fn interference_out_of_date(&mut self, doc: DocId) {
        let Some(d) = self.documents.iter_mut().find(|d| d.id == doc) else {
            return;
        };
        d.evaluate.interference.out_of_date();
    }

    /// The model changed: whether what the panel lists is of it.
    pub(crate) fn interference_model_changed(&mut self, doc: DocId) {
        let Some(d) = self.documents.iter_mut().find(|d| d.id == doc) else {
            return;
        };
        check(d);
    }

    /// A row clicked: its pair shown, or no longer.
    fn interference_select(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let name = |key: &str| args.get(key).and_then(Value::as_str).map(ObjectName::from);
        let (Some(a), Some(b)) = (name("a"), name("b")) else {
            return Err(words::WHICH_TWO.into());
        };
        let pair = (a, b);
        let linear = self.view_mesh().linear;
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_OR_AN_ASSEMBLY))?;
        let doc = d.id;
        let i = &mut d.evaluate.interference;
        if i.chosen.as_ref() == Some(&pair) {
            i.chosen = None;
            return Ok(());
        }
        let overlaps = i
            .found
            .iter()
            .any(|f| f.pair == pair && f.overlap.is_some());
        i.chosen = Some(pair.clone());
        if !overlaps || i.shared.as_ref().is_some_and(|(p, _)| *p == pair) {
            return Ok(());
        }
        i.shared = None;
        i.undrawn = None;
        self.worker.submit_as(Task::Background, move |k| {
            let params = InterferenceMeshParams {
                doc,
                a: pair.0.clone(),
                b: pair.1.clone(),
                linear_deflection: linear,
            };
            let mesh = block(k.part_interference_mesh(params))
                .map(Arc::new)
                .map_err(|e| human_text(&e));
            KernelReply::Evaluate {
                doc,
                reply: EvalReply::InterferenceMesh { pair, mesh },
            }
        });
        Ok(())
    }

    /// A row double-clicked: its pair shown, the view on what they share with
    /// something of them round it.
    fn interference_zoom(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let name = |key: &str| args.get(key).and_then(Value::as_str).map(ObjectName::from);
        let (Some(a), Some(b)) = (name("a"), name("b")) else {
            return Err(words::WHICH_TWO.into());
        };
        let pair = (a, b);
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_OR_AN_ASSEMBLY))?;
        let i = &d.evaluate.interference;
        let chosen = i.chosen.as_ref() == Some(&pair);
        let overlap = i.found.iter().find(|f| f.pair == pair);
        if let Some(o) = overlap.and_then(|f| f.overlap.clone()) {
            let (low, high) = (DVec3::from(o.low), DVec3::from(o.high));
            let round = DVec3::splat(room_round(d, &pair, (high - low).length().max(1e-3)));
            let mut to = d.camera_next();
            to.fit(low - round, high + round);
            d.animate_to(to, crate::app_state::SNAP_DURATION, crate::clock::now());
        }
        match chosen {
            true => Ok(()),
            false => self.interference_select(args),
        }
    }

    /// What the pair chosen shares came.
    pub(crate) fn interference_mesh(
        &mut self,
        doc: DocId,
        pair: Pair,
        mesh: Result<Arc<TessellatedShape>, cad_words::Text>,
    ) {
        let Some(d) = self.documents.iter_mut().find(|d| d.id == doc) else {
            return;
        };
        let i = &mut d.evaluate.interference;
        if i.chosen.as_ref() != Some(&pair) {
            return;
        }
        match mesh {
            Ok(m) => i.shared = Some((pair, m)),
            Err(why) => i.undrawn = Some((pair, why)),
        }
    }

    /// The bodies (by lasting id) or components a click is on.
    fn interference_clicked(&self, args: &Value) -> Vec<ObjectName> {
        let Some(d) = self.active() else {
            return vec![];
        };
        let of = |x: &Value| -> Option<ObjectName> {
            let text = |key: &str| x.get(key).and_then(Value::as_str);
            if let Some(a) = &d.state.assembly {
                let name = ObjectName::from(text("object")?);
                return a.component(&name).map(|c| c.name.clone());
            }
            let body = match text("body") {
                Some(name) => d.body_by_name(&ObjectName::from(name))?,
                None => {
                    let element = ElementName(text("element")?.to_owned());
                    let name = d.body_of_element(&ObjectName::from(text("object")?), &element)?;
                    d.body_by_name(&name)?
                }
            };
            (body.kind == BodyKind::Solid).then(|| body.id.clone())
        };
        match args.get("items").and_then(Value::as_array) {
            Some(items) => items.iter().filter_map(of).collect(),
            None => of(args).into_iter().collect(),
        }
    }

    /// Into the box, or out of it, and compared anew.
    fn interference_pick(&mut self, who: Vec<ObjectName>) {
        if who.is_empty() {
            return;
        }
        let Some(d) = self.active_mut() else {
            return;
        };
        let only = &mut d.evaluate.interference.only;
        for w in who {
            match only.iter().position(|x| *x == w) {
                Some(i) => {
                    only.remove(i);
                }
                None => only.push(w),
            }
        }
        self.interference_run();
    }

    /// How near counts, typed: nothing, and only what overlaps.
    pub(crate) fn type_interference_near(&mut self, text: &str) -> Result<(), cad_words::Text> {
        let text = text.trim();
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_A_PART_OR_AN_ASSEMBLY))?;
        let near = match text.is_empty() {
            true => None,
            false => Some(read_value(d, text, FieldKind::Length)?),
        };
        if near.is_some_and(|n| n < 0.0) {
            return Err(cad_words::Text::from(words::A_DISTANCE_MUST_BE_ZERO_OR));
        }
        let d = self.active_mut().expect("just seen");
        if d.evaluate.interference.near == near {
            return Ok(());
        }
        d.evaluate.interference.near = near;
        self.interference_run();
        Ok(())
    }
}

impl Interference {
    fn out_of_date(&mut self) {
        self.run += 1;
        self.running = false;
        self.stale = true;
        // where they were is not where they are
        self.chosen = None;
        self.shared = None;
    }
}

/// Marks the list out of date where the model is not the one compared.
fn check(d: &mut OpenDocument) {
    let i = &d.evaluate.interference;
    if d.evaluate.panel != Some(EvalPanel::Interference) || i.stale || i.of.is_none() {
        return;
    }
    let now = signature(d);
    let i = &mut d.evaluate.interference;
    if i.of != Some(now) {
        i.out_of_date();
    }
}

/// What the analysis shows brought into the scene for this frame: the pair
/// chosen in two colours, what it shares, the rest see-through.
pub fn sync_scene(d: &mut OpenDocument, theme: &Theme) {
    // an assembly's components move with no word to it; a part's says so
    // (`interference_model_changed`), its mesh too much to look at each frame
    if d.state.assembly.is_some() {
        check(d);
    }
    let on = active(d);
    let pair = d.evaluate.interference.chosen.clone().filter(|_| on);
    let Some(pair) = pair else {
        if d.evaluate.interference.drawn.take().is_some() {
            undo(d);
        }
        return;
    };
    let mark = &theme.cad.interference;
    if d.state.assembly.is_some() {
        for o in &mut d.scene.objects {
            // the assembly around one edited in context is drawn faint as it is
            if o.name.as_str().starts_with(PREFIX)
                || o.name
                    .as_str()
                    .starts_with(cad_render::scene::CONTEXT_PREFIX)
            {
                continue;
            }
            let side = [&pair.0, &pair.1].iter().position(|n| **n == o.name);
            o.color = side.map(|s| mark[s]);
            o.painted = side.is_some();
            o.highlight = match side {
                Some(_) => Highlight::Preview,
                None => Highlight::Aside,
            };
        }
    }
    let part = part_object(d);
    let source = part.as_ref().map_or(0, |p| d.scene.source_version(p));
    let shared = d
        .evaluate
        .interference
        .shared
        .clone()
        .filter(|(p, _)| *p == pair);
    let want = Drawn {
        pair: pair.clone(),
        source,
        shared: shared.is_some(),
    };
    if let Some(o) = part.as_ref().and_then(|p| d.scene.get_mut(p)) {
        o.highlight = Highlight::Aside;
    }
    let whole = |d: &OpenDocument| {
        let n = d
            .scene
            .objects
            .iter()
            .filter(|o| o.name.as_str().starts_with(PREFIX))
            .count();
        n == usize::from(shared.is_some()) + if part.is_some() { 2 } else { 0 }
    };
    if d.evaluate.interference.drawn.as_ref() == Some(&want) && whole(d) {
        return;
    }
    drop_objects(d);
    let shape = part.as_ref().and_then(|p| d.scene.source_shared(p));
    if let Some(shape) = shape {
        for (k, body) in [&pair.0, &pair.1].into_iter().enumerate() {
            let mut mesh = MeshData::body_only(&shape, body);
            // in its own colour, whatever the body is made of
            mesh.group_bodies.clear();
            let name = ObjectName(format!("{PREFIX}{k}"));
            let o = d.scene.upsert_mesh(&name, mesh);
            o.highlight = Highlight::Preview;
            o.color = Some(mark[k]);
        }
    }
    if let Some((_, mesh)) = &shared {
        let name = ObjectName(format!("{PREFIX}shared"));
        let o = d.scene.upsert(&name, mesh);
        // drawn through the two it is inside of, and nothing to pick
        o.highlight = Highlight::Removed;
        o.color = Some(theme.ui.error);
        crate::app_state::picks_nothing(o);
    }
    d.evaluate.interference.drawn = Some(want);
}

fn drop_objects(d: &mut OpenDocument) {
    let gone: Vec<ObjectName> = d
        .scene
        .objects
        .iter()
        .filter(|o| o.name.as_str().starts_with(PREFIX))
        .map(|o| o.name.clone())
        .collect();
    for name in gone {
        d.scene.remove(&name);
    }
}

/// The scene as it is with no analysis (an assembly's components say how they
/// are lit each frame, but not their colour).
fn undo(d: &mut OpenDocument) {
    drop_objects(d);
    if d.state.assembly.is_some() {
        for o in &mut d.scene.objects {
            o.color = None;
            o.painted = false;
        }
    } else if let Some(o) = part_object(d).and_then(|p| d.scene.get_mut(&p)) {
        o.highlight = Highlight::None;
    }
}

/// How much of the model to show round what `pair` shares, itself `size`
/// across: enough of the smaller of the two to know it by, and never so much
/// that the overlap is lost in it.
fn room_round(d: &OpenDocument, pair: &Pair, size: f64) -> f64 {
    let across = |who: &ObjectName| -> Option<f64> {
        let [low, high] = match part_object(d).and_then(|p| d.scene.source_shared(&p)) {
            Some(shape) => MeshData::body_only(&shape, who).bbox,
            None => d.scene.get(who)?.mesh.bbox,
        };
        Some((DVec3::from(high.map(f64::from)) - DVec3::from(low.map(f64::from))).length())
    };
    let smaller = [&pair.0, &pair.1]
        .into_iter()
        .filter_map(across)
        .fold(f64::INFINITY, f64::min);
    (smaller * 0.5).clamp(size, size * MOST_ROUND)
}

/// `picture`, of `d`'s scene, with nothing of the analysis in it: a thumbnail, or
/// a script's picture, drawn while a pair is shown.
pub fn leave_out(d: &OpenDocument, picture: &mut cad_render::scene::Scene) {
    if d.evaluate.interference.drawn.is_none() {
        return;
    }
    picture
        .objects
        .retain(|o| !o.name.as_str().starts_with(PREFIX));
    for o in &mut picture.objects {
        o.highlight = Highlight::None;
        o.color = None;
        o.painted = false;
    }
}
