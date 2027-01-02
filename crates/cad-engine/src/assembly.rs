//! Assemblies in the engine (`assembly.*`): components and mates are
//! objects of the document model (undo, the journal, variables and files
//! take them as they are), what a component shows is its part's published
//! result (`published`), and where components go is the app's own solver
//! (`cad_core::assembly`, decision 6), run here on every change that can
//! move them.
//!
//! A mate holds its elements by lasting id and geometry: each new result of a
//! part finds them again (`refind`), so `Face6` is only what the side reads
//! as now, and a mate whose element is truly gone says so, never taking
//! another by its number.
//!
//! A component may be an assembly. It is rigid: it
//! solves on its own, and what uses it holds its bodies as they then sit
//! (`publish`), as if it were a part of many bodies. One closed is read from
//! its file and kept here as a document of its own (`State::subs`, never
//! saved, never a tab), so a change to a part inside it reaches every level.

pub mod flexible;
pub(crate) mod joined;
pub(crate) mod merged;
pub mod own;
pub mod sub;

use crate::doc::{Doc, FINISH_FIRST};
use crate::published::{self, Published, PublishedBody, Unread, kind_of};
use crate::{Answer, Engine, fail, plain, refuse};
use cad_core::assembly::{
    self as asm, Assembly, Component as CoreComponent, ComponentBody,
    ComponentPattern as ComponentPatternView, Constraint, Datum, Definition, Entity, HiddenItem,
    InnerComponent, LinkedBody, LinkedPart, Mate as CoreMate, MateAlign, MateKind, MateRef,
    MateStatus, PartLink, PatternCopy, PatternHow, PatternWay, Placement, is_hidden,
};
use cad_core::document::{
    ConfigurationStatus, DocumentState, FeatureKind, ObjectStatus, ObjectSummary,
};
use cad_core::ids::{DocId, ElementName, ObjectName};
use cad_core::properties::BodyRole;
use cad_features::Feature;
use cad_features::assembly::{
    ANGLE, ARGUMENT, BodyReference, COUNT, COUNT_ACROSS, Component, ComponentPattern, LEAST, MOST,
    MOST_COPIED, Mate, SPACING, SPACING_ACROSS, Side, VALUE,
};
use cad_model::{Model, ObjectId};
use cad_protocol::RpcError;
use cad_protocol::assembly as pa;
use cad_protocol::envelope::ErrorCode;
use cad_protocol::methods::doc as pdoc;
use cad_protocol::methods::feature as pf;
use cad_topo::{Kind, Reference, Verdict, resolve};
use cad_words::engine::assembly as words;
use rayon::prelude::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The assembly's own name: what a mate names for its planes, axes and
/// origin. Never an object's (`free_name` keeps it free, `fresh_name`).
pub const OWN: &str = "Assembly";

/// What inserting an assembly into itself, at any depth, is told.
const INSIDE_ITSELF: cad_words::Msg = words::AN_ASSEMBLY_CANNOT_GO_INSIDE_ITSELF;

/// What an assembly document keeps beside its model: nothing of it is saved
/// or undone, all of it is found again from the model and the parts.
#[derive(Default)]
pub struct State {
    /// Its parts' and sub-assemblies' results, by `PartLink::key`.
    parts: BTreeMap<String, Arc<Published>>,
    /// The sub-assemblies it reads from their files, by `PartLink::key`:
    /// each its own document, solved on its own, here because nothing else
    /// holds it. One open in a tab speaks for itself, and is not here.
    subs: BTreeMap<String, Box<Doc>>,
    /// The keys of the parts not found.
    missing: BTreeSet<String>,
    /// How many times `parts` changed.
    generation: u64,
    /// What each mate's sides read as now, by the mate and which side:
    /// the element, or nothing of it was found.
    found: BTreeMap<(ObjectId, bool), Option<String>>,
    /// Why each component pattern places nothing new.
    pattern_problems: BTreeMap<ObjectId, cad_words::Text>,
    analysis: Analysed,
    /// The document's version and `generation` the above are of.
    seen: Option<(u64, u64)>,
    /// A drag is under way: its constraints, kept from its first step to
    /// its end (nothing they hold changes while it lasts, and finding every
    /// mate's entities again was most of a step's time), and the analysis
    /// stands while the components move.
    drag: Option<Drag>,
    /// What elements of the parts are as mates take them, by the body's
    /// version, the kind and the element: found once, as one stored as a
    /// spline is found from points on it (`recognised`), not at every solve.
    described: std::sync::Mutex<BTreeMap<(String, u8, u32), Option<Entity>>>,
}

struct Drag {
    constraints: Option<Vec<Constraint>>,
    /// The engine opened its undo step, not the app.
    own: bool,
}

/// How defined the assembly is, as the tree says it.
#[derive(Default)]
struct Analysed {
    dof: BTreeMap<ObjectId, u8>,
    over: BTreeSet<ObjectId>,
    status: BTreeMap<ObjectId, MateStatus>,
    definition: Definition,
    /// What each mate with limits is at now: mm, or degrees.
    reads: BTreeMap<ObjectId, f64>,
    /// Something inside a flexible sub-assembly is not where its own mates have
    /// it.
    inside: bool,
    /// Something in it can move against the rest of it, and the component its
    /// flexible uses go by (`cad_core::assembly::Loose`).
    moves: bool,
    base: Option<ObjectName>,
}

impl State {
    fn put(&mut self, key: String, p: Arc<Published>) {
        self.parts.insert(key, p);
        self.generation += 1;
    }
}

fn no_assembly() -> RpcError {
    refuse(words::THE_DOCUMENT_IS_NOT_AN_ASSEMBLY)
}

fn asm_of(e: &Engine, doc: DocId) -> Result<&Doc, RpcError> {
    let d = e.doc(doc)?;
    if d.assembly.is_none() {
        return Err(no_assembly());
    }
    Ok(d)
}

fn state(d: &Doc) -> &State {
    d.assembly.as_ref().expect("an assembly document")
}

fn state_mut(d: &mut Doc) -> &mut State {
    d.assembly.as_mut().expect("an assembly document")
}

fn is_own(name: &ObjectName) -> bool {
    name.as_str() == OWN
}

/// The components and mates in order, with their objects.
fn components(d: &Doc) -> impl Iterator<Item = (ObjectId, &Component)> {
    d.model
        .doc
        .order()
        .iter()
        .filter_map(|id| match d.model.doc.get(*id).map(|o| &o.data) {
            Some(Feature::Component(c)) => Some((*id, c)),
            _ => None,
        })
}

fn mates(d: &Doc) -> impl Iterator<Item = (ObjectId, &Mate)> {
    d.model
        .doc
        .order()
        .iter()
        .filter_map(|id| match d.model.doc.get(*id).map(|o| &o.data) {
            Some(Feature::Mate(m)) => Some((*id, m)),
            _ => None,
        })
}

fn patterns(d: &Doc) -> impl Iterator<Item = (ObjectId, &ComponentPattern)> {
    d.model
        .doc
        .order()
        .iter()
        .filter_map(|id| match d.model.doc.get(*id).map(|o| &o.data) {
            Some(Feature::ComponentPattern(p)) => Some((*id, p)),
            _ => None,
        })
}

fn component_id(d: &Doc, name: &ObjectName) -> Option<ObjectId> {
    let o = d.model.doc.by_name(name.as_str())?;
    matches!(o.data, Feature::Component(_)).then_some(o.id)
}

/// Whether component `id` (`c`) is suppressed: itself, or a
/// pattern's copy whose seed is, which goes with it.
fn is_suppressed(d: &Doc, id: ObjectId, c: &Component) -> bool {
    let own = |id: ObjectId| d.model.doc.get(id).is_some_and(|o| o.suppressed);
    // a pattern's copy goes with its seed, suppressed or left out of the
    // configuration showing
    own(id)
        || c.pattern
            .as_ref()
            .and_then(|p| d.model.doc.by_name(p.seed.as_str()))
            .is_some_and(|seed| seed.suppressed || seed.left_out)
}

fn gone() -> RpcError {
    RpcError::new(
        ErrorCode::ObjectNotFound,
        words::THAT_COMPONENT_IS_NO_LONGER_IN,
    )
}

/// A side as the protocol reads it now: its element as last found.
fn mate_ref(d: &Doc, id: ObjectId, second: bool, side: &Side) -> MateRef {
    let element = state(d)
        .found
        .get(&(id, second))
        .cloned()
        .flatten()
        .unwrap_or_else(|| side.element.clone());
    MateRef {
        component: side.component.clone(),
        element: ElementName(element),
        datum: side.datum,
    }
}

/// The assembly as the protocol says it, its `dof`, `over`, statuses and
/// definition as last worked out.
pub fn view(d: &Doc) -> Assembly {
    let st = state(d);
    let comps: Vec<CoreComponent> = components(d)
        .map(|(id, c)| {
            let o = d.model.doc.get(id).expect("listed");
            let mut part = c.part.clone();
            part.missing = st.missing.contains(&part.key());
            part.inside = crate::inside::is_own(d, part.path.as_deref());
            let held = st.parts.get(&part.key());
            let sub = held.and_then(|p| p.inner.clone());
            // one body of its part: that body alone, the
            // others left out of its mesh as hidden ones are
            let own_bodies = match &c.body {
                Some(_) => vec![],
                None => held.map(|p| own_bodies(p)).unwrap_or_default(),
            };
            let hidden = shown_hidden(c, held.map(|p| &**p));
            let hidden_bodies = held
                .filter(|_| !hidden.is_empty())
                .map(|p| hidden_in_mesh(p, &hidden))
                .unwrap_or_default();
            let missing_body = missing_body(c, held.map(|p| &**p));
            CoreComponent {
                name: ObjectName(o.name.clone()),
                label: o.label.clone(),
                instance: c.instance,
                part,
                placement: c.placement,
                // a pattern's copy goes where it puts it: nothing solves it
                fixed: c.fixed || c.pattern.is_some(),
                visible: o.visible,
                dof: st.analysis.dof.get(&id).copied().unwrap_or(0),
                over: st.analysis.over.contains(&id),
                sub,
                own_bodies,
                hidden: c.hidden.clone(),
                hidden_bodies,
                left_out: o.left_out,
                suppressed: is_suppressed(d, id, c),
                mesh: c.mesh,
                missing_configuration: missing_configuration(d, st, c),
                pattern: c.pattern.clone(),
                body: c.body.clone(),
                missing_body,
                piece: piece(c, held.map(|p| &**p)),
                argument_expressions: argument_expressions(o),
                arguments_elsewhere: arguments_elsewhere(d, st, id, c),
                uses_elsewhere: uses_elsewhere(d, id, c),
            }
        })
        .collect();
    // a mate left out of the configuration showing, or one of a component
    // left out of it, waits as a suppressed one does
    let out_here = |side: &Side| comps.iter().any(|c| c.left_out && c.name == side.component);
    // one of a suppressed component waits as a suppressed one does, its own
    // flag kept for Unsuppress
    let off = |side: &Side| {
        comps
            .iter()
            .any(|c| c.suppressed && c.name == side.component)
    };
    let mate_list = mates(d)
        .map(|(id, m)| {
            let o = d.model.doc.get(id).expect("listed");
            let left_out = o.left_out || out_here(&m.first) || out_here(&m.second);
            let waits = off(&m.first) || off(&m.second);
            CoreMate {
                name: ObjectName(o.name.clone()),
                label: o.label.clone(),
                kind: m.kind,
                first: mate_ref(d, id, false, &m.first),
                second: mate_ref(d, id, true, &m.second),
                align: m.align,
                value: match m.limits {
                    Some(_) => st.analysis.reads.get(&id).copied(),
                    None => m.value,
                },
                flip: m.flip,
                limits: m.limits.as_ref().map(|l| asm::Limits {
                    least_expression: o.bindings.exprs.get(LEAST).cloned(),
                    most_expression: o.bindings.exprs.get(MOST).cloned(),
                    ..l.clone()
                }),
                align_axes: m.align_axes,
                expression: o.bindings.exprs.get(VALUE).cloned(),
                suppressed: o.suppressed || left_out || waits,
                left_out,
                status: st.analysis.status.get(&id).cloned().unwrap_or_default(),
            }
        })
        .collect();
    let pattern_list = patterns(d)
        .map(|(id, p)| {
            let o = d.model.doc.get(id).expect("listed");
            ComponentPatternView {
                name: ObjectName(o.name.clone()),
                label: o.label.clone(),
                seeds: p.seeds.clone(),
                how: p.how,
                along: mate_ref(d, id, false, &p.along),
                flip: p.flip,
                across: p.across.as_ref().map(|s| mate_ref(d, id, true, s)),
                flip_across: p.flip_across,
                problem: st.pattern_problems.get(&id).cloned(),
                skip: p.skip.clone(),
                expressions: [COUNT, SPACING, ANGLE, COUNT_ACROSS, SPACING_ACROSS]
                    .iter()
                    .filter_map(|k| Some((k.to_string(), o.bindings.exprs.get(*k)?.clone())))
                    .collect(),
            }
        })
        .collect();
    Assembly {
        name: ObjectName(OWN.into()),
        label: d.label.clone(),
        parts: linked_parts(st, comps.iter().map(|c| &c.part)),
        components: comps,
        mates: mate_list,
        patterns: pattern_list,
        definition: st.analysis.definition.clone(),
        variables: d.model.variable_listing(),
        properties: d.model.doc.variables().property_listing(),
        property_template: d.model.doc.variables().properties.template().cloned(),
        missing: d.model.doc.variables().missing(),
        inside: d.inside.as_ref().map(|f| f.path().to_owned()),
        merged: crate::merge::merged(&d.model.doc),
        library_step: d
            .model
            .doc
            .attr(crate::objects::LIBRARY_STEP)
            .and_then(serde_json::Value::as_u64),
        configurations: {
            let statuses = statuses(d);
            let mut list = d.model.configurations().listing();
            let many = list.len() > 1;
            for (k, c) in list.iter_mut().enumerate() {
                c.status = statuses.get(&c.id).copied();
                // what its properties come to, as a part's says it
                if many && k < crate::configurations::STATUSES {
                    c.shown = d.model.doc.variables().property_values(Some(c.id));
                }
            }
            list
        },
    }
}

/// The attribute keeping the name of each configuration of its parts the
/// assembly uses, as it last saw them.
pub(crate) const CONFIGURATION_NAMES: &str = "configuration_names";

/// What [`CONFIGURATION_NAMES`] keeps a part's configuration under: the
/// part by its lasting identity, so a file that moved is the same part.
fn name_key(part: &PartLink, id: cad_core::ids::ConfigurationId) -> String {
    match &part.uid {
        Some(uid) => format!("{uid}#{}", id.0),
        None => format!("{}#{}", part.part_key(), id.0),
    }
}

fn names_kept(d: &Doc) -> BTreeMap<String, String> {
    d.model
        .doc
        .attr(CONFIGURATION_NAMES)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

/// The name of each configuration of its parts the assembly uses, in any of
/// its own, kept as the parts now name them: one a part no longer has can
/// then still be named on its component's row. Outside the history: nothing
/// the user changed.
fn note_names(d: &mut Doc) {
    let before = names_kept(d);
    let mut names = before.clone();
    {
        let st = state(d);
        let all = d.model.configurations();
        for (id, c) in components(d) {
            let Some(p) = st.parts.get(&c.part.key()) else {
                continue;
            };
            let asked = c.part.configuration.into_iter().chain(
                all.list
                    .iter()
                    .filter_map(|x| x.uses.get(&id).copied().flatten()),
            );
            for a in asked {
                if let Some(x) = p.configurations.iter().find(|x| x.id == a) {
                    names.insert(name_key(&c.part, a), x.name.clone());
                }
            }
        }
    }
    if names != before {
        d.model
            .outside(|m| m.set_attr(CONFIGURATION_NAMES, Some(serde_json::json!(names))));
    }
}

/// The name of the configuration a component's link names when its part,
/// found, no longer has it (it is then the part's default): as the assembly
/// last saw it, empty where it never did.
fn missing_configuration(d: &Doc, st: &State, c: &Component) -> Option<String> {
    let asked = c.part.configuration?;
    let key = c.part.key();
    let p = st.parts.get(&key).filter(|_| !st.missing.contains(&key))?;
    if p.configurations.iter().any(|x| x.id == asked) {
        return None;
    }
    Some(
        names_kept(d)
            .remove(&name_key(&c.part, asked))
            .unwrap_or_default(),
    )
}

/// The links of the components configuration `id` of the assembly does not
/// leave out, each naming the configuration of its part it uses there;
/// none: as the components now are.
fn links_as(d: &Doc, id: Option<cad_core::ids::ConfigurationId>) -> Vec<PartLink> {
    let all = d.model.configurations();
    let there = id
        .and_then(|id| all.get(id))
        .filter(|c| c.id != all.showing);
    components(d)
        .filter(|(o, _)| match there {
            Some(c) => !c.left_out.contains(o),
            None => d.model.doc.get(*o).is_some_and(|x| !x.left_out),
        })
        .map(|(o, c)| {
            let mut link = c.part.clone();
            if let Some(uses) = there.and_then(|c| c.uses.get(&o)) {
                link.configuration = *uses;
            }
            link
        })
        .collect()
}

/// How each of the assembly's configurations stands,
/// without building or reading anything: an assembly builds nothing, so one
/// is built when every configuration of a part it uses is, out of date when
/// showing it would build one (in the part, or from the part's file for this
/// assembly alone), and fails when one it uses fails. The one showing is
/// shown, so built. The first [`crate::configurations::STATUSES`].
pub(crate) fn statuses(d: &Doc) -> BTreeMap<cad_core::ids::ConfigurationId, ConfigurationStatus> {
    let Some(st) = d.assembly.as_ref() else {
        return BTreeMap::new();
    };
    let all = d.model.configurations();
    if !all.many() {
        return BTreeMap::new();
    }
    let mut out = BTreeMap::new();
    for c in all.list.iter().take(crate::configurations::STATUSES) {
        let showing = c.id == all.showing;
        let mut worst = ConfigurationStatus::Built;
        for link in links_as(d, Some(c.id)) {
            // the part's configurations, from any use of it held
            let held = components(d)
                .find(|(_, x)| x.part.part_key() == link.part_key())
                .and_then(|(_, x)| st.parts.get(&x.part.key()))
                .or_else(|| st.parts.get(&link.key()));
            let Some(held) = held else {
                continue;
            };
            let Some(want) = published::used_of(&held.configurations, link.configuration) else {
                continue;
            };
            let said = held
                .configurations
                .iter()
                .find(|x| x.id == want)
                .and_then(|x| x.status);
            match said {
                Some(ConfigurationStatus::Fails) => worst = ConfigurationStatus::Fails,
                Some(ConfigurationStatus::OutOfDate) if !showing => {
                    // built for this assembly from the same save of the
                    // part, and held: showing it builds nothing
                    let aside = st.parts.get(&link.key()).is_some_and(|h| {
                        h.built_from.is_some() && h.stamp.is_some() && h.stamp == held.stamp
                    });
                    if !aside && worst != ConfigurationStatus::Fails {
                        worst = ConfigurationStatus::OutOfDate;
                    }
                }
                _ => {}
            }
        }
        out.insert(c.id, worst);
    }
    out
}

/// The parts open in this engine built as the configurations `links` name
/// of them, where those are out of date: a configuration
/// an assembly uses is built in its part, kept there, so the part says it is
/// built and a save of it keeps it. A part with a tool open is left: what
/// uses it builds that configuration apart.
fn build_open(e: &mut Engine, links: &[PartLink]) {
    let mut wanted: Vec<(DocId, cad_core::ids::ConfigurationId)> = vec![];
    for link in links {
        let Some(open) = open_here(&e.docs, link) else {
            continue;
        };
        if open.assembly.is_some() || open.app_open {
            continue;
        }
        let all = open.model.configurations();
        let Some(want) =
            published::used_of(&published::configurations_of(open), link.configuration)
        else {
            continue;
        };
        if want != all.showing
            && !wanted.contains(&(open.id, want))
            && crate::configurations::status(open, want) == ConfigurationStatus::OutOfDate
        {
            wanted.push((open.id, want));
        }
    }
    for (doc, id) in wanted {
        let _ = crate::configurations::build(
            e,
            cad_protocol::methods::configuration::IdParams { doc, id },
        );
    }
}

/// [`build_open`] for what configuration `id` of assembly `doc` uses (none:
/// what its components now use).
pub(crate) fn build_used(e: &mut Engine, doc: DocId, id: Option<cad_core::ids::ConfigurationId>) {
    let Some(d) = e.docs.get(&doc).filter(|d| d.assembly.is_some()) else {
        return;
    };
    let links = links_as(d, id);
    build_open(e, &links);
}

/// `configuration.build` of an assembly's configuration: every
/// configuration of a part it uses built where the part is open here, and
/// read or built from its file otherwise, held for when it is shown. Nothing
/// of the assembly changes.
pub(crate) fn build(e: &mut Engine, doc: DocId, id: cad_core::ids::ConfigurationId) {
    build_used(e, doc, Some(id));
    let reads = crate::algo::Reads::of(e);
    let Some(mut d) = e.docs.remove(&doc) else {
        return;
    };
    let near = d.path.as_deref().and_then(Path::parent).map(Path::to_owned);
    let mut within: Vec<PathBuf> = d.path.clone().into_iter().collect();
    for link in links_as(&d, Some(id)) {
        let key = link.key();
        let held = state(&d).parts.get(&key).cloned();
        let subs = Subs::of(std::mem::take(&mut state_mut(&mut d).subs));
        let found = find_part(
            &e.docs,
            &reads,
            &link,
            held.as_ref(),
            near.as_deref(),
            &subs,
            &mut within,
        );
        state_mut(&mut d).subs = subs.all();
        if let Some(p) = found {
            // no new generation: nothing showing is of it
            state_mut(&mut d).parts.insert(link_of(&p).key(), p);
        }
    }
    // each part's configurations as they stand now
    load_parts(&e.docs, &reads, &mut d);
    e.docs.insert(doc, d);
}

/// What the parts in the assembly offer to other parts, at any depth, each
/// item once.
pub(crate) fn interfaces(d: &Doc) -> Vec<Arc<cad_protocol::interface::InterfaceItem>> {
    if d.assembly.is_none() {
        return vec![];
    }
    let mut seen = BTreeSet::new();
    state(d)
        .parts
        .values()
        .flat_map(|p| &p.interface.items)
        .filter(|i| seen.insert(i.row.key.clone()))
        .cloned()
        .collect()
}

/// The parts and sub-assemblies its components use, as held, by
/// `PartLink::key`, each once: what Mass Properties weighs.
pub(crate) fn parts_used(d: &Doc) -> BTreeMap<String, Arc<Published>> {
    let st = state(d);
    components(d)
        .map(|(_, c)| c.part.key())
        .filter(|k| !st.missing.contains(k))
        .filter_map(|k| Some((k.clone(), st.parts.get(&k)?.clone())))
        .collect()
}

/// What the app shows of each part the components use:
/// its bodies' materials and finishes, its display states and own
/// materials, as held; a sub-assembly's, what it shows of its own parts, to
/// any depth.
fn linked_parts<'a>(
    st: &State,
    links: impl Iterator<Item = &'a PartLink>,
) -> BTreeMap<String, LinkedPart> {
    let mut out = BTreeMap::new();
    for link in links.filter(|l| !l.missing) {
        let key = link.key();
        if out.contains_key(&key) {
            continue;
        }
        let Some(p) = st.parts.get(&key) else {
            continue;
        };
        let bodies = p
            .bodies
            .iter()
            .map(|b| LinkedBody {
                mesh: mesh_body(b),
                id: b.name.clone(),
                material: b.material.clone(),
                finish: b.finish.clone(),
                from: b.from.clone(),
            })
            .collect();
        out.insert(
            key,
            LinkedPart {
                bodies,
                display_states: p.display_states.clone(),
                exploded: p.exploded.clone(),
                materials: p.materials.clone(),
                parts: p.linked.clone(),
                configurations: p.configurations.clone(),
                configuration: p.used,
                properties: p.properties.clone(),
                numbers: p.numbers.clone(),
                body_checks: p.body_checks.clone(),
                algo: p.algo.as_ref().map(|a| a.set.clone()),
                // a part's own: a sub-assembly's parts say theirs in `parts`
                interface: match p.inner {
                    Some(_) => vec![],
                    None => p.interface.items.iter().map(|i| i.row.clone()).collect(),
                },
                interface_uses: p.interface.uses.clone(),
                moves: p.moves,
                joints: link.flexible.as_ref().and(p.joints.as_deref().cloned()),
            },
        );
    }
    out
}

/// The document as the app's tree reads it.
pub fn tree(d: &Doc) -> DocumentState {
    let a = view(d);
    let summary = |name: &ObjectName, label: &str, kind, visible, status, shape| ObjectSummary {
        name: name.clone(),
        label: label.to_owned(),
        kind,
        visible,
        status,
        feature: None,
        shape,
    };
    let mut objects = BTreeMap::new();
    for c in &a.components {
        objects.insert(
            c.name.clone(),
            summary(
                &c.name,
                &c.label,
                FeatureKind::Component,
                c.visible,
                ObjectStatus::Ok,
                !c.part.missing,
            ),
        );
    }
    for m in &a.mates {
        let status = match &m.status {
            MateStatus::Broken { message } => ObjectStatus::Error {
                message: message.clone(),
                summary: Some(words::BROKEN.into()),
                fix: None,
                detail: String::new(),
                blame: vec![],
            },
            _ => ObjectStatus::Ok,
        };
        objects.insert(
            m.name.clone(),
            summary(&m.name, &m.label, FeatureKind::Mate, true, status, false),
        );
    }
    // its component patterns, selected, renamed and deleted as a mate is
    for p in &a.patterns {
        let status = match &p.problem {
            Some(message) => ObjectStatus::Error {
                message: message.clone(),
                summary: Some(words::NO_DIRECTION.into()),
                fix: None,
                detail: String::new(),
                blame: vec![],
            },
            None => ObjectStatus::Ok,
        };
        objects.insert(
            p.name.clone(),
            summary(
                &p.name,
                &p.label,
                FeatureKind::ComponentPattern,
                true,
                status,
                false,
            ),
        );
    }
    DocumentState {
        id: d.id,
        label: d.label.clone(),
        path: d.path.clone(),
        modified: d.modified,
        part: None,
        assembly: Some(a),
        objects,
        undo: d.model.undo_names(),
        undo_steps: d.model.undo_numbers(),
        redo: d.model.redo_names(),
        uid: Some(d.uid.clone()),
        template: false,
        algo: None,
    }
}

// ------------------------------------------------------------- entities

/// A picked element's kind, in words ("Face6": face), never its number.
fn kind_word(element: &str) -> cad_words::Msg {
    match element {
        e if e.starts_with("Face") => words::FACE,
        e if e.starts_with("Edge") => words::EDGE,
        e if e.starts_with("Vertex") => words::VERTEX,
        _ => words::ITEM,
    }
}

/// What element `local` of `kind` of a body is, as mates take it, in the
/// part's own frame; none for what no mate takes (a spline).
fn describe(shape: &cad_topo::NamedShape, kind: Kind, local: u32) -> Option<Entity> {
    use glam::DVec3;
    let v = DVec3::from_array;
    let t = &shape.topology;
    let i = (local as usize).checked_sub(1)?;
    match kind {
        Kind::Face => {
            let f = t.faces.get(i)?;
            match f.surface {
                0 => {
                    // its centre of area, as the kernel's `CenterOfMass`
                    let (_, centre) = shape.shape.face_props(local).unwrap_or((f.area, f.centre));
                    Some(Entity::Plane {
                        origin: v(centre),
                        normal: v(f.direction),
                    })
                }
                1 => Some(Entity::Cylinder {
                    origin: v(f.location),
                    axis: v(f.direction),
                    radius: f.radius,
                }),
                // a cone or a torus: its axis, level with the face (a shallow
                // cone's apex is far from it)
                2 | 4 => {
                    let axis = v(f.direction);
                    let on = v(f.location);
                    Some(Entity::Turned {
                        origin: on + axis * (v(f.centre) - on).dot(axis),
                        axis,
                        cone: (f.surface == 2)
                            .then(|| cone(shape, local, v(f.centre), on, axis))
                            .flatten(),
                    })
                }
                3 => Some(Entity::Sphere {
                    centre: v(f.location),
                    radius: f.radius,
                }),
                _ => recognised(shape, kind, local),
            }
        }
        Kind::Edge => {
            let x = t.edges.get(i)?;
            match x.curve {
                0 => {
                    let d = v(x.end) - v(x.start);
                    (d.length() >= 1e-12).then(|| Entity::Line {
                        origin: v(x.start),
                        direction: d.normalize(),
                    })
                }
                1 => Some(Entity::Circle {
                    centre: v(x.location),
                    normal: v(x.direction),
                    radius: x.radius,
                }),
                _ => recognised(shape, kind, local),
            }
        }
        Kind::Vertex => t.vertices.get(i).map(|p| Entity::Point { at: v(*p) }),
    }
}

/// The cone face `local` is on, its apex and axis known, by a point `on` it.
/// None for one near flat or near round, whose apex says little of where it is.
fn cone(
    shape: &cad_topo::NamedShape,
    local: u32,
    on: glam::DVec3,
    apex: glam::DVec3,
    axis: glam::DVec3,
) -> Option<asm::Cone> {
    let up = (on - apex).dot(axis);
    let out = on - apex - axis * up;
    let half_angle = out.length().atan2(up.abs());
    if !(1.0..=89.0).contains(&half_angle.to_degrees()) {
        return None;
    }
    let face = shape.shape.sub_shape(Kind::Face, local).ok()?;
    let (normal, _) = cad_occt::fills::face_frame(&face, on.to_array()).ok()?;
    Some(asm::Cone {
        apex,
        opens: axis * up.signum(),
        half_angle,
        // out of the material and towards the axis
        hollow: glam::DVec3::from_array(normal).dot(out) < 0.0,
    })
}

/// What a face or edge stored as a spline (or a surface of revolution, an
/// extrusion) truly is, as mates take it, found from points on it
/// (`cad_core::fit`): a straight edge or a circle; a plane, a sphere, or
/// a cylinder about the axis of a circle that bounds it. A chamfer or fillet
/// along a revolved face, a knit or an import leaves circles as B-splines,
/// and a rim that is a circle to a micrometre could not be mated Concentric. None: it is none of these.
fn recognised(shape: &cad_topo::NamedShape, kind: Kind, local: u32) -> Option<Entity> {
    use cad_core::fit;
    let points = |v: Vec<[f64; 3]>| -> Vec<glam::DVec3> {
        v.into_iter().map(glam::DVec3::from_array).collect()
    };
    match kind {
        Kind::Edge => {
            let pts = points(shape.shape.edge_points(local, EDGE_SAMPLES).ok()?);
            let tol = fit::tolerance(&pts);
            if let Some((origin, direction)) = fit::line(&pts, tol) {
                return Some(Entity::Line { origin, direction });
            }
            let (centre, normal, radius) = fit::circle(&pts, tol)?;
            Some(Entity::Circle {
                centre,
                normal,
                radius,
            })
        }
        Kind::Face => {
            let face = shape.shape.sub_shape(Kind::Face, local).ok()?;
            let pts = points(face.sample(0, FACE_SAMPLES).ok()?);
            if pts.len() < 4 {
                return None;
            }
            let tol = fit::tolerance(&pts);
            if let Some((origin, normal)) = fit::plane(&pts, tol) {
                // out of the material, as an analytic plane's normal is
                let out = cad_occt::fills::face_frame(&face, origin.to_array())
                    .ok()
                    .map(|(n, _)| glam::DVec3::from_array(n))?;
                let normal = if out.dot(normal) < 0.0 {
                    -normal
                } else {
                    normal
                };
                // its centre of area, as an analytic plane's origin is
                let origin = shape
                    .shape
                    .face_props(local)
                    .map(|(_, c)| glam::DVec3::from_array(c))
                    .unwrap_or(origin);
                return Some(Entity::Plane { origin, normal });
            }
            if let Some((centre, radius)) = fit::sphere(&pts, tol) {
                return Some(Entity::Sphere { centre, radius });
            }
            // a cylinder: about the axis of a circle on its boundary
            shape.topology.edges_of_face(local).iter().find_map(|&e| {
                match describe(shape, Kind::Edge, e)? {
                    Entity::Circle { centre, normal, .. } => {
                        let radius = fit::cylinder_about(&pts, centre, normal, tol)?;
                        Some(Entity::Cylinder {
                            origin: centre,
                            axis: normal,
                            radius,
                        })
                    }
                    _ => None,
                }
            })
        }
        Kind::Vertex => None,
    }
}

/// How many points along an edge it is known by ([`recognised`]): its ends
/// and enough between that no other curve passes through them all.
const EDGE_SAMPLES: u32 = 33;

/// How many points each way across a face's parameters it is known by,
/// those inside it kept.
const FACE_SAMPLES: u32 = 7;

/// The element a name says on `held`, as naming counts it.
fn parse(element: &ElementName) -> Option<(Kind, u32)> {
    let (kind, index) = element.parse()?;
    Some((kind_of(kind), index))
}

/// The entity a side names, in its component's frame, or why not.
fn entity_of(st: &State, a: &Assembly, r: &MateRef) -> Result<Entity, cad_words::Text> {
    // a component's planes, axes and origin, or the assembly's own: the
    // same in every part's frame
    if let Some(datum) = r.datum {
        if !a.holds(&r.component) {
            return Err(words::THAT_COMPONENT_IS_NO_LONGER_IN.into());
        }
        return Ok(datum.entity());
    }
    let c = a
        .component(&r.component)
        .ok_or_else(|| cad_words::Text::from(words::THAT_COMPONENT_IS_NO_LONGER_IN))?;
    if c.part.missing {
        return Err(words::label_is_missing(&c.part.label));
    }
    if r.element.as_str().is_empty() {
        return Ok(Entity::Whole);
    }
    // the pick by its kind, never the engine's numbering
    let lost =
        || words::the_as_str_picked_on_display(c.display_name(), kind_word(r.element.as_str()));
    let held = st.parts.get(&c.part.key()).ok_or_else(lost)?;
    let (kind, index) = parse(&r.element).ok_or_else(lost)?;
    let (body, local) = held.locate(kind, index).ok_or_else(lost)?;
    // one body of its part: what is on another body is
    // not in it, so a mate split away from its body waits to be attached
    if let Some(own) = &c.body
        && &body.name != own
    {
        return Err(words::the_as_str_picked_is_on(
            &body.label,
            c.display_name(),
            kind_word(r.element.as_str()),
        ));
    }
    let key = (body.version.clone(), kind as u8, local);
    let known = st.described.lock().ok().and_then(|m| m.get(&key).copied());
    let found = known.unwrap_or_else(|| {
        let e = describe(&body.shape, kind, local);
        if let Ok(mut m) = st.described.lock() {
            m.insert(key, e);
        }
        e
    });
    found.ok_or_else(lost)
}

/// A side made from a pick: its element's lasting id and geometry kept, so
/// it is found again in the part's next result.
fn side_of(st: &State, a: &Assembly, r: &MateRef) -> Side {
    let reference = (|| {
        if r.datum.is_some() || r.element.as_str().is_empty() {
            return None;
        }
        let c = a.component(&r.component)?;
        let held = st.parts.get(&c.part.key())?;
        let (kind, index) = parse(&r.element)?;
        let (body, local) = held.locate(kind, index)?;
        Some(BodyReference {
            body: body.id,
            reference: Reference::to(&body.shape, kind, local)?,
        })
    })();
    Side {
        component: r.component.clone(),
        element: r.element.0.clone(),
        datum: r.datum,
        reference,
    }
}

/// What a side's element is called in the part's result now; none: it is
/// gone. Its own body first; merged into another, it is found there by its
/// id alone. Several pieces of a split face or edge lie on one carrier as far
/// as a mate is concerned: the first of them.
fn refind(held: &Published, r: &BodyReference) -> Option<String> {
    let kind = r.reference.kind;
    let name = |body: u64, local: u32| -> Option<String> {
        let index = held.index_in_all(body, kind, local)?;
        let word = match kind {
            Kind::Face => "Face",
            Kind::Edge => "Edge",
            Kind::Vertex => "Vertex",
        };
        Some(format!("{word}{index}"))
    };
    if let Some(body) = held.bodies.iter().find(|b| b.id == r.body) {
        let v = resolve(&r.reference, &body.shape);
        if let Some(local) = v.all().first() {
            return name(body.id, *local);
        }
    }
    // inside a sub-assembly, only among the one component's own bodies: two
    // parts made alike have alike ids, and a part gone from it is gone, not
    // another part's face
    let own = |b: &&PublishedBody| held.inner.is_none() || same_component(b.id, r.body);
    let others = held.bodies.iter().filter(|b| b.id != r.body).filter(own);
    others
        .into_iter()
        .find_map(|b| match resolve(&r.reference, &b.shape) {
            Verdict::Kept(local) => name(b.id, local),
            Verdict::Followed(v) => v.first().and_then(|l| name(b.id, *l)),
            _ => None,
        })
}

/// Each mate's sides found again in what the assembly holds now.
fn find_sides(d: &mut Doc) {
    let mut found = BTreeMap::new();
    {
        let st = state(d);
        let link_of = |name: &ObjectName| -> Option<String> {
            let id = component_id(d, name)?;
            match d.model.doc.get(id).map(|o| &o.data) {
                Some(Feature::Component(c)) => Some(c.part.key()),
                _ => None,
            }
        };
        let sides = mates(d)
            .flat_map(|(id, m)| [(id, false, &m.first), (id, true, &m.second)])
            // a pattern's direction, as a mate's first side,
            // and the one across it, as its second
            .chain(patterns(d).flat_map(|(id, p)| {
                std::iter::once((id, false, &p.along))
                    .chain(p.across.iter().map(move |s| (id, true, s)))
            }));
        for (id, second, side) in sides {
            let Some(r) = &side.reference else {
                continue;
            };
            let now = link_of(&side.component)
                .and_then(|key| st.parts.get(&key))
                .and_then(|held| refind(held, r));
            found.insert((id, second), now);
        }
    }
    state_mut(d).found = found;
}

// -------------------------------------------------------------- solving

/// The mates that solve, each by its object, and why each other does not.
struct Live {
    ids: Vec<ObjectId>,
    constraints: Vec<Constraint>,
    /// What they hold, with what moves inside the flexible sub-assemblies.
    bodies: asm::Bodies,
    broken: Vec<(ObjectId, cad_words::Text)>,
}

fn live(d: &Doc, a: &Assembly) -> Live {
    let st = state(d);
    let mut out = Live {
        ids: vec![],
        constraints: vec![],
        bodies: a.bodies(),
        broken: vec![],
    };
    for ((id, m), v) in mates(d).zip(&a.mates) {
        if v.suppressed {
            continue;
        }
        let side_gone = |second, side: &Side| {
            side.reference.is_some() && st.found.get(&(id, second)).is_some_and(Option::is_none)
        };
        let why = (|| {
            for r in [&v.first, &v.second] {
                if !a.holds(&r.component) {
                    return Err(cad_words::Text::from(words::A_COMPONENT_IT_MATES_IS_GONE));
                }
                if let Some(c) = a.component(&r.component)
                    && c.part.missing
                {
                    return Err(words::label_is_missing(&c.part.label));
                }
            }
            if side_gone(false, &m.first) || side_gone(true, &m.second) {
                return Err(cad_words::Text::from(words::WHAT_IT_MATES_IS_GONE));
            }
            let side = |r: &MateRef| {
                flexible::entity_in(st, a, &out.bodies, r)
                    .map_err(|_| cad_words::Text::from(words::WHAT_IT_MATES_IS_GONE))
            };
            let ((ea, wa), (eb, wb)) = (side(&v.first)?, side(&v.second)?);
            let relative = m.relative.unwrap_or_default();
            out.bodies
                .constraint_of(a, v, (&ea, &wa), (&eb, &wb), relative)
        })();
        match why {
            Ok(c) => {
                out.ids.push(id);
                out.constraints.push(c);
            }
            Err(message) => out.broken.push((id, message)),
        }
    }
    out
}

fn keep_analysis(d: &mut Doc, a: &Assembly, found: Live, analysis: asm::Analysis) {
    let ids: Vec<ObjectId> = components(d).map(|(id, _)| id).collect();
    let mut status: BTreeMap<ObjectId, MateStatus> = found
        .broken
        .into_iter()
        .map(|(id, message)| (id, MateStatus::Broken { message }))
        .collect();
    for (k, id) in found.ids.iter().enumerate() {
        status.insert(
            *id,
            if analysis.conflicting.contains(&k) {
                MateStatus::Conflicting
            } else if analysis.redundant.contains(&k) {
                MateStatus::Redundant
            } else {
                MateStatus::Ok
            },
        );
    }
    let mut over = BTreeSet::new();
    let placements = a.bodies().placements;
    let reads = (found.ids.iter().zip(&found.constraints))
        .filter_map(|(id, c)| Some((*id, c.value(&placements)?)))
        .collect();
    let by_name = |name: &ObjectName| component_id(d, name);
    let is_fixed = |id: ObjectId| matches!(d.model.doc.get(id).map(|o| &o.data), Some(Feature::Component(c)) if c.fixed);
    for k in &analysis.conflicting {
        // a fixed one is (f) whatever its mates do
        let m = d.model.doc.get(found.ids[*k]).map(|o| &o.data);
        if let Some(Feature::Mate(m)) = m {
            for side in [&m.first, &m.second] {
                if let Some(id) = by_name(&side.component)
                    && !is_fixed(id)
                {
                    over.insert(id);
                }
            }
        }
    }
    let dof: BTreeMap<ObjectId, u8> = ids
        .iter()
        .copied()
        .zip(analysis.dof.iter().copied())
        .collect();
    let names: Vec<ObjectName> = found.ids.iter().map(|id| d.name_of(*id)).collect();
    let definition = if a.components.is_empty() {
        Definition::Empty
    } else {
        analysis.definition(&names, a.components.len())
    };
    let loose = a.loose(&analysis);
    let base = loose.base.map(|k| a.components[k].name.clone());
    let at = (d.model.doc.version(), state(d).generation);
    let st = state_mut(d);
    st.analysis = Analysed {
        dof,
        over,
        status,
        definition,
        reads,
        inside: analysis.inside,
        moves: loose.moves,
        base,
    };
    st.seen = Some(at);
}

/// Where each component is now: what the solve moved written, rounding (a
/// millionth of a micrometre) no move, so what it did not touch stays as it
/// was in the file and its undo step. In the step open, or outside it. What
/// moves inside a flexible sub-assembly is written to that use of it.
fn place(d: &mut Doc, outside: bool, ids: &[ObjectId], bodies: &asm::Bodies, after: &[Placement]) {
    let write = |m: &mut Model<Feature>| {
        write_places(m, ids, &bodies.placements, after, &bodies.fixed);
        flexible::seat(m, ids, bodies, after)
    };
    let inside = match outside {
        true => d.model.outside(write),
        false => write(&mut d.model),
    };
    if inside {
        flexible::flex(d);
    }
}

fn write_places(
    m: &mut Model<Feature>,
    ids: &[ObjectId],
    before: &[Placement],
    after: &[Placement],
    fixed: &[bool],
) {
    for (i, id) in ids.iter().enumerate() {
        let (p, q) = (before[i], after[i]);
        if fixed[i] {
            continue;
        }
        if p.near(&q, 1e-10) {
            continue;
        }
        let _ = m.set(*id, |o| {
            if let Feature::Component(c) = &mut o.data {
                c.placement = q;
            }
        });
    }
}

/// Places every component not fixed where its mates put it, the least change
/// from where it is, and says how defined that leaves the assembly. A mate
/// that over-defines is reported, the rest solved without it. In the step
/// open (or `outside` the history, for what the user did not do).
pub fn solve(d: &mut Doc, outside: bool) {
    solve_with(d, outside, None);
}

/// As [`solve`], `mover` going first (`asm::solve_preferring`): a new mate's
/// first pick goes to its second, a component moved stays where it went, and
/// the rest move only where it cannot meet its mates alone.
fn solve_with(d: &mut Doc, outside: bool, mover: Option<ObjectId>) {
    flexible::flex(d);
    into_limits(d, outside, mover);
    flexible::into_limits_inside(d, outside);
    find_sides(d);
    let a = view(d);
    let found = live(d, &a);
    let ids: Vec<ObjectId> = components(d).map(|(id, _)| id).collect();
    let mover = mover.and_then(|m| ids.iter().position(|x| *x == m));
    let (solved, analysis) = found.bodies.solve_and_analyse(&found.constraints, mover);
    place(d, outside, &ids, &found.bodies, &solved.placements);
    // a mate on a copy reads the copy's step as it was placed: where the
    // copies moved after (their direction's component moved too), solved
    // again from there, a few times at the most
    let mut found = found;
    let mut analysis = analysis;
    for _ in 0..3 {
        let moved = place_copies(d, outside);
        if !moved
            || !found
                .constraints
                .iter()
                .any(|c| c.first_step.is_some() || c.second_step.is_some())
        {
            break;
        }
        let a = view(d);
        found = live(d, &a);
        let (solved, again) = found.bodies.solve_and_analyse(&found.constraints, mover);
        place(d, outside, &ids, &found.bodies, &solved.placements);
        analysis = again;
    }
    let a = view(d);
    flexible::keep_reads(d, &a, outside);
    keep_analysis(d, &a, found, analysis);
}

/// An assembly opened: where a part of it changed while it was closed and its
/// mates are not met any more, or a pattern's copies are not where it puts
/// them, solved, as it is when the part changes with it open (judged where it was saved, a mate was said to over-define). One that is as
/// it was saved is left so, to the last digit. No undo step, nothing to save.
pub(crate) fn settle(d: &mut Doc) {
    if d.assembly.is_none() {
        return;
    }
    // as it says how defined it is, which it is asked at once
    refresh(d);
    let status = &state(d).analysis.status;
    let unmet =
        state(d).analysis.inside || (status.values()).any(|s| matches!(s, MateStatus::Conflicting));
    if unmet || flexible::past_limits(d) || !copy_places(d, &view(d)).0.is_empty() {
        solve(d, true);
    }
}

/// The sides and how defined it is, where the model or the parts changed
/// since they were last worked out: after an undo, a variable renamed. In
/// a drag the analysis stands.
pub fn refresh(d: &mut Doc) {
    let at = (d.model.doc.version(), state(d).generation);
    if state(d).seen == Some(at) || state(d).drag.is_some() {
        return;
    }
    flexible::flex(d);
    // (which may have found one's insides moved, by an undo)
    let at = (d.model.doc.version(), state(d).generation);
    if state(d).seen == Some(at) {
        return;
    }
    find_sides(d);
    if patterns(d).next().is_some() {
        let a = view(d);
        state_mut(d).pattern_problems = copy_places(d, &a).1;
    }
    let a = view(d);
    let found = live(d, &a);
    let analysis = found.bodies.analyse(&found.constraints);
    keep_analysis(d, &a, found, analysis);
}

// ---------------------------------------------------- component patterns

/// The direction a pattern goes along, or the axis it turns about, in the
/// assembly: from its side as found now, placed as its component is (an own
/// datum where it is), the other way when flipped; or why it has none. With
/// `second`, the direction across it, which it is asked for only where it
/// has one.
fn pattern_side(
    d: &Doc,
    a: &Assembly,
    id: ObjectId,
    p: &ComponentPattern,
    second: bool,
) -> Result<(glam::DVec3, glam::DVec3), cad_words::Text> {
    let (side, flip) = match (second, &p.across) {
        (false, _) => (&p.along, p.flip),
        (true, Some(across)) => (across, p.flip_across),
        (true, None) => return Err(words::PICK_ITS_SECOND_DIRECTION.into()),
    };
    let r = mate_ref(d, id, second, side);
    let e = entity_of(state(d), a, &r)?;
    let circular = matches!(p.how, PatternHow::Circular { .. });
    let (origin, dir) = asm::pattern_axis(&e, circular).ok_or_else(|| {
        if circular {
            cad_words::Text::from(words::ITS_AXIS_MUST_BE_AN_AXIS)
        } else {
            cad_words::Text::from(words::ITS_DIRECTION_MUST_BE_A_STRAIGHT)
        }
    })?;
    let at = a.placement_of(&r.component).unwrap_or_default();
    let dir = at.vector(dir);
    Ok((at.point(origin), if flip { -dir } else { dir }))
}

/// Where a pattern goes: its direction or axis, and the direction across it
/// where it has one; or why it has none.
fn pattern_frame(
    d: &Doc,
    a: &Assembly,
    id: ObjectId,
    p: &ComponentPattern,
) -> Result<PatternWay, cad_words::Text> {
    let (origin, direction) = pattern_side(d, a, id, p, false)?;
    let mut way = PatternWay {
        origin,
        direction,
        ..PatternWay::default()
    };
    if p.how.rows().is_some() {
        way.across = pattern_side(d, a, id, p, true)?.1;
        if parallel(way.direction, way.across) {
            return Err(words::ITS_DIRECTIONS_MUST_CROSS.into());
        }
    }
    Ok(way)
}

/// Whether two unit vectors are one line, which a grid cannot be made on.
fn parallel(a: glam::DVec3, b: glam::DVec3) -> bool {
    a.cross(b).length() < 1e-6
}

/// Where each pattern's copies go now, after their seeds, and why a pattern
/// places none (its direction lost): those whose place changed.
fn copy_places(
    d: &Doc,
    a: &Assembly,
) -> (
    Vec<(ObjectId, Placement)>,
    BTreeMap<ObjectId, cad_words::Text>,
) {
    let mut moved = vec![];
    let mut problems = BTreeMap::new();
    let frames: BTreeMap<String, (PatternHow, Result<PatternWay, cad_words::Text>)> = patterns(d)
        .map(|(id, p)| {
            let name = d
                .model
                .doc
                .get(id)
                .map(|o| o.name.clone())
                .unwrap_or_default();
            let frame = pattern_frame(d, a, id, p);
            if let Err(why) = &frame {
                problems.insert(id, why.clone());
            }
            (name, (p.how, frame))
        })
        .collect();
    if frames.is_empty() {
        return (moved, problems);
    }
    let seats: BTreeMap<&str, Placement> = components(d)
        .filter_map(|(id, c)| Some((d.model.doc.get(id)?.name.as_str(), c.placement)))
        .collect();
    for (id, c) in components(d) {
        let Some(copy) = &c.pattern else {
            continue;
        };
        let (Some((how, Ok(way))), Some(seed)) = (
            frames.get(copy.pattern.as_str()),
            seats.get(copy.seed.as_str()),
        ) else {
            continue;
        };
        let to = how.step(way, copy.index).then(seed);
        if !to.near(&c.placement, 1e-10) {
            moved.push((id, to));
        }
    }
    (moved, problems)
}

/// Each copy where its pattern puts it after its seed: in
/// the step open, or `outside` the history as the solve that moved its seed.
/// Whether any copy moved.
fn place_copies(d: &mut Doc, outside: bool) -> bool {
    if patterns(d).next().is_none() {
        state_mut(d).pattern_problems.clear();
        return false;
    }
    let a = view(d);
    let (moved, problems) = copy_places(d, &a);
    state_mut(d).pattern_problems = problems;
    let set = |m: &mut Model<Feature>| {
        for (id, to) in &moved {
            let _ = m.set(*id, |o| {
                if let Feature::Component(c) = &mut o.data {
                    c.placement = *to;
                }
            });
        }
    };
    if outside {
        d.model.outside(set);
    } else {
        set(&mut d.model);
    }
    !moved.is_empty()
}

/// Each pattern's copies made, kept or taken as its seeds and count now say,
/// each following its seed's part, hidden as it is where made (in the step
/// open): a count of 3, then 5, then 3 again keeps the first two copies of
/// each seed as they were. A copy of a seed or pattern gone goes; a pattern
/// with no seed left goes too.
pub(crate) fn sync_copies(d: &mut Doc) -> Result<(), RpcError> {
    let names = |id: ObjectId| {
        d.model
            .doc
            .get(id)
            .map(|o| o.name.clone())
            .unwrap_or_default()
    };
    let seats: BTreeMap<String, (String, Component)> = components(d)
        .filter(|(_, c)| c.pattern.is_none())
        .filter_map(|(id, c)| {
            let o = d.model.doc.get(id)?;
            Some((o.name.clone(), (o.label.clone(), c.clone())))
        })
        .collect();
    let mut wanted: BTreeSet<(String, String, u32)> = BTreeSet::new();
    let mut empty = vec![];
    for (id, p) in patterns(d) {
        let seeds: Vec<&ObjectName> = p
            .seeds
            .iter()
            .filter(|s| seats.contains_key(s.as_str()))
            .collect();
        if seeds.is_empty() {
            empty.push(id);
            continue;
        }
        let name = names(id);
        for s in seeds {
            for i in p.how.copies(&p.skip) {
                wanted.insert((name.clone(), s.0.clone(), i));
            }
        }
    }
    let mut gone = vec![];
    let mut follow = vec![];
    let mut have: BTreeSet<(String, String, u32)> = BTreeSet::new();
    for (id, c) in components(d) {
        let Some(copy) = &c.pattern else {
            continue;
        };
        let key = (copy.pattern.0.clone(), copy.seed.0.clone(), copy.index);
        if !wanted.contains(&key) {
            gone.push(id);
            continue;
        }
        // its part, its configuration and its body its seed's
        if let Some((_, seed)) = seats.get(&copy.seed.0)
            && (seed.part != c.part || seed.body != c.body)
        {
            follow.push((id, (seed.part.clone(), seed.body.clone())));
        }
        have.insert(key);
    }
    // a mate on a copy going goes with it
    let gone_names: BTreeSet<String> = gone.iter().map(|id| names(*id)).collect();
    let mates_gone: Vec<ObjectId> = mates(d)
        .filter(|(_, m)| {
            gone_names.contains(m.first.component.as_str())
                || gone_names.contains(m.second.component.as_str())
        })
        .map(|(x, _)| x)
        .collect();
    for id in mates_gone.into_iter().chain(gone).chain(empty) {
        d.model.remove(id).map_err(|e| refuse(e.text()))?;
    }
    for (id, (part, body)) in follow {
        d.model
            .set(id, |o| {
                if let Feature::Component(c) = &mut o.data {
                    c.part = part;
                    c.body = body;
                }
            })
            .map_err(|e| refuse(e.text()))?;
    }
    // each part's next instance number, counted once: per copy it made a
    // pattern of thousands take seconds
    let mut next: BTreeMap<String, u32> = BTreeMap::new();
    for (_, c) in components(d) {
        let n = next.entry(use_key(c)).or_insert(0);
        *n = (*n).max(c.instance);
    }
    // and each name's next number, the free one found from where the last
    // was: from 1 each time, thousands of copies took a second
    let mut numbered: BTreeMap<String, u32> = BTreeMap::new();
    for (pattern, seed, index) in wanted.difference(&have) {
        let Some((label, s)) = seats.get(seed) else {
            continue;
        };
        let instance = {
            let n = next.entry(use_key(s)).or_insert(0);
            *n += 1;
            *n
        };
        let name = {
            let stem = fresh_stem(label);
            // 0: the stem itself not tried yet; else the number to try next
            let from = numbered.entry(stem.clone()).or_insert(0);
            let start = *from;
            let free = std::iter::once(stem.clone())
                .filter(|_| start == 0)
                .chain((start.max(1)..).map(|n| format!("{stem}{n:03}")))
                .find(|n| d.model.doc.by_name(n).is_none())
                .expect("an unused name");
            *from = free[stem.len()..].parse::<u32>().map_or(1, |n| n + 1);
            free
        };
        let at = d.model.doc.order().len();
        d.model.add(
            &name,
            label,
            Feature::Component(Component {
                part: s.part.clone(),
                instance,
                placement: s.placement,
                fixed: false,
                hidden: s.hidden.clone(),
                mesh: s.mesh,
                body: s.body.clone(),
                pattern: Some(PatternCopy {
                    pattern: ObjectName(pattern.clone()),
                    seed: ObjectName(seed.clone()),
                    index: *index,
                }),
                kept: None,
            }),
            Some(at),
        );
    }
    Ok(())
}

/// Refuses what moves, fixes, mates or replaces a pattern's copy on its own:
/// its pattern places it. Read off the document, no
/// view built: a drag's every step asks.
fn not_a_copy<'a>(
    d: &Doc,
    names: impl IntoIterator<Item = &'a ObjectName>,
) -> Result<(), RpcError> {
    for n in names {
        let Some(o) = d.model.doc.by_name(n.as_str()) else {
            continue;
        };
        let Feature::Component(c) = &o.data else {
            continue;
        };
        let Some(copy) = &c.pattern else {
            continue;
        };
        let by = d
            .model
            .doc
            .by_name(copy.pattern.as_str())
            .map_or(copy.pattern.as_str(), |p| p.label.as_str());
        return Err(refuse(words::by_places_label_instance_change_by(
            by, c.instance, &o.label,
        )));
    }
    Ok(())
}

/// `names` with the copies of those that are a pattern's seeds after them:
/// what a seed's part or configuration changes, its copies follow.
fn with_copies(d: &Doc, names: &[ObjectName]) -> Vec<ObjectName> {
    let mut out = names.to_vec();
    if patterns(d).next().is_none() {
        return out;
    }
    for (id, c) in components(d) {
        if let Some(copy) = &c.pattern
            && names.contains(&copy.seed)
            && let Some(o) = d.model.doc.get(id)
        {
            out.push(ObjectName(o.name.clone()));
        }
    }
    out
}

/// The next of a kind's labels: `base` numbered from 1.
fn numbered(d: &Doc, base: &str) -> String {
    (1..)
        .map(|n| format!("{base}{n}"))
        .find(|n| d.model.doc.by_name(n).is_none())
        .expect("an unused name")
}

/// `assembly.pattern`: a component pattern made, or changed, its copies made
/// or taken as it says and placed, one undo step.
pub fn pattern(e: &mut Engine, p: pa::PatternParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    let a = view(d);
    let existing = match &p.pattern {
        Some(n) => Some(
            d.model
                .doc
                .by_name(n.as_str())
                .filter(|o| matches!(o.data, Feature::ComponentPattern(_)))
                .map(|o| o.id)
                .ok_or_else(|| refuse(words::THAT_PATTERN_IS_NO_LONGER_IN))?,
        ),
        None => None,
    };
    if p.seeds.is_empty() {
        return Err(refuse(words::PICK_THE_COMPONENTS_TO_COPY));
    }
    for s in &p.seeds {
        a.component(s).ok_or_else(gone)?;
    }
    not_a_copy(d, &p.seeds)?;
    let circular = matches!(p.how, PatternHow::Circular { .. });
    match p.how {
        PatternHow::Linear { spacing, .. } if !(spacing.is_finite() && spacing.abs() > 1e-9) => {
            return Err(refuse(words::ITS_SPACING_MUST_BE_MORE_THAN));
        }
        PatternHow::Linear { rows: Some(r), .. }
            if !(r.spacing.is_finite() && r.spacing.abs() > 1e-9) =>
        {
            return Err(refuse(words::ITS_SPACING_MUST_BE_MORE_THAN));
        }
        PatternHow::Circular { angle, .. } if !(angle.is_finite() && angle.abs() > 1e-9) => {
            return Err(refuse(words::ITS_ANGLE_MUST_BE_MORE_THAN));
        }
        _ => {}
    }
    if p.how.count() < 2 || p.how.rows().is_some_and(|r| r.count < 2) {
        return Err(refuse(words::A_PATTERN_MAKES_2_INSTANCES_OR));
    }
    let skip = p.how.skipped(&p.skip);
    if p.how.copies(&skip).next().is_none() {
        return Err(refuse(words::SKIP_FEWER_INSTANCES_EVERY_COPY_IS));
    }
    // every reply carries each component: at 5000 a reply held the app
    // a fifth of a second, at 1000 within its tenth (release, measured)
    if p.how.total() * p.seeds.len() as u64 > u64::from(MOST_COPIED) {
        return Err(refuse(words::a_pattern_can_make_at_most(MOST_COPIED)));
    }
    // its second direction, with its rows and only with them
    let across = match (p.how.rows(), &p.across) {
        (None, _) => None,
        (Some(_), None) => return Err(refuse(words::PICK_ITS_SECOND_DIRECTION)),
        (Some(_), Some(r)) => Some(r),
    };
    // never along one of its own copies, which it places
    for r in std::iter::once(&p.along).chain(across) {
        if let Some(c) = a.component(&r.component)
            && c.pattern
                .as_ref()
                .is_some_and(|x| Some(&x.pattern) == p.pattern.as_ref())
        {
            return Err(refuse(words::ITS_DIRECTION_CANNOT_BE_ON_ONE));
        }
    }
    let st = state(d);
    let found = entity_of(st, &a, &p.along).map_err(refuse)?;
    if asm::pattern_axis(&found, circular).is_none() {
        return Err(refuse(if circular {
            words::PICK_AN_AXIS_A_STRAIGHT_EDGE
        } else {
            words::PICK_A_STRAIGHT_EDGE_A_FLAT
        }));
    }
    let along = side_of(st, &a, &p.along);
    if let Some(r) = across {
        let way = |r: &MateRef, e: &Entity| {
            let (_, dir) = asm::pattern_axis(e, false)?;
            Some(a.placement_of(&r.component).unwrap_or_default().vector(dir))
        };
        let second = way(r, &entity_of(st, &a, r).map_err(refuse)?)
            .ok_or_else(|| refuse(words::PICK_ITS_SECOND_DIRECTION))?;
        if way(&p.along, &found).is_some_and(|first| parallel(first, second)) {
            return Err(refuse(words::ITS_DIRECTIONS_MUST_CROSS));
        }
    }
    let data = ComponentPattern {
        seeds: p.seeds.clone(),
        how: p.how,
        along,
        flip: p.flip,
        across: across.map(|r| side_of(st, &a, r)),
        flip_across: p.flip_across && across.is_some(),
        skip,
    };
    let base = if circular { "CirPattern" } else { "LPattern" };
    let name = match existing.and_then(|id| d.model.doc.get(id)) {
        Some(o) => o.name.clone(),
        None => numbered(d, base),
    };
    let step = match existing {
        Some(_) => format!("Edit {name}"),
        None => name.clone(),
    };
    let d = e.doc_mut(p.doc)?;
    in_step(d, &step, |d| {
        let id = match existing {
            Some(id) => {
                d.model
                    .set(id, |o| o.data = Feature::ComponentPattern(data.clone()))
                    .map_err(|e| refuse(e.text()))?;
                id
            }
            None => {
                let at = d.model.doc.order().len();
                d.model.add(
                    &name,
                    &name,
                    Feature::ComponentPattern(data.clone()),
                    Some(at),
                )
            }
        };
        // its values as typed, bound to their variables;
        // one not sent, or not this kind's, follows nothing
        let gap = if circular { ANGLE } else { SPACING };
        for path in [COUNT, SPACING, ANGLE, COUNT_ACROSS, SPACING_ACROSS] {
            let has = match path {
                COUNT_ACROSS | SPACING_ACROSS => across.is_some(),
                _ => path == COUNT || path == gap,
            };
            let text = has
                .then(|| p.expressions.get(path).map(String::as_str))
                .flatten();
            d.model.bind(id, path, text).map_err(|err| refuse(err.0))?;
        }
        sync_copies(d)?;
        solve(d, false);
        Ok(())
    })?;
    result(d, Some(ObjectName(name)))
}

/// Runs `f` as one undo step called `name`, or inside the app's open
/// transaction, taken back alone when refused.
fn in_step<T>(
    d: &mut Doc,
    name: &str,
    f: impl FnOnce(&mut Doc) -> Result<T, RpcError>,
) -> Result<T, RpcError> {
    let session = d.app_open;
    let at = d.model.savepoint();
    if !session {
        d.model.begin(name).map_err(|_| refuse(FINISH_FIRST))?;
    }
    match f(d) {
        Ok(v) => {
            if session {
                d.modified = true;
            } else {
                let kept = d.model.history.open.as_ref().is_some_and(|s| !s.is_empty());
                d.model.commit().map_err(|e| refuse(e.text()))?;
                d.modified |= kept;
            }
            Ok(v)
        }
        Err(err) => {
            if session {
                d.model.rollback(at);
            } else {
                let _ = d.model.abort();
            }
            Err(err)
        }
    }
}

fn result(d: &Doc, made: Option<ObjectName>) -> Answer {
    plain(pa::AssemblyResult {
        tree: tree(d),
        made,
        copies: vec![],
        verdicts: Default::default(),
        against: vec![],
    })
}

/// After a change: results and analysis follow, and its answer.
fn finish(e: &mut Engine, doc: DocId, made: Option<ObjectName>) -> Answer {
    let cancel = e.cancel.clone();
    let d = e.doc_mut(doc)?;
    d.rebuild(&cancel);
    result(d, made)
}

// ------------------------------------------------------------ their parts

fn not_there(path: &Path) -> RpcError {
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    RpcError {
        data: Some(json!({ "missing": path })),
        ..RpcError::new(
            ErrorCode::InvalidParams,
            words::name_is_not_there_any_more(&name),
        )
    }
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_owned())
}

fn same_file(a: &Path, b: &Path) -> bool {
    a == b
        || match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        }
}

fn link_of(p: &Published) -> PartLink {
    PartLink {
        label: p.label.clone(),
        path: p.path.clone(),
        uid: p.uid.clone(),
        missing: false,
        configuration: p.configuration,
        // an algorithmic part's set
        arguments: p.algo.as_ref().map(|a| a.asked.clone()).unwrap_or_default(),
        inside: false,
        flexible: None,
    }
}

/// What a save takes of the parts it keeps in its own file: those a component
/// uses now. None: a part, or it keeps none.
pub(crate) fn own_taken(d: &Doc) -> Option<crate::inside::Taken> {
    d.assembly.as_ref()?;
    crate::inside::Taken::of(d, components(d).filter_map(|(_, c)| c.part.path.clone()))
}

/// Whether `link` is the assembly `me`: by its file when both have one, as
/// versions of one document share a uid, else by the uid.
fn is_doc(me: &Doc, link: &PartLink) -> bool {
    match (&me.path, &link.path) {
        (Some(a), Some(b)) => same_file(a, b),
        _ => link.uid.as_ref() == Some(&me.uid),
    }
}

/// Whether `taken`, going into the assembly `me`, would put `me` inside
/// itself: it is `me`, or `me` is among what it uses at any depth.
fn would_loop(me: &Doc, taken: &Published) -> bool {
    if is_doc(me, &link_of(taken)) {
        return true;
    }
    let mut found = false;
    if let Some(inner) = &taken.inner {
        asm::visit_inner(inner, &mut |c| found |= is_doc(me, &c.part));
    }
    found
}

/// What a source gives: its result, and, an assembly read from its file, the
/// document it was worked out from, which the assembly then keeps.
struct Taken {
    published: Arc<Published>,
    sub: Option<Box<Doc>>,
}

/// The part or assembly a source names as it is now: one open in this engine,
/// one its own engine sent while it is open elsewhere, else its file.
fn take_source(e: &Engine, doc: DocId, source: &pa::PartSource) -> Result<Taken, RpcError> {
    let taken = take(e, doc, source)?;
    let d = e.doc(doc)?;
    if would_loop(d, &taken.published) {
        return Err(refuse(INSIDE_ITSELF));
    }
    // one another assembly keeps in its own file goes with that assembly
    if let Some(path) = &taken.published.path
        && asm::kept_inside(path)
        && !crate::inside::is_own(d, Some(path))
    {
        return Err(refuse(words::it_is_inside_another_assembly(
            &taken.published.label,
        )));
    }
    Ok(taken)
}

fn take(e: &Engine, doc: DocId, source: &pa::PartSource) -> Result<Taken, RpcError> {
    let reads = crate::algo::Reads::of(e);
    // a new use is the default configuration of what it is, whichever that
    // shows: an assembly's, a copy of it shown as its default; an algorithmic
    // part's, its script's defaults, whichever set its tab shows
    let open_one = |p: &Doc| -> Result<Taken, RpcError> {
        if p.algo {
            let (published, _) = crate::algo::published_of(p, &BTreeMap::new(), &reads)?;
            return Ok(Taken {
                published: Arc::new(published),
                sub: None,
            });
        }
        if p.assembly.is_some() {
            let link = PartLink {
                label: published::part_label(p),
                path: p.path.clone(),
                uid: Some(p.uid.clone()),
                ..Default::default()
            };
            let subs = Subs::default();
            let mut within: Vec<PathBuf> = e
                .doc(doc)
                .ok()
                .and_then(|d| d.path.clone())
                .into_iter()
                .collect();
            if let Some(published) = sub_as(&e.docs, &reads, p, &link, None, &subs, &mut within) {
                return Ok(Taken {
                    sub: subs.take(&link.key()),
                    published,
                });
            }
        }
        Ok(Taken {
            published: Arc::new(published::of_doc_as(p, None, None, false)),
            sub: None,
        })
    };
    match source {
        pa::PartSource::Open { part } => {
            let p = e.doc(*part)?;
            if *part == doc {
                return Err(refuse(INSIDE_ITSELF));
            }
            if p.path.is_none() {
                return Err(refuse(words::label_has_no_file_yet_save(&p.label)));
            }
            open_one(p)
        }
        pa::PartSource::File { path, called } => {
            let path = absolute(path);
            if let Some(open) = e
                .docs
                .values()
                .find(|o| o.path.as_deref().is_some_and(|at| same_file(at, &path)))
            {
                if open.id == doc {
                    return Err(refuse(INSIDE_ITSELF));
                }
                return open_one(open);
            }
            let d = e.doc(doc)?;
            let key = path.display().to_string();
            let held = state(d).parts.get(&key);
            if let Some(h) = held.filter(|h| h.stamp.is_none()) {
                return Ok(Taken {
                    published: h.clone(),
                    sub: None,
                });
            }
            if !path.is_file() {
                return Err(not_there(&path));
            }
            // an algorithmic part's file: its script's defaults, built
            if let Some(file) = algo_file(&path) {
                let (mut published, _) =
                    crate::algo::published_of_file(&path, &file, &BTreeMap::new(), &reads)?;
                // its file has no name in it
                if let Some(called) = called {
                    published.label.clone_from(called);
                }
                return Ok(Taken {
                    published: Arc::new(published),
                    sub: None,
                });
            }
            match published::of_file_as(&path, None, held.map(|h| &**h), false) {
                Ok(p) => Ok(Taken {
                    published: Arc::new(p),
                    sub: None,
                }),
                Err(Unread::Assembly) => {
                    let subs = Subs::default();
                    let mut within: Vec<PathBuf> = d.path.clone().into_iter().collect();
                    let stamp = cad_files::read_meta(&path)
                        .map(|(meta, _)| meta.stamp)
                        .map_err(|why| refuse(why.text()))?;
                    let read = Reading {
                        docs: &e.docs,
                        reads: &reads,
                        held: held.map(|h| &**h),
                        want_uid: None,
                        asked: None,
                        link: None,
                    };
                    let published = read_sub(read, &subs, &mut within, &path, &stamp)
                        .ok_or_else(|| refuse(INSIDE_ITSELF))?;
                    Ok(Taken {
                        published,
                        sub: subs.take(&key),
                    })
                }
                Err(Unread::Why(why)) => Err(refuse(why)),
            }
        }
    }
}

/// A part or assembly open in this engine with this link: by its file, else
/// its uid (the file first: versions of one part share a uid).
fn open_here<'a>(docs: &'a BTreeMap<DocId, Doc>, part: &PartLink) -> Option<&'a Doc> {
    if let Some(path) = &part.path
        && let Some(o) = docs
            .values()
            .find(|o| o.path.as_deref().is_some_and(|at| same_file(at, path)))
    {
        return Some(o);
    }
    if part.path.as_ref().is_some_and(|p| p.is_file()) {
        return None;
    }
    let uid = part.uid.as_ref()?;
    docs.values().find(|o| &o.uid == uid)
}

/// Finds every component's part: its result up to date with the part open
/// in this engine or its file, and where a part that moved is now: its file
/// as last known, an open part with its uid, a file of its name next to the
/// assembly. Its own file before a uid: every version of one part shares its
/// uid, so a uid alone would take whichever version is open. A result sent
/// live stays until the part closes. What is not found is missing. Nothing
/// here is an undo step.
pub fn load_parts(docs: &BTreeMap<DocId, Doc>, reads: &crate::algo::Reads, d: &mut Doc) {
    let within: Vec<PathBuf> = d.path.clone().into_iter().collect();
    load_within(docs, reads, d, &within);
}

/// [`load_parts`], `within` the assemblies being read on the way here: one
/// of them met again is a loop made outside the app (two files each using
/// the other), and is missing rather than read for ever.
fn load_within(
    docs: &BTreeMap<DocId, Doc>,
    reads: &crate::algo::Reads,
    d: &mut Doc,
    within: &[PathBuf],
) {
    own::settle(d);
    let near = d.path.as_deref().and_then(Path::parent).map(Path::to_owned);
    // a flexible use reads what the others do, saying it is one; its own is
    // made of that at the end
    let flexed: BTreeSet<String> = components(d)
        .filter(|(_, c)| c.part.flexible.is_some())
        .map(|(_, c)| c.part.shared_key())
        .collect();
    let links: Vec<(ObjectId, PartLink)> = components(d)
        .map(|(id, c)| {
            let mut link = c.part.clone();
            link.flexible = None;
            (id, link)
        })
        .collect();
    // each different one read, side by side: a big assembly waited for one
    // file after another and one script after another
    let mut seen = BTreeSet::new();
    let wanted: Vec<(&PartLink, Option<Arc<Published>>)> = links
        .iter()
        .filter(|(_, link)| seen.insert(link.key()))
        .map(|(_, link)| (link, state(d).parts.get(&link.key()).cloned()))
        .collect();
    let subs = Subs::of(std::mem::take(&mut state_mut(d).subs));
    let found = crate::side_by_side::side_by_side(wanted.len(), &|k| {
        let (link, held) = &wanted[k];
        // one it keeps in its own file is nowhere else
        let near = near
            .as_deref()
            .filter(|_| !link.path.as_deref().is_some_and(asm::kept_inside));
        let mut within = within.to_vec();
        let marked;
        let link = match flexed.contains(&link.key()) {
            true => {
                marked = PartLink {
                    flexible: Some(OWN.into()),
                    ..(*link).clone()
                };
                &marked
            }
            false => *link,
        };
        find_part(docs, reads, link, held.as_ref(), near, &subs, &mut within)
    });
    state_mut(d).subs = subs.all();
    let mut found = found.into_iter();
    drop(wanted);
    let mut missing = BTreeSet::new();
    let mut moved: Vec<(ObjectId, PartLink)> = vec![];
    let mut done: BTreeMap<String, Option<PartLink>> = BTreeMap::new();
    for (id, link) in links {
        let key = link.key();
        if let Some(seen) = done.get(&key) {
            match seen {
                Some(to) if to.key() != key => moved.push((id, to.clone())),
                Some(_) => {}
                None => {
                    missing.insert(key);
                }
            }
            continue;
        }
        let held = state(d).parts.get(&key).cloned();
        // (in the order they are met here, each once)
        let found = found.next().flatten();
        let to = match found {
            Some(p) => {
                let new = link_of(&p);
                let same = held
                    .as_ref()
                    .is_some_and(|h| Arc::ptr_eq(h, &p) || h.versions() == p.versions());
                let new_key = new.key();
                if new_key != key {
                    moved.push((id, new.clone()));
                }
                if !same || new_key != key {
                    state_mut(d).put(new_key, p);
                } else if held.as_ref().is_some_and(|h| p.reads_differently(h)) {
                    // the same bodies, saved since or a name in it changed: no
                    // new generation, the stamp said so the next look need not
                    // read them
                    state_mut(d).parts.insert(new_key, p);
                }
                Some(new)
            }
            None => {
                missing.insert(key.clone());
                None
            }
        };
        done.insert(key, to);
    }
    if !moved.is_empty() {
        d.model.outside(|m| {
            for (id, to) in &moved {
                let _ = m.set(*id, |o| {
                    if let Feature::Component(c) = &mut o.data {
                        c.part.path = to.path.clone();
                        if to.uid.is_some() {
                            c.part.uid = to.uid.clone();
                        }
                        // an argument its script no longer declares goes
                        c.part.arguments = to.arguments.clone();
                    }
                });
            }
        });
    }
    let st = state_mut(d);
    if st.missing != missing {
        st.missing = missing;
        st.generation += 1;
    }
    flexible::flex(d);
    note_names(d);
}

/// A part or assembly as it is now, or none: see [`load_parts`].
fn find_part(
    docs: &BTreeMap<DocId, Doc>,
    reads: &crate::algo::Reads,
    link: &PartLink,
    held: Option<&Arc<Published>>,
    near: Option<&Path>,
    subs: &Subs,
    within: &mut Vec<PathBuf>,
) -> Option<Arc<Published>> {
    // its file gone, where it is now by its uid: a part whose file went to
    // Imbrex (`assembly.found_parts`), before a document
    // of that uid open here, which may be another version of it
    let moved;
    let link = match (&link.path, &link.uid) {
        (path, Some(uid)) if path.as_ref().is_none_or(|p| !p.is_file()) => {
            match reads.found.get(uid) {
                Some(to) => {
                    moved = PartLink {
                        path: Some(to.clone()),
                        ..link.clone()
                    };
                    &moved
                }
                None => link,
            }
        }
        _ => link,
    };
    if let Some(open) = open_here(docs, link) {
        if open.algo {
            return Some(algo_set(
                link,
                held,
                reads,
                &crate::algo::script_in(&open.model.doc),
                |r| crate::algo::published_of(open, &link.arguments, r).map(|(p, _)| p),
            ));
        }
        // an assembly as another of its configurations than it shows
        if open.assembly.is_some()
            && let Some(p) = sub_as(docs, reads, open, link, held.map(|h| &**h), subs, within)
        {
            return Some(p);
        }
        let held = held.map(|h| &**h);
        let mut p = published::of_doc_as(open, link.configuration, held, false);
        flexible::asked_flexibly(&mut p, open, link);
        return Some(Arc::new(p));
    }
    // sent live, by the part's own engine: the set the link names, never one
    // held for it while its own is built (`set_arguments`)
    if let Some(h) = held.filter(|h| h.stamp.is_none() && h.asks(&link.arguments)) {
        return Some(h.clone());
    }
    let mut read = |path: &Path, want_uid: Option<&String>| -> Option<Arc<Published>> {
        // an algorithmic part's file: the set its use names
        if let Some(file) = algo_file(path) {
            if want_uid.is_some_and(|w| *w != file.uid) {
                return None;
            }
            return Some(algo_set(link, held, reads, &file.text.clone(), |r| {
                crate::algo::published_of_file(path, &file, &link.arguments, r).map(|(p, _)| p)
            }));
        }
        let meta = cad_files::read_meta(path).ok().map(|(meta, _)| meta);
        if let Some(meta) = meta.as_ref().filter(|m| m.kind == "assembly") {
            // never the same save and so nothing to read: a part inside it
            // can have changed with its own file untouched
            let read = Reading {
                docs,
                reads,
                held: held.map(|h| &**h),
                want_uid,
                asked: link.configuration,
                link: Some(link),
            };
            return read_sub(read, subs, within, path, &meta.stamp);
        }
        // the same save as held: nothing to read
        if let (Some(h), Some(meta)) = (held, &meta)
            && h.stamp.as_deref() == Some(meta.stamp.as_str())
            && h.path.as_deref() == Some(path)
        {
            return Some(h.clone());
        }
        let p = published::of_file_as(path, link.configuration, held.map(|h| &**h), false).ok()?;
        if let (Some(want), Some(uid)) = (want_uid, &p.uid)
            && want != uid
        {
            return None;
        }
        Some(Arc::new(p))
    };
    if let Some(path) = link.path.as_deref().filter(|p| p.is_file())
        && let Some(p) = read(path, link.uid.as_ref())
    {
        return Some(p);
    }
    // beside the assembly by its name: a part's file, an assembly's, or one
    // saved before each kind had its own extension
    let near = near?;
    [
        cad_brand::PART_EXT,
        cad_brand::ASSEMBLY_EXT,
        cad_brand::STORE_EXT,
        cad_brand::ALGO_EXT,
    ]
    .into_iter()
    .map(|x| near.join(format!("{}.{x}", link.label)))
    .find(|p| p.is_file())
    .and_then(|beside| read(&beside, None))
}

/// The script an algorithmic part's file holds; none: the file is another
/// kind.
fn algo_file(path: &Path) -> Option<crate::algo::ScriptFile> {
    crate::algo::script_at(path).ok()
}

/// An algorithmic part's set as its use names it: what is
/// held where it is that set of the same script, never built again; else
/// `build` (the open part's, or its file's). A set that fails stays as the
/// use last built it (what `set_arguments` held for it), else nothing, and
/// says where and why, so the use is not missing and its mates stay.
fn algo_set(
    link: &PartLink,
    held: Option<&Arc<Published>>,
    reads: &crate::algo::Reads,
    script: &str,
    build: impl FnOnce(&crate::algo::Reads) -> Result<Published, RpcError>,
) -> Arc<Published> {
    let stamp = crate::algo::text_stamp(script);
    if let Some(h) = held
        && let Some(a) = &h.algo
        && a.stamp == stamp
        && a.asked == link.arguments
    {
        return h.clone();
    }
    match build(reads) {
        Ok(p) => Arc::new(p),
        Err(err) => {
            let mut p = held.map(|h| (**h).clone()).unwrap_or_else(|| Published {
                label: link.label.clone(),
                path: link.path.clone(),
                uid: link.uid.clone(),
                ..Default::default()
            });
            p.stamp = Some(String::new());
            // its part number and description the set's, as far as the
            // script says them: its BOM line is that set's
            p.properties.clear();
            Arc::new(p.with_set(published::PublishedSet {
                stamp,
                asked: link.arguments.clone(),
                set: crate::algo::failed_use(script, &link.arguments, reads, &err),
            }))
        }
    }
}

/// The sub-assemblies an assembly keeps read, while several are read side by
/// side: each taken out by whoever reads it, and put back.
#[derive(Default)]
struct Subs(std::sync::Mutex<BTreeMap<String, Box<Doc>>>);

impl Subs {
    fn of(all: BTreeMap<String, Box<Doc>>) -> Subs {
        Subs(std::sync::Mutex::new(all))
    }

    fn all(self) -> BTreeMap<String, Box<Doc>> {
        let all = self.0.into_inner();
        all.unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn held(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Box<Doc>>> {
        let held = self.0.lock();
        held.unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn take(&self, key: &str) -> Option<Box<Doc>> {
        self.held().remove(key)
    }

    fn keep(&self, key: String, doc: Box<Doc>) {
        self.held().insert(key, doc);
    }
}

/// What [`read_sub`] reads with.
struct Reading<'a> {
    docs: &'a BTreeMap<DocId, Doc>,
    reads: &'a crate::algo::Reads,
    /// What the user of it holds now: a body of the same version is kept.
    held: Option<&'a Published>,
    want_uid: Option<&'a String>,
    /// Which of its own configurations its user names (none: its default).
    asked: Option<cad_core::ids::ConfigurationId>,
    /// The use it is read for.
    link: Option<&'a PartLink>,
}

/// Which of an assembly document's configurations a use naming `asked`
/// is, when that is not the one it shows: the one named where it has it,
/// else its default.
fn other_configuration(
    doc: &Doc,
    asked: Option<cad_core::ids::ConfigurationId>,
) -> Option<cad_core::ids::ConfigurationId> {
    let all = doc.model.configurations();
    if !all.many() {
        return None;
    }
    let want = asked
        .filter(|id| all.get(*id).is_some())
        .unwrap_or(all.default);
    (want != all.showing).then_some(want)
}

/// Shows configuration `want` in a document nothing else holds (a
/// sub-assembly read for its user), outside its history.
fn show_apart(doc: &mut Doc, want: cad_core::ids::ConfigurationId) {
    doc.model.outside(|m| {
        let _ = m.show_configuration(want);
        apply_uses(m);
    });
}

/// A sub-assembly open in this engine, as the configuration of it a link
/// names when that is not the one it shows: a copy of
/// its document shown as that configuration, its parts found, solved and
/// published, kept among `subs` for what it holds. None: as it shows.
fn sub_as(
    docs: &BTreeMap<DocId, Doc>,
    reads: &crate::algo::Reads,
    open: &Doc,
    link: &PartLink,
    held: Option<&Published>,
    subs: &Subs,
    within: &mut Vec<PathBuf>,
) -> Option<Arc<Published>> {
    let want = other_configuration(open, link.configuration)?;
    if let Some(path) = &open.path
        && within.iter().any(|p| same_file(p, path))
    {
        return None;
    }
    let key = link.key();
    let was = subs.take(&key);
    let doc = shown_apart_as(docs, reads, open, want, was, within);
    let mut p = publish(&doc, held);
    flexible::asked_flexibly(&mut p, &doc, link);
    p.configuration = link.configuration;
    p.used = Some(want);
    subs.keep(key, doc);
    Some(Arc::new(p))
}

/// A copy of an assembly open in this engine shown as its configuration
/// `want`, outside the open one and its history: what the open one holds
/// first, then what the copy made before (`was`) held, the rest found
/// among the documents open here or read from their files, and solved.
fn shown_apart_as(
    docs: &BTreeMap<DocId, Doc>,
    reads: &crate::algo::Reads,
    open: &Doc,
    want: cad_core::ids::ConfigurationId,
    was: Option<Box<Doc>>,
    within: &mut Vec<PathBuf>,
) -> Box<Doc> {
    let mut doc = Box::new(Doc::new(DocId(0), &open.label));
    doc.uid = open.uid.clone();
    doc.path = open.path.clone();
    doc.data = open.data.clone();
    doc.model = Model::of(open.model.doc.clone());
    doc.assembly = Some(State::default());
    {
        let st = state_mut(&mut doc);
        st.parts = state(open).parts.clone();
        if let Some(mut was) = was {
            let old = state_mut(&mut was);
            for (k, p) in std::mem::take(&mut old.parts) {
                st.parts.entry(k).or_insert(p);
            }
            st.subs = std::mem::take(&mut old.subs);
        }
    }
    show_apart(&mut doc, want);
    if let Some(path) = &open.path {
        within.push(path.clone());
    }
    load_within(docs, reads, &mut doc, within);
    if open.path.is_some() {
        within.pop();
    }
    solve(&mut doc, true);
    doc
}

/// `open`, an assembly, solved as its configuration `asked` in a copy of its
/// own, for a picture of it; none where it shows that one.
pub(crate) fn apart_as(
    docs: &BTreeMap<DocId, Doc>,
    reads: &crate::algo::Reads,
    open: &Doc,
    asked: cad_core::ids::ConfigurationId,
) -> Option<Box<Doc>> {
    let want = other_configuration(open, Some(asked))?;
    let copy = shown_apart_as(docs, reads, open, want, None, &mut vec![]);
    Some(copy)
}

/// An assembly open in this engine as configuration `asked` of it (none:
/// its default), for a drawing's view of it: `Some` with
/// the configuration when that is not the one it shows, the copy kept in
/// `kept` under it and made again only when the assembly or what it holds
/// changed since; `None` when it shows that one, and is drawn as it is.
pub(crate) fn drawn_as(
    docs: &BTreeMap<DocId, Doc>,
    reads: &crate::algo::Reads,
    doc: DocId,
    asked: Option<cad_core::ids::ConfigurationId>,
    kept: &mut BTreeMap<(DocId, cad_core::ids::ConfigurationId), ((u64, u64), Box<Doc>)>,
) -> Option<cad_core::ids::ConfigurationId> {
    let open = docs.get(&doc).filter(|d| d.assembly.is_some())?;
    let want = other_configuration(open, asked)?;
    let stamp = (open.model.doc.version(), state(open).generation);
    if let Some((s, copy)) = kept.get_mut(&(doc, want))
        && *s == stamp
    {
        // what the assembly was sent of its parts since (a part's engine
        // sends the configurations a drawing shows it as), and what it read
        // from files saved since (one only it uses, changed and saved), read
        // again and solved
        let was = state(copy).generation;
        let sent: Vec<(String, Arc<Published>)> = state(open)
            .parts
            .iter()
            .filter(|(k, p)| {
                state(copy)
                    .parts
                    .get(*k)
                    .is_none_or(|h| !Arc::ptr_eq(h, p) && h.versions() != p.versions())
            })
            .map(|(k, p)| (k.clone(), p.clone()))
            .collect();
        for (k, p) in sent {
            state_mut(copy).put(k, p);
        }
        let within: Vec<PathBuf> = open.path.iter().cloned().collect();
        load_within(docs, reads, copy, &within);
        if state(copy).generation != was {
            solve(copy, true);
        }
        return Some(want);
    }
    let was = kept.remove(&(doc, want)).map(|(_, d)| d);
    let copy = shown_apart_as(docs, reads, open, want, was, &mut vec![]);
    kept.insert((doc, want), (stamp, copy));
    Some(want)
}

/// A sub-assembly's result from its file, as it is now: the document read
/// (again only when its file was saved since), its own parts found, solved
/// on its own where anything it holds changed, and published. None: it is
/// one of the assemblies being read on the way here, or cannot be read.
fn read_sub(
    read: Reading,
    subs: &Subs,
    within: &mut Vec<PathBuf>,
    path: &Path,
    stamp: &str,
) -> Option<Arc<Published>> {
    if within.iter().any(|p| same_file(p, path)) {
        return None;
    }
    // each configuration of it used is a document of its own
    let key = match read.asked {
        Some(c) => format!("{}#{}", path.display(), c.0),
        None => path.display().to_string(),
    };
    let was = subs.take(&key);
    let mut doc = match was {
        Some(doc) if doc.stamp.as_deref() == Some(stamp) => doc,
        was => {
            let file = cad_files::read(path).ok()?;
            let mut doc = Box::new(crate::files::from_version(DocId(0), file, path).ok()?);
            doc.assembly.as_ref()?;
            // what it held stays: results sent live, and bodies not read again
            if let Some(mut was) = was {
                let (old, new) = (state_mut(&mut was), state_mut(&mut doc));
                new.parts = std::mem::take(&mut old.parts);
                new.subs = std::mem::take(&mut old.subs);
                new.generation = old.generation + 1;
            }
            doc
        }
    };
    if let Some(want) = read.want_uid
        && *want != doc.uid
    {
        subs.keep(key, doc);
        return None;
    }
    // as the configuration its user names, where it was saved showing another
    if let Some(want) = other_configuration(&doc, read.asked) {
        show_apart(&mut doc, want);
    }
    within.push(path.to_owned());
    load_within(read.docs, read.reads, &mut doc, within);
    within.pop();
    if state(&doc).seen != Some((doc.model.doc.version(), state(&doc).generation)) {
        solve(&mut doc, true);
    }
    let mut p = publish(&doc, read.held);
    if let Some(link) = read.link {
        flexible::asked_flexibly(&mut p, &doc, link);
    }
    p.configuration = read.asked;
    p.stamp = Some(stamp.to_owned());
    subs.keep(key, doc);
    Some(Arc::new(p))
}

/// The lasting id of a body as a sub-assembly publishes it: its upper half
/// says which part placed where it is, through every level ([`same_component`]),
/// its lower half which of that part's bodies.
fn body_id(component: &str, body: u64, nested: bool) -> u64 {
    let hash = |text: String| xxhash_rust::xxh3::xxh3_64(text.as_bytes());
    if nested {
        (hash(format!("{component}/{:x}", body >> 32)) << 32) | (body & 0xffff_ffff)
    } else {
        (hash(component.to_owned()) << 32) | (hash(format!("{body:x}")) & 0xffff_ffff)
    }
}

/// The part that body `id` of `p`, a sub-assembly, is of, and the components
/// that place it there, from `p` down to the part's own.
pub(crate) fn placed_by(p: &Published, id: u64) -> Option<(&PartLink, Vec<&str>)> {
    let mut before = p.bodies.iter().position(|b| b.id == id)?;
    let mut list = p.inner.as_deref()?;
    let mut through = vec![];
    loop {
        let c = list.iter().find(|c| {
            let here = before < c.bodies as usize;
            if !here {
                before -= c.bodies as usize;
            }
            here
        })?;
        through.push(c.name.as_str());
        match &c.sub {
            Some(sub) => list = sub,
            None => return Some((&c.part, through)),
        }
    }
}

/// What body `body` of a part is called where the components `through` place
/// it ([`placed_by`]); by none, as the part calls it.
pub(crate) fn body_through(through: &[&str], body: u64) -> u64 {
    (through.iter().rev().enumerate()).fold(body, |id, (k, c)| body_id(c, id, k > 0))
}

/// Whether two of a sub-assembly's bodies are of one part placed once.
fn same_component(a: u64, b: u64) -> bool {
    a >> 32 == b >> 32
}

/// What a component's mesh calls a body: unique in it, a sub-assembly's parts
/// having alike names of their own.
pub fn mesh_body(b: &PublishedBody) -> ObjectName {
    ObjectName(format!("{:x}", b.id))
}

/// What a component's instance number counts among: the uses of its part,
/// or of its one body of the part.
fn use_key(c: &Component) -> String {
    match &c.body {
        Some(b) => format!("{}/{b}", c.part.shared_key()),
        None => c.part.shared_key(),
    }
}

/// What a component leaves out of its part's mesh: what is hidden in this
/// use, and for one body of the part every other body,
/// structurally, never a Hide the user undoes.
fn shown_hidden(c: &Component, held: Option<&Published>) -> Vec<HiddenItem> {
    let mut out = c.hidden.clone();
    if let (Some(body), Some(p)) = (&c.body, held) {
        out.extend(
            p.bodies
                .iter()
                .filter(|b| &b.name != body)
                .map(|b| HiddenItem {
                    path: vec![],
                    body: Some(b.name.clone()),
                }),
        );
    }
    out
}

/// A body component's body its part no longer has, in the configuration it
/// uses: its name as the assembly last called it (the component's label).
fn missing_body(c: &Component, held: Option<&Published>) -> Option<String> {
    let (body, p) = (c.body.as_ref()?, held?);
    (!p.bodies.iter().any(|b| &b.name == body)).then(|| body.to_string())
}

/// A body component whose body its part now says is a piece of it, not a
/// part of its own.
fn piece(c: &Component, held: Option<&Published>) -> bool {
    let (Some(body), Some(p)) = (c.body.as_ref(), held) else {
        return false;
    };
    p.bodies
        .iter()
        .any(|b| &b.name == body && b.role != BodyRole::Own)
}

/// A part's bodies for the tree, where it has more than one.
fn own_bodies(p: &Published) -> Vec<ComponentBody> {
    if p.inner.is_some() || p.bodies.len() < 2 {
        return vec![];
    }
    p.bodies.iter().map(body_row).collect()
}

fn body_row(b: &PublishedBody) -> ComponentBody {
    ComponentBody {
        name: b.name.clone(),
        label: b.label.clone(),
        surface: b.kind == "surface",
        own: b.role == BodyRole::Own,
    }
}

/// The bodies of `held` asked to go in alone, each
/// by its name: only a body that is its own part does.
fn own_parts_asked(
    held: &Published,
    asked: &[ObjectName],
) -> Result<Vec<(ObjectName, String)>, RpcError> {
    let mut out = vec![];
    for name in asked {
        match held.bodies.iter().find(|b| &b.name == name) {
            Some(b) if b.role == BodyRole::Own => out.push((b.name.clone(), b.label.clone())),
            Some(b) if b.kind == "surface" => {
                return Err(refuse(words::A_SURFACE_BODY_CANNOT_BE_A));
            }
            Some(b) => {
                return Err(refuse(words::body_is_a_piece_of_part(
                    &b.label,
                    &held.label,
                )));
            }
            None => return Err(refuse(words::label_has_no_such_body(&held.label))),
        }
    }
    Ok(out)
}

/// Whether `held` has solid bodies that are pieces of it:
/// what Split Part leaves of it stays a component, holding them.
fn has_pieces(held: &Published) -> bool {
    held.bodies
        .iter()
        .any(|b| b.kind != "surface" && b.role == BodyRole::Part)
}

/// The bodies of a component's mesh that `hidden` leaves out. A sub-assembly's
/// lie in the order of what is in it, each component's count of them saying
/// where its stop.
fn hidden_in_mesh(p: &Published, hidden: &[HiddenItem]) -> Vec<ObjectName> {
    fn walk(
        inner: &[InnerComponent],
        bodies: &mut std::slice::Iter<'_, PublishedBody>,
        path: &mut Vec<ObjectName>,
        hidden: &[HiddenItem],
        out: &mut Vec<ObjectName>,
    ) {
        for c in inner {
            path.push(c.name.clone());
            match &c.sub {
                Some(sub) => walk(sub, bodies, path, hidden, out),
                None => {
                    for b in bodies.by_ref().take(c.bodies as usize) {
                        if is_hidden(hidden, path, Some(&b.name)) {
                            out.push(mesh_body(b));
                        }
                    }
                }
            }
            path.pop();
        }
    }
    let mut out = vec![];
    match &p.inner {
        Some(inner) => walk(inner, &mut p.bodies.iter(), &mut vec![], hidden, &mut out),
        None => {
            for b in &p.bodies {
                if is_hidden(hidden, &[], Some(&b.name)) {
                    out.push(mesh_body(b));
                }
            }
        }
    }
    out
}

/// What a component starts with as it goes in: whether it shows, and what in
/// it is hidden, taken from what is hidden in what it is now (`hidden_now`, a
/// part open in a tab, else what its file says). Nothing links them after this.
/// A part with every body hidden is the component hidden, so its row's eye
/// brings it back.
fn hidden_at_insert(p: &Published, hidden_now: Option<Vec<ObjectName>>) -> (bool, Vec<HiddenItem>) {
    if let Some(inner) = &p.inner {
        // one with display states shows its default, which the app applies
        // as it draws it, as a part's
        if p.display_states.is_some() {
            return (true, vec![]);
        }
        return (true, asm::hidden_inside(inner));
    }
    let names = hidden_now.unwrap_or_else(|| p.hidden.clone());
    let hidden: Vec<&PublishedBody> = p
        .bodies
        .iter()
        .filter(|b| names.contains(&b.name))
        .collect();
    if !p.bodies.is_empty() && hidden.len() == p.bodies.len() {
        return (false, vec![]);
    }
    let items = hidden
        .into_iter()
        .map(|b| HiddenItem {
            path: vec![],
            body: Some(b.name.clone()),
        })
        .collect();
    (true, items)
}

/// Hides in every component of `d`, a new assembly, what one inserted by hand
/// starts with hidden.
pub(crate) fn hide_as_inserted(d: &mut Doc) {
    let of = |o: &cad_model::Object<Feature>| {
        let Feature::Component(c) = &o.data else {
            return None;
        };
        let published = state(d).parts.get(&c.part.key())?;
        let (shows, hidden) = hidden_at_insert(published, None);
        (!shows || !hidden.is_empty()).then_some((shows, hidden))
    };
    let order = d.model.doc.order().to_vec();
    let found: Vec<_> = (order.into_iter())
        .filter_map(|id| Some((id, of(d.model.doc.get(id)?)?)))
        .collect();
    for (id, (shows, hidden)) in found {
        let _ = d.model.set(id, |o| {
            o.visible &= shows;
            if let Feature::Component(c) = &mut o.data {
                c.hidden = hidden;
            }
        });
    }
}

/// What an assembly publishes as it is now (`published`): every component's
/// bodies moved to where it sits, element ids and all, and what is in it. A
/// body keeps a lasting id of its own, so one part placed twice is two bodies
/// and a mate finds again the one it took; and a version made of what it
/// came from and where, so what did not move is the same version, its mesh
/// and bytes not made again. One in `held` of that version is taken as it is.
pub fn publish(d: &Doc, held: Option<&Published>) -> Published {
    use cad_protocol::methods::drawing::PublishedHole;
    use cad_protocol::methods::part::MeshOf;
    /// A body to place: its component's place in the list, what it is, where.
    struct Wanted<'a> {
        at: usize,
        id: u64,
        version: String,
        body: &'a PublishedBody,
        matrix: cad_occt::Matrix,
        mesh_of: MeshOf,
    }
    let st = state(d);
    let mut inner = vec![];
    let mut holes = vec![];
    let mut wanted: Vec<Wanted> = vec![];
    for (id, c) in components(d) {
        let o = d.model.doc.get(id).expect("listed");
        // suppressed, in the configuration showing or with its own flag: listed for the tree above, no bodies
        let suppressed = o.left_out || is_suppressed(d, id, c);
        let key = c.part.key();
        let part = st.parts.get(&key).filter(|_| !st.missing.contains(&key));
        let matrix = matrix_of(&c.placement);
        // one body of its part: that body alone
        let only = |b: &&PublishedBody| c.body.as_ref().is_none_or(|x| &b.name == x);
        let drawn = part.filter(|_| !suppressed);
        if let Some(p) = drawn {
            let one = c.body.as_ref().map(|_| p.bodies.iter().find(only));
            holes.extend(
                (p.holes.iter().flatten())
                    .filter(|h| one.is_none_or(|b| b.is_some_and(|b| b.id == h.body)))
                    .map(|h| PublishedHole {
                        body: body_id(&o.name, h.body, p.inner.is_some()),
                        ..h.clone()
                    }),
            );
        }
        for b in drawn.iter().flat_map(|p| &p.bodies).filter(only) {
            let place: Vec<u64> = matrix.iter().map(|x| x.to_bits()).collect();
            let fast = c.mesh == asm::MeshLevel::Fast;
            let of = format!(
                "{}/{}/{place:x?}{}",
                o.name,
                b.version,
                if fast { "/fast" } else { "" }
            );
            // the part's own body, through a sub-assembly's use of it
            let mesh_of = match &b.mesh_of {
                Some(m) => MeshOf {
                    version: m.version.clone(),
                    at: after(&matrix, &m.at),
                    fast: m.fast || fast,
                },
                None => MeshOf {
                    version: b.version.clone(),
                    at: matrix,
                    fast,
                },
            };
            wanted.push(Wanted {
                at: inner.len(),
                id: body_id(&o.name, b.id, part.is_some_and(|p| p.inner.is_some())),
                version: format!("s{:x}", xxhash_rust::xxh3::xxh3_128(of.as_bytes())),
                body: b,
                matrix,
                mesh_of,
            });
        }
        let mut link = c.part.clone();
        link.missing = st.missing.contains(&key);
        link.inside = crate::inside::is_own(d, link.path.as_deref());
        inner.push(InnerComponent {
            name: ObjectName(o.name.clone()),
            label: o.label.clone(),
            instance: c.instance,
            part: link,
            placement: c.placement,
            bodies: 0,
            sub: part.and_then(|p| p.inner.as_deref()).map(|inner| {
                if suppressed {
                    cad_core::assembly::emptied(inner)
                } else {
                    inner.to_vec()
                }
            }),
            own_bodies: match &c.body {
                Some(_) => vec![],
                None => part.map(|p| own_bodies(p)).unwrap_or_default(),
            },
            visible: o.visible,
            hidden: c.hidden.clone(),
            suppressed,
            seed: c.pattern.as_ref().map(|p| p.seed.clone()),
        });
    }
    let kept: BTreeMap<&str, &PublishedBody> = held
        .iter()
        .flat_map(|h| &h.bodies)
        .map(|b| (b.version.as_str(), b))
        .collect();
    // on the pool: moving is cheap, but a big sub-assembly has many
    let placed: Vec<(usize, Option<PublishedBody>)> = wanted
        .par_iter()
        .map(|w| {
            let body = kept.get(w.version.as_str()).map_or_else(
                || {
                    // a rigid motion: only a matrix that is not one fails, and
                    // that body is left out and said in the count of bodies
                    let shape = cad_topo::moved(0, "", &w.body.shape, w.matrix, false).ok()?;
                    Some(PublishedBody {
                        role: Default::default(),
                        mesh_of: Some(w.mesh_of.clone()),
                        id: w.id,
                        name: w.body.name.clone(),
                        label: w.body.label.clone(),
                        version: w.version.clone(),
                        kind: w.body.kind.clone(),
                        shape,
                        // an assembly's own drawing lays nothing flat
                        flat: None,
                        material: w.body.material.clone(),
                        finish: w.body.finish.clone(),
                        from: w.body.from.clone(),
                    })
                },
                |b| {
                    Some(PublishedBody {
                        label: w.body.label.clone(),
                        mesh_of: Some(w.mesh_of.clone()),
                        ..(*b).clone()
                    })
                },
            );
            (w.at, body)
        })
        .collect();
    let mut bodies = Vec::with_capacity(placed.len());
    for (at, body) in placed {
        if let Some(body) = body {
            inner[at].bodies += 1;
            bodies.push(body);
        }
    }
    Published {
        roles: Default::default(),
        label: published::part_label(d),
        path: d.path.clone(),
        uid: Some(d.uid.clone()),
        stamp: None,
        bodies,
        inner: Some(inner),
        hidden: vec![],
        // its own display states; its parts' own materials are theirs, in
        // what it shows of each
        display_states: d.data.get("display_states").cloned(),
        exploded: d.data.get(cad_core::exploded::SECTION).cloned(),
        materials: None,
        linked: linked_parts(
            st,
            components(d)
                .map(|(_, c)| &c.part)
                .filter(|l| !st.missing.contains(&l.key())),
        ),
        configuration: None,
        configurations: published::configurations_of(d),
        used: published::showing_of(d),
        built_from: None,
        properties: d.model.doc.variables().property_values(None),
        numbers: Default::default(),
        body_checks: None,
        algo: None,
        interface: crate::interface::Held {
            items: interfaces(d),
            uses: vec![],
        },
        // without those of a part whose file is from before they were kept,
        // read where one is asked of (`drawing_components`)
        holes: Some(holes),
        moves: st.analysis.moves,
        joints: (st.analysis.moves).then(|| Arc::new(flexible::joints_of(d))),
        flexed: None,
    }
}

/// A use's configuration as a `{path, uid}` names it.
type Used = Option<cad_core::ids::ConfigurationId>;

/// Whose key a `{path, uid}` used as configuration `used` is: a part's own
/// key where the assembly holds it, by file, else by uid.
fn held_key(
    st: &State,
    path: &Option<PathBuf>,
    uid: &Option<String>,
    used: Used,
    asked: &Args,
) -> Option<String> {
    if let Some(p) = path {
        let key = PartLink {
            path: Some(p.clone()),
            configuration: used,
            arguments: asked.clone(),
            ..Default::default()
        }
        .key();
        if st.parts.contains_key(&key) {
            return Some(key);
        }
    }
    let uid = uid.as_ref()?;
    st.parts
        .iter()
        .filter(|(_, h)| h.flexed.is_none())
        .find(|(_, h)| h.uid.as_ref() == Some(uid) && h.configuration == used && h.asks(asked))
        .map(|(k, _)| k.clone())
}

/// An algorithmic part's set as a use names it (`PartLink::arguments`).
type Args = BTreeMap<String, Value>;

/// What the assembly holds of a `{path, uid}` used as `used`: itself, else in
/// what it reads of its sub-assemblies.
fn held_of(
    st: &State,
    path: &Option<PathBuf>,
    uid: &Option<String>,
    used: Used,
    asked: &Args,
) -> Option<Arc<Published>> {
    held_key(st, path, uid, used, asked)
        .and_then(|k| st.parts.get(&k).cloned())
        .or_else(|| {
            st.subs
                .values()
                .find_map(|s| held_of(state(s), path, uid, used, asked))
        })
}

/// The sets of the algorithmic part `{path, uid}` other than its defaults
/// that the assembly's components name, at any depth, into `out`.
fn sets_of(d: &Doc, path: &Option<PathBuf>, uid: &Option<String>, out: &mut Vec<Args>) {
    for (_, c) in components(d) {
        let same = match (&c.part.path, path) {
            (Some(a), Some(b)) => same_file(a, b),
            _ => c.part.uid.is_some() && c.part.uid == *uid,
        };
        if same && !c.part.arguments.is_empty() && !out.contains(&c.part.arguments) {
            out.push(c.part.arguments.clone());
        }
    }
    for sub in state(d).subs.values() {
        sets_of(sub, path, uid, out);
    }
}

/// The configurations of the part `{path, uid}` the assembly's components
/// name, at any depth, into `out`.
fn uses_of(d: &Doc, path: &Option<PathBuf>, uid: &Option<String>, out: &mut Vec<Used>) {
    for (_, c) in components(d) {
        let same = match (&c.part.path, path) {
            (Some(a), Some(b)) => same_file(a, b),
            _ => c.part.uid.is_some() && c.part.uid == *uid,
        };
        if same && !out.contains(&c.part.configuration) {
            out.push(c.part.configuration);
        }
    }
    for sub in state(d).subs.values() {
        uses_of(sub, path, uid, out);
    }
}

/// `got` kept wherever the assembly or what it reads holds it, each level
/// its next update takes it from. Whether any did.
fn deliver(
    d: &mut Doc,
    path: &Option<PathBuf>,
    uid: &Option<String>,
    got: &Arc<Published>,
) -> bool {
    let mut any = false;
    // held already, or a use of it that names this configuration (an
    // algorithmic part's, this set)
    let mut uses = vec![];
    uses_of(d, path, uid, &mut uses);
    let asked = got
        .algo
        .as_ref()
        .map(|a| a.asked.clone())
        .unwrap_or_default();
    let mut sets = vec![];
    sets_of(d, path, uid, &mut sets);
    let named = uses.contains(&got.configuration) && (asked.is_empty() || sets.contains(&asked));
    if held_key(state(d), path, uid, got.configuration, &asked).is_some() || named {
        state_mut(d).put(link_of(got).key(), got.clone());
        any = true;
    }
    for sub in state_mut(d).subs.values_mut() {
        any |= deliver(sub, path, uid, got);
    }
    any
}

/// `part_closed`, at every level holding it.
fn close_held(d: &mut Doc, path: &Option<PathBuf>, uid: &Option<String>) {
    // every configuration of it held, and every set
    let mut uses = vec![None];
    uses_of(d, path, uid, &mut uses);
    let mut sets = vec![Args::new()];
    sets_of(d, path, uid, &mut sets);
    let keys: Vec<String> = uses
        .iter()
        .flat_map(|used| sets.iter().map(move |a| (*used, a)))
        .filter_map(|(used, a)| held_key(state(d), path, uid, used, a))
        .collect();
    for key in keys {
        if let Some(h) = state(d).parts.get(&key).cloned() {
            let mut filed = (*h).clone();
            // of no save: the file is read, bodies it holds still kept
            filed.stamp = Some(String::new());
            state_mut(d).parts.insert(key, Arc::new(filed));
        }
    }
    for sub in state_mut(d).subs.values_mut() {
        close_held(sub, path, uid);
    }
}

/// `assembly.part_result`: a part's or sub-assembly's result, from its own
/// engine; a part inside a sub-assembly read from its file goes to that.
pub fn part_result(e: &mut Engine, p: pa::PartResultParams, attachments: Vec<Vec<u8>>) -> Answer {
    asm_of(e, p.doc)?;
    let d = e.doc_mut(p.doc)?;
    let (path, uid) = (p.result.path.clone(), p.result.uid.clone());
    let asked = p
        .result
        .arguments
        .as_ref()
        .and_then(|s| cad_core::algo::use_values(&s.declared, &s.values).ok())
        .unwrap_or_default();
    let held = held_of(state(d), &path, &uid, p.result.configuration, &asked);
    let got = Arc::new(published::from_wire(
        p.result,
        attachments,
        held.as_deref(),
    )?);
    if !deliver(d, &path, &uid, &got) {
        // ahead of its going in: `insert` takes it from here
        state_mut(d).put(link_of(&got).key(), got);
    }
    plain(Value::Null)
}

/// `assembly.part_held`: the versions it holds of a part.
pub fn part_held(e: &mut Engine, p: pa::PartHeldParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    let versions = held_of(state(d), &p.path, &p.uid, p.configuration, &Args::new())
        .map(|h| h.versions())
        .unwrap_or_default();
    // an algorithmic part's sets other than its defaults
    let mut named = vec![];
    sets_of(d, &p.path, &p.uid, &mut named);
    let sets = named
        .into_iter()
        .map(|arguments| pa::HeldSet {
            versions: held_of(state(d), &p.path, &p.uid, None, &arguments)
                .map(|h| h.versions())
                .unwrap_or_default(),
            arguments,
        })
        .collect();
    let mut uses = vec![];
    match p.of {
        // what one of the assembly's configurations uses of it
        Some(of) => {
            for link in links_as(d, Some(of)) {
                let same = match (&link.path, &p.path) {
                    (Some(a), Some(b)) => same_file(a, b),
                    _ => link.uid.is_some() && link.uid == p.uid,
                };
                if same && !uses.contains(&link.configuration) {
                    uses.push(link.configuration);
                }
            }
        }
        None => uses_of(d, &p.path, &p.uid, &mut uses),
    }
    plain(pa::PartHeldResult {
        versions,
        uses,
        sheets: vec![],
        sets,
        flexible: flexible::uses_flexibly(d, &p.path, &p.uid),
    })
}

/// `assembly.part_closed`: the part's tab closed; what was sent of it is no
/// longer the part, its file is, read at the next update.
pub fn part_closed(e: &mut Engine, p: pa::PartHeldParams) -> Answer {
    asm_of(e, p.doc)?;
    close_held(e.doc_mut(p.doc)?, &p.path, &p.uid);
    plain(Value::Null)
}

/// `assembly.found_parts`: where documents whose files
/// moved are now, kept for every assembly here ([`find_part`] reads a link
/// there once its own file is gone). Nothing changes until
/// `assembly.update`.
pub fn found_parts(e: &mut Engine, p: pa::FoundPartsParams) -> Answer {
    asm_of(e, p.doc)?;
    let mut found = (*e.found).clone();
    found.extend(p.found);
    e.found = std::sync::Arc::new(found);
    plain(Value::Null)
}

// ------------------------------------------- an algorithmic part's arguments

/// Whether two links are uses of one part, as [`uses_of`] counts them: by
/// file where both have one, else by uid.
fn same_part(a: &PartLink, b: &PartLink) -> bool {
    match (&a.path, &b.path) {
        (Some(x), Some(y)) => same_file(x, y),
        _ => a.uid.is_some() && a.uid == b.uid,
    }
}

/// A set as [`cad_core::algo::clash`] reads it.
fn declaration_of_set(set: &cad_core::algo::SetUse) -> cad_core::algo::Declaration {
    cad_core::algo::Declaration {
        declared: vec![],
        values: set.values.clone(),
        key: cad_core::algo::key(&set.values),
        base_number: set.base_number.clone(),
        base_description: None,
        part_number: set.part_number.clone(),
        description: set.description.clone(),
        refused: None,
    }
}

/// Why `link`, of the set `set`, cannot be used beside the assembly's other
/// uses of its algorithmic part (but `except`): another set of it comes to
/// the same part number, however the script works it out. None: it may.
fn clashes(
    d: &Doc,
    link: &PartLink,
    set: Option<&published::PublishedSet>,
    except: &[ObjectId],
) -> Option<cad_words::Text> {
    let set = &set?.set;
    let ours = declaration_of_set(set);
    components(d)
        .filter(|(id, c)| {
            !except.contains(id) && same_part(&c.part, link) && c.part.arguments != link.arguments
        })
        .filter_map(|(_, c)| state(d).parts.get(&c.part.key())?.algo.clone())
        .find_map(|other| {
            cad_core::algo::clash(&set.declared, &ours, &declaration_of_set(&other.set))
        })
}

/// The script of the algorithmic part a link names: the part open in this
/// engine, else its file.
fn script_of(docs: &BTreeMap<DocId, Doc>, link: &PartLink) -> Result<String, RpcError> {
    if let Some(open) = open_here(docs, link).filter(|o| o.algo) {
        return Ok(crate::algo::script_in(&open.model.doc));
    }
    let path = link
        .path
        .as_deref()
        .ok_or_else(|| refuse(words::label_has_no_file(&link.label)))?;
    Ok(crate::algo::script_at(path)?.text)
}

/// `assembly.set_arguments`: each component (a seed's
/// copies with it) takes the set, one step. The values are kept regular and
/// those at their default left out, so one set is one key; a value the
/// script refuses is refused, and so is a set that comes to the part number
/// of another set the assembly uses. Where its result is not held, what the
/// use showed is held for it, so a set that fails shows as it last built.
pub fn set_arguments(e: &mut Engine, p: pa::SetArgumentsParams) -> Answer {
    let reads = crate::algo::Reads::of(e);
    let d = asm_of(e, p.doc)?;
    if p.components.is_empty() {
        return Err(refuse(words::WHICH_COMPONENTS));
    }
    not_a_copy(d, &p.components)?;
    let mut uses: Vec<(ObjectId, PartLink)> = vec![];
    for n in &with_copies(d, &p.components) {
        let id = component_id(d, n).ok_or_else(gone)?;
        let Some(Feature::Component(c)) = d.model.doc.get(id).map(|o| &o.data) else {
            return Err(gone());
        };
        if uses
            .first()
            .is_some_and(|(_, first)| !same_part(first, &c.part))
        {
            return Err(refuse(words::SELECT_USES_OF_ONE_ALGORITHMIC_PART));
        }
        uses.push((id, c.part.clone()));
    }
    let Some((_, first)) = uses.first().cloned() else {
        return Err(gone());
    };
    let script = script_of(&e.docs, &first)?;
    // those that follow the assembly's variables, at what they come to now
    let mut given = p.arguments.clone();
    {
        let vars = d.model.doc.variables();
        for (name, text) in &p.expressions {
            let v = vars
                .evaluate(text)
                .map_err(|err| refuse(words::who_why(name, err.text())))?;
            given.insert(name.clone(), serde_json::Value::from(v));
        }
    }
    let declaration = crate::script::declaration(&script, &given, &reads.cancel)
        .map_err(|err| refuse(err.said()))?;
    if declaration.declared.is_empty() {
        return Err(refuse(words::label_has_no_arguments(&first.label)));
    }
    for name in p.expressions.keys() {
        let numeric = declaration
            .declared
            .iter()
            .find(|x| x.name == *name)
            .map(|x| x.kind.numeric());
        match numeric {
            None => {
                return Err(refuse(words::label_has_no_argument_name(
                    &first.label,
                    name,
                )));
            }
            Some(false) => {
                return Err(refuse(words::name_is_not_a_number_so(name)));
            }
            Some(true) => {}
        }
    }
    let asked = cad_core::algo::use_values(&declaration.declared, &given).map_err(refuse)?;
    let link = PartLink {
        arguments: asked.clone(),
        ..first.clone()
    };
    let set = published::PublishedSet {
        stamp: String::new(),
        asked: asked.clone(),
        set: cad_core::algo::SetUse {
            declared: declaration.declared.clone(),
            values: declaration.values.clone(),
            base_number: declaration.base_number.clone(),
            part_number: declaration.part_number.clone(),
            description: declaration.description.clone(),
            failed: None,
        },
    };
    let ids: Vec<ObjectId> = uses.iter().map(|(id, _)| *id).collect();
    if let Some(why) = clashes(d, &link, Some(&set), &ids) {
        return Err(refuse(why));
    }
    // what each use showed, held for its new set until that is built
    let d = e.doc_mut(p.doc)?;
    for (_, was) in &uses {
        let now = PartLink {
            arguments: asked.clone(),
            ..was.clone()
        };
        let st = state_mut(d);
        if !st.parts.contains_key(&now.key())
            && let Some(h) = st.parts.get(&was.key()).cloned()
        {
            st.parts.insert(now.key(), h);
        }
    }
    // the uses named follow the expressions given, and nothing else; their
    // pattern copies follow them as copies do
    let named: Vec<ObjectId> = p
        .components
        .iter()
        .filter_map(|n| component_id(d, n))
        .collect();
    crate::variables::in_step_apart(e, p.doc, pa::SET_ARGUMENTS_STEP, |d, docs, _| {
        for id in &named {
            let unbound: Vec<String> = d
                .model
                .doc
                .get(*id)
                .map(|o| {
                    o.bindings
                        .exprs
                        .keys()
                        .filter(|k| {
                            k.strip_prefix(ARGUMENT)
                                .is_some_and(|n| !p.expressions.contains_key(n))
                        })
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            for path in unbound {
                d.model
                    .bind(*id, &path, None)
                    .map_err(|err| refuse(err.0))?;
            }
            for (name, text) in &p.expressions {
                d.model
                    .bind(*id, &format!("{ARGUMENT}{name}"), Some(text))
                    .map_err(|err| refuse(err.0))?;
            }
        }
        for id in &ids {
            d.model
                .set(*id, |o| {
                    if let Feature::Component(c) = &mut o.data {
                        c.part.arguments = asked.clone();
                    }
                })
                .map_err(|e| refuse(e.text()))?;
        }
        // the sets every other configuration then uses, checked too
        if let Some(why) = clash_anywhere(docs, &reads, d) {
            return Err(refuse(why));
        }
        load_parts(docs, &reads, d);
        solve(d, false);
        Ok(())
    })
}

/// `assembly.update`: up to date with its parts, solved. Not an undo step.
pub fn update(e: &mut Engine, p: pdoc::DocParams) -> Answer {
    asm_of(e, p.doc)?;
    build_used(e, p.doc, None);
    let reads = crate::algo::Reads::of(e);
    let mut d = e.docs.remove(&p.doc).ok_or_else(no_assembly)?;
    load_parts(&e.docs, &reads, &mut d);
    solve(&mut d, true);
    e.docs.insert(p.doc, d);
    finish(e, p.doc, None)
}

// ------------------------------------------------------ its configurations

/// Each component whose part's configuration varies takes the one the
/// assembly's configuration showing says, in the open
/// step: after another is shown, or one is deleted and the default shows.
pub(crate) fn apply_uses(m: &mut Model<Feature>) {
    let here: Vec<(ObjectId, Option<cad_core::ids::ConfigurationId>)> = m
        .configurations()
        .showing()
        .map(|c| c.uses.iter().map(|(o, u)| (*o, *u)).collect())
        .unwrap_or_default();
    for (id, uses) in here {
        let differs = matches!(m.doc.get(id).map(|o| &o.data),
            Some(Feature::Component(c)) if c.part.configuration != uses);
        if differs {
            let _ = m.set(id, |o| {
                if let Feature::Component(c) = &mut o.data {
                    c.part.configuration = uses;
                }
            });
        }
    }
}

/// After the assembly's configuration showing changed, in the open step:
/// its components as that configuration has them, their parts found (one
/// that now uses another configuration of its part reads or builds it),
/// and solved. Nothing for a part.
pub(crate) fn follow_configuration(
    docs: &BTreeMap<DocId, Doc>,
    reads: &crate::algo::Reads,
    d: &mut Doc,
    before: &BTreeMap<ObjectId, Feature>,
) {
    if d.assembly.is_none() {
        return;
    }
    apply_uses(&mut d.model);
    if regular_arguments(docs, reads, d)
        && let Err(e) = sync_copies(d)
    {
        log::warn!(
            "a pattern's copies after its arguments changed: {}",
            e.message
        );
    }
    hold_shown(d, before);
    load_parts(docs, reads, d);
    solve(d, false);
}

/// After the assembly's variables changed, in the open step: refused where
/// two sets of one part would come to one part number in any configuration;
/// else, where the configuration showing changed (`changed`), each component
/// whose arguments follow them made regular, its new set found (read or
/// built), and solved. Nothing for a part, or an assembly none of whose
/// arguments follow a variable.
pub(crate) fn follow_arguments(
    docs: &BTreeMap<DocId, Doc>,
    reads: &crate::algo::Reads,
    d: &mut Doc,
    before: &BTreeMap<ObjectId, Feature>,
    changed: bool,
) -> Result<(), RpcError> {
    if d.assembly.is_none() {
        return Ok(());
    }
    if let Some(why) = clash_anywhere(docs, reads, d) {
        return Err(refuse(why));
    }
    if !changed || !regular_arguments(docs, reads, d) {
        return Ok(());
    }
    // a seed's copies take its set as it now is
    if let Err(e) = sync_copies(d) {
        log::warn!(
            "a pattern's copies after its arguments changed: {}",
            e.message
        );
    }
    hold_shown(d, before);
    load_parts(docs, reads, d);
    solve(d, false);
    Ok(())
}

/// What each use showed (`before`, its feature before the variables
/// changed) held for its new set until that is built, as `set_arguments`
/// holds it: a set that fails shows as the use last built.
fn hold_shown(d: &mut Doc, before: &BTreeMap<ObjectId, Feature>) {
    let moved: Vec<(String, String)> = components(d)
        .filter_map(|(id, c)| {
            let Some(Feature::Component(was)) = before.get(&id) else {
                return None;
            };
            let (was, now) = (was.part.key(), c.part.key());
            (was != now).then_some((was, now))
        })
        .collect();
    let st = state_mut(d);
    for (was, now) in moved {
        if !st.parts.contains_key(&now)
            && let Some(h) = st.parts.get(&was).cloned()
        {
            st.parts.insert(now, h);
        }
    }
}

/// Whether a component's arguments follow any of the assembly's variables.
fn argues_by_variable(d: &Doc, id: ObjectId) -> bool {
    d.model
        .doc
        .get(id)
        .is_some_and(|o| o.bindings.exprs.keys().any(|k| k.starts_with(ARGUMENT)))
}

/// Why the assembly's uses of an algorithmic part cannot all stand: in one
/// of its configurations two sets of one part come to one part number, the
/// arguments that follow variables worked out as that configuration has its
/// variables. None where none clash, and where no argument follows a
/// variable, since every configuration then uses the sets the one showing
/// does, which `clashes` checks as each is set.
fn clash_anywhere(
    docs: &BTreeMap<DocId, Doc>,
    reads: &crate::algo::Reads,
    d: &Doc,
) -> Option<cad_words::Text> {
    let bound: Vec<ObjectId> = components(d)
        .filter(|(id, _)| argues_by_variable(d, *id))
        .map(|(id, _)| id)
        .collect();
    if bound.is_empty() {
        return None;
    }
    let vars = d.model.doc.variables();
    let all = &vars.configurations;
    let each: Vec<(Option<Arc<cad_model::Configuration>>, _)> = if all.many() {
        all.list
            .iter()
            .filter_map(|c| Some((Some(c.clone()), vars.in_configuration(c.id)?)))
            .collect()
    } else {
        vec![(None, vars.clone())]
    };
    // each part's script read once, each set's declaration worked out once
    let mut scripts: Vec<(PartLink, Option<String>)> = vec![];
    type Said = Result<cad_core::algo::Declaration, String>;
    let mut said: BTreeMap<(usize, String), Said> = BTreeMap::new();
    for (config, vars) in &each {
        let mut seen: Vec<(usize, cad_core::algo::Declaration)> = vec![];
        for (id, c) in components(d) {
            if c.pattern.is_some() || config.as_ref().is_some_and(|x| x.left_out.contains(&id)) {
                continue;
            }
            let algo = state(d)
                .parts
                .get(&c.part.key())
                .is_some_and(|p| p.algo.is_some());
            if !algo && !bound.contains(&id) {
                continue;
            }
            let mut given = c.part.arguments.clone();
            if let Some(o) = d.model.doc.get(id) {
                for (path, text) in &o.bindings.exprs {
                    let Some(name) = path.strip_prefix(ARGUMENT) else {
                        continue;
                    };
                    if let Ok(v) = vars.evaluate(text) {
                        given.insert(name.to_owned(), serde_json::Value::from(v));
                    }
                }
            }
            let part = match scripts.iter().position(|(l, _)| same_part(l, &c.part)) {
                Some(i) => i,
                None => {
                    scripts.push((c.part.clone(), script_of(docs, &c.part).ok()));
                    scripts.len() - 1
                }
            };
            let Some(script) = &scripts[part].1 else {
                continue;
            };
            let decl = said
                .entry((part, cad_core::algo::key(&given)))
                .or_insert_with(|| {
                    crate::script::declaration(script, &given, &reads.cancel)
                        .map_err(|e| e.said().english())
                })
                .clone();
            // a use whose arguments follow variables at values its script
            // refuses: refused as `set_arguments` refuses them, naming the use
            let refused = match &decl {
                // the script's own words, in English
                Err(why) => Some(cad_words::Text::verbatim(why.clone())),
                Ok(decl) => cad_core::algo::use_values(&decl.declared, &given).err(),
            };
            if let (Some(why), true) = (&refused, bound.contains(&id)) {
                let who = d
                    .model
                    .doc
                    .get(id)
                    .map(|o| format!("{}<{}>", o.label, c.instance))
                    .unwrap_or_default();
                return Some(match config {
                    Some(x) => words::in_configuration_name_who_why(&x.name, &who, why.clone()),
                    None => words::who_why(&who, why.clone()),
                });
            }
            let Ok(decl) = decl else {
                continue;
            };
            for (other_part, other) in &seen {
                if *other_part != part {
                    continue;
                }
                let named = config.as_ref().map(|c| c.name.as_str());
                if let Some(why) = cad_core::algo::clash_as(&decl.declared, &decl, other, named) {
                    return Some(why);
                }
            }
            seen.push((part, decl));
        }
    }
    None
}

/// Each component's arguments that follow variables made regular against
/// its script's declaration, in the open step: a value at its default not
/// kept, a whole number whole, so a set comes to one key however its values
/// were reached. One its script refuses stays as it is, and its set fails
/// as it is built. Whether any component's arguments follow a variable.
fn regular_arguments(docs: &BTreeMap<DocId, Doc>, reads: &crate::algo::Reads, d: &mut Doc) -> bool {
    let bound: Vec<(ObjectId, PartLink)> = components(d)
        .filter(|(id, _)| {
            d.model
                .doc
                .get(*id)
                .is_some_and(|o| o.bindings.exprs.keys().any(|k| k.starts_with(ARGUMENT)))
        })
        .map(|(id, c)| (id, c.part.clone()))
        .collect();
    for (id, link) in &bound {
        let Ok(script) = script_of(docs, link) else {
            continue;
        };
        let Ok(declared) = crate::script::declaration(&script, &link.arguments, &reads.cancel)
        else {
            continue;
        };
        let Ok(asked) = cad_core::algo::use_values(&declared.declared, &link.arguments) else {
            continue;
        };
        if asked != link.arguments {
            let _ = d.model.set(*id, |o| {
                if let Feature::Component(c) = &mut o.data {
                    c.part.arguments = asked.clone();
                }
            });
        }
    }
    !bound.is_empty()
}

/// The arguments a component whose arguments follow variables takes in each
/// configuration but the one showing: each expression
/// worked out with that configuration's variables and made regular against
/// the arguments its set showing declares, those at their default left out.
/// No script runs. Empty with one configuration, or where none of its
/// arguments follows a variable.
fn arguments_elsewhere(
    d: &Doc,
    st: &State,
    id: ObjectId,
    c: &Component,
) -> Vec<cad_core::assembly::ArgumentsElsewhere> {
    let Some(o) = d.model.doc.get(id) else {
        return vec![];
    };
    let exprs: Vec<(&str, &String)> = o
        .bindings
        .exprs
        .iter()
        .filter_map(|(k, t)| Some((k.strip_prefix(ARGUMENT)?, t)))
        .collect();
    let vars = d.model.doc.variables();
    let all = &vars.configurations;
    if exprs.is_empty() || !all.many() {
        return vec![];
    }
    let Some(declared) = st
        .parts
        .get(&c.part.key())
        .and_then(|p| p.algo.as_ref())
        .map(|a| &a.set.declared)
    else {
        return vec![];
    };
    all.list
        .iter()
        .filter(|x| x.id != all.showing)
        .filter_map(|x| {
            let there = vars.in_configuration(x.id)?;
            let mut given = c.part.arguments.clone();
            for (name, text) in &exprs {
                let v = there.evaluate(text).ok()?;
                given.insert((*name).to_owned(), serde_json::Value::from(v));
            }
            let arguments = cad_core::algo::use_values(declared, &given).ok()?;
            let link = PartLink {
                arguments: arguments.clone(),
                ..c.part.clone()
            };
            let held = st
                .parts
                .get(&link.key())
                .and_then(|p| p.algo.as_ref())
                .map(|a| &a.set);
            Some(cad_core::assembly::ArgumentsElsewhere {
                configuration: x.id,
                arguments,
                part_number: held.and_then(|s| s.part_number.clone()),
                description: held.and_then(|s| s.description.clone()),
            })
        })
        .collect()
}

/// What component `id` (`c`) is in each configuration of the assembly but the
/// one showing, where it is something else there.
fn uses_elsewhere(d: &Doc, id: ObjectId, c: &Component) -> Vec<cad_core::assembly::UseElsewhere> {
    let all = d.model.configurations();
    if !all.many() {
        return vec![];
    }
    // a pattern's copy is as its seed is
    let of = c
        .pattern
        .as_ref()
        .and_then(|p| d.model.doc.by_name(p.seed.as_str()))
        .map_or(id, |seed| seed.id);
    let left_out = |id: ObjectId| d.model.doc.get(id).is_some_and(|o| o.left_out);
    let suppressed = is_suppressed(d, id, c) || left_out(id);
    // its own flag holds in every configuration
    let always = [id, of]
        .iter()
        .any(|x| d.model.doc.get(*x).is_some_and(|o| o.suppressed));
    all.list
        .iter()
        .filter(|x| x.id != all.showing)
        .map(|x| cad_core::assembly::UseElsewhere {
            configuration: x.id,
            suppressed: always || x.left_out.contains(&id) || x.left_out.contains(&of),
            uses: x.uses.get(&of).copied().unwrap_or(c.part.configuration),
        })
        .filter(|u| u.suppressed != suppressed || u.uses != c.part.configuration)
        .collect()
}

/// The expressions a component's arguments follow, by argument.
fn argument_expressions(o: &cad_model::Object<Feature>) -> BTreeMap<String, String> {
    o.bindings
        .exprs
        .iter()
        .filter_map(|(k, t)| Some((k.strip_prefix(ARGUMENT)?.to_owned(), t.clone())))
        .collect()
}

/// `configuration.set_use`: which configuration of its part each component
/// uses, in one of the assembly's configurations (none: the one showing).
pub fn set_use(e: &mut Engine, p: cad_protocol::methods::configuration::SetUseParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    if p.components.is_empty() {
        return Err(refuse(words::WHICH_COMPONENTS));
    }
    not_a_copy(d, &p.components)?;
    let mut ids = vec![];
    // a seed's copies use what it uses
    for n in &with_copies(d, &p.components) {
        let id = component_id(d, n).ok_or_else(gone)?;
        let now = match d.model.doc.get(id).map(|o| &o.data) {
            Some(Feature::Component(c)) => c.part.configuration,
            _ => None,
        };
        ids.push((id, now));
    }
    let uses = p.configuration;
    // used at once where it is the configuration showing that changes
    if p.id.is_none_or(|id| id == d.model.configurations().showing) {
        let links: Vec<PartLink> = ids
            .iter()
            .filter_map(|(id, _)| match d.model.doc.get(*id).map(|o| &o.data) {
                Some(Feature::Component(c)) => Some(PartLink {
                    configuration: uses,
                    ..c.part.clone()
                }),
                _ => None,
            })
            .collect();
        build_open(e, &links);
    }
    let reads = crate::algo::Reads::of(e);
    crate::variables::in_step_apart(e, p.doc, "Use Configuration", |d, docs, _| {
        let mut here = false;
        for (id, now) in &ids {
            here |= d
                .model
                .set_configuration_use(p.id, *id, uses, *now)
                .map_err(|e| refuse(e.0))?;
        }
        if here {
            for (id, _) in &ids {
                d.model
                    .set(*id, |o| {
                        if let Feature::Component(c) = &mut o.data {
                            c.part.configuration = uses;
                        }
                    })
                    .map_err(|e| refuse(e.text()))?;
            }
            load_parts(docs, &reads, d);
            solve(d, false);
        }
        Ok(())
    })
}

/// The components whose part's configuration varies, as the table's rows:
/// what each uses in each of `ids`, and its part's configurations.
pub(crate) fn use_rows(
    d: &Doc,
    ids: &[cad_core::ids::ConfigurationId],
) -> Vec<cad_protocol::methods::configuration::UseRow> {
    let Some(st) = d.assembly.as_ref() else {
        return vec![];
    };
    let all = d.model.configurations();
    let Some(first) = all.list.first() else {
        return vec![];
    };
    components(d)
        .filter(|(id, _)| first.uses.contains_key(id))
        .map(|(id, c)| {
            let o = d.model.doc.get(id).expect("listed");
            cad_protocol::methods::configuration::UseRow {
                component: ObjectName(o.name.clone()),
                label: format!("{}<{}>", o.label, c.instance),
                cells: ids
                    .iter()
                    .map(|x| all.get(*x).and_then(|x| x.uses.get(&id).copied().flatten()))
                    .collect(),
                choices: st
                    .parts
                    .get(&c.part.key())
                    .map(|p| p.configurations.clone())
                    .unwrap_or_default(),
            }
        })
        .collect()
}

// ------------------------------------------------------------ the requests

/// A name from `label` no object has, as FreeCAD names objects; never the
/// assembly's own.
/// What [`fresh_name`] numbers a label's names from.
fn fresh_stem(label: &str) -> String {
    let base: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let base = if base.is_empty() {
        "Component".to_owned()
    } else {
        base
    };
    if base == OWN { format!("{OWN}_") } else { base }
}

fn fresh_name(d: &Doc, label: &str, or: &str) -> String {
    let base: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let base = if base.is_empty() { or.to_owned() } else { base };
    let base = if base == OWN { format!("{OWN}_") } else { base };
    d.model.doc.free_name(&base)
}

/// A free name for a component called `label`.
pub(crate) fn component_name(d: &Doc, label: &str) -> String {
    fresh_name(d, label, "Component")
}

pub fn insert(e: &mut Engine, p: pa::InsertParams) -> Answer {
    asm_of(e, p.doc)?;
    let Taken { published, sub } = take_source(e, p.doc, &p.source)?;
    let part = link_of(&published);
    if let Some(why) = clashes(e.doc(p.doc)?, &part, published.algo.as_ref(), &[]) {
        return Err(refuse(why));
    }
    let label = published.label.clone();
    let (shows, hidden) = hidden_at_insert(&published, p.hidden);
    // its bodies, each a component of its own: each by
    // its name, a solid body the part has
    let bodies = own_parts_asked(&published, &p.bodies)?;
    // its pieces go in with it, as the part, the bodies taken out of it
    // hidden there
    let rest = !bodies.is_empty() && has_pieces(&published);
    let mut hidden = hidden;
    if rest {
        hidden.extend(bodies.iter().map(|(n, _)| HiddenItem {
            path: vec![],
            body: Some(n.clone()),
        }));
    }
    let d = e.doc_mut(p.doc)?;
    let key = part.key();
    if let Some(sub) = sub {
        state_mut(d).subs.insert(key.clone(), sub);
    }
    let same = state(d)
        .parts
        .get(&key)
        .is_some_and(|h| Arc::ptr_eq(h, &published) || h.versions() == published.versions());
    if !same {
        state_mut(d).put(key, published);
    }
    let a = view(d);
    let first = a.components.is_empty();
    let placement = p.placement.unwrap_or_default();
    // what goes in: the part whole, or each body asked for
    let uses: Vec<(Option<ObjectName>, String)> = if bodies.is_empty() {
        vec![(None, label.clone())]
    } else {
        rest.then(|| (None, label.clone()))
            .into_iter()
            .chain(bodies.into_iter().map(|(n, l)| (Some(n), l)))
            .collect()
    };
    let step = match uses.as_slice() {
        [(None, _)] => format!("Insert {label}"),
        [(Some(_), body)] => format!("Insert {body}"),
        many => format!("Insert {} Bodies of {label}", many.len()),
    };
    let mut names = vec![];
    in_step(d, &step, |d| {
        for (k, (body, shown)) in uses.iter().enumerate() {
            let a = view(d);
            let instance = a
                .instances_of(&part, body.as_ref())
                .map(|c| c.instance)
                .max()
                .unwrap_or(0)
                + 1;
            let name = fresh_name(d, shown, "Component");
            // in the order inserted (no bar here: nothing rolls back)
            let at = d.model.doc.order().len();
            let id = d.model.add(
                &name,
                shown,
                Feature::Component(Component {
                    part: part.clone(),
                    instance,
                    placement,
                    // the first in an empty assembly is fixed, the bodies
                    // with it floating, each where it sits in the part
                    fixed: first && k == 0,
                    hidden: if body.is_some() {
                        vec![]
                    } else {
                        hidden.clone()
                    },
                    mesh: Default::default(),
                    pattern: None,
                    body: body.clone(),
                    kept: None,
                }),
                Some(at),
            );
            names.push(ObjectName(name));
            // in the step, so Redo brings it back hidden
            if !shows && body.is_none() {
                d.model
                    .set(id, |o| o.visible = false)
                    .map_err(|e| refuse(e.text()))?;
            }
        }
        solve(d, false);
        Ok(())
    })?;
    // every component made, as a paste answers its copies
    let cancel = e.cancel.clone();
    let d = e.doc_mut(p.doc)?;
    d.rebuild(&cancel);
    plain(pa::AssemblyResult {
        tree: tree(d),
        made: names.first().cloned(),
        copies: if names.len() > 1 { names } else { vec![] },
        verdicts: Default::default(),
        against: vec![],
    })
}

/// The body of its part a mate's side on a component is on, by what the part
/// calls it: by its lasting id where the side keeps one, else by where its
/// element is in the part as it is now. None for the component's planes,
/// origin or the component whole.
fn side_body(held: &Published, side: &Side) -> Option<ObjectName> {
    if side.datum.is_some() || side.element.is_empty() {
        return None;
    }
    if let Some(r) = &side.reference
        && let Some(b) = held.bodies.iter().find(|b| b.id == r.body)
    {
        return Some(b.name.clone());
    }
    let (kind, index) = parse(&ElementName(side.element.clone()))?;
    held.locate(kind, index).map(|(b, _)| b.name.clone())
}

/// The component Split Part… takes and its part as this assembly holds it:
/// a whole part's component, not a pattern's seed or copy.
fn to_split<'a>(
    d: &'a Doc,
    name: &ObjectName,
) -> Result<(ObjectId, &'a Component, Arc<Published>), RpcError> {
    let id = component_id(d, name).ok_or_else(gone)?;
    let Some(Feature::Component(c)) = d.model.doc.get(id).map(|o| &o.data) else {
        return Err(gone());
    };
    if c.body.is_some() {
        return Err(refuse(words::IT_IS_ONE_BODY_ALREADY));
    }
    if c.pattern.is_some() || patterns(d).any(|(_, p)| p.seeds.contains(name)) {
        return Err(refuse(words::A_PATTERNS_SEED_OR_COPY_IS));
    }
    let st = state(d);
    let held = st
        .parts
        .get(&c.part.key())
        .filter(|_| !st.missing.contains(&c.part.key()))
        .cloned()
        .ok_or_else(|| refuse(words::label_is_missing(&c.part.label)))?;
    if held.inner.is_some() {
        return Err(refuse(words::A_SUB_ASSEMBLY_IS_NOT_SPLIT));
    }
    Ok((id, c, held))
}

/// `assembly.split_plan`: what Split Part… would do.
pub fn split_plan(e: &mut Engine, p: pa::SplitPlanParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    let (_, _, held) = to_split(d, &p.component)?;
    // a body that is its own part
    let bodies = held
        .bodies
        .iter()
        .filter(|b| b.role == BodyRole::Own)
        .map(|b| (b.name.clone(), b.label.clone()))
        .collect();
    let mut on = vec![];
    for (id, m) in mates(d) {
        for side in [&m.first, &m.second] {
            if side.component == p.component {
                let o = d.model.doc.get(id).expect("listed");
                on.push((
                    ObjectName(o.name.clone()),
                    o.label.clone(),
                    side_body(&held, side),
                ));
            }
        }
    }
    let rest = held
        .bodies
        .iter()
        .filter(|b| b.kind != "surface" && b.role == BodyRole::Part)
        .map(|b| b.label.clone())
        .collect();
    plain(pa::SplitPlan {
        bodies,
        mates: on,
        rest,
    })
}

/// `assembly.split` (Split Part…): the component replaced
/// by one for each body kept, each where it sat; its mates moved to the body
/// they are on, or waiting where that body is left out.
pub fn split(e: &mut Engine, p: pa::SplitParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    let (old, c, held) = to_split(d, &p.component)?;
    let c = c.clone();
    if p.bodies.is_empty() {
        return Err(refuse(words::AT_LEAST_ONE_BODY_IS_KEPT));
    }
    let kept = own_parts_asked(&held, &p.bodies)?;
    // what is left of it stays, holding its pieces
    let rest = has_pieces(&held);
    let label = d
        .model
        .doc
        .get(old)
        .map(|o| o.label.clone())
        .unwrap_or_default();
    // hidden whole, its bodies' components are too
    let visible = d.model.doc.get(old).is_none_or(|o| o.visible);
    let d = e.doc_mut(p.doc)?;
    let mut made: Vec<(ObjectName, ObjectName)> = vec![];
    in_step(d, &format!("Split {label}"), |d| {
        for (body, shown) in &kept {
            let a = view(d);
            let instance = a
                .instances_of(&c.part, Some(body))
                .map(|x| x.instance)
                .max()
                .unwrap_or(0)
                + 1;
            let name = fresh_name(d, shown, "Component");
            let at = d.model.doc.order().len();
            d.model.add(
                &name,
                shown,
                Feature::Component(Component {
                    part: c.part.clone(),
                    instance,
                    placement: c.placement,
                    fixed: c.fixed,
                    // what the component hid of this body in this use stays
                    // hidden: the body component then shows nothing
                    hidden: c
                        .hidden
                        .iter()
                        .filter(|h| h.path.is_empty() && h.body.as_ref() == Some(body))
                        .cloned()
                        .collect(),
                    mesh: c.mesh,
                    pattern: None,
                    body: Some(body.clone()),
                    kept: None,
                }),
                Some(at),
            );
            if !visible && let Some(id) = component_id(d, &ObjectName(name.clone())) {
                d.model
                    .set(id, |o| o.visible = false)
                    .map_err(|e| refuse(e.text()))?;
            }
            made.push((body.clone(), ObjectName(name)));
        }
        // each mate on it to the body it is on; one on a body left out, or
        // on its planes or origin, to the first (left out, it waits)
        let first = made[0].1.clone();
        let moved: Vec<(ObjectId, Mate)> = mates(d)
            .filter(|(_, m)| m.first.component == p.component || m.second.component == p.component)
            .map(|(id, m)| {
                let mut m = m.clone();
                for side in [&mut m.first, &mut m.second] {
                    if side.component != p.component {
                        continue;
                    }
                    let body = side_body(&held, side);
                    match body.and_then(|b| made.iter().find(|(x, _)| *x == b)) {
                        Some((_, n)) => side.component = n.clone(),
                        // on what stays, it stays
                        None if rest => {}
                        None => side.component = first.clone(),
                    }
                }
                (id, m)
            })
            .collect();
        for (id, m) in moved {
            d.model
                .set(id, |o| o.data = Feature::Mate(m))
                .map_err(|e| refuse(e.text()))?;
        }
        if rest {
            let taken: Vec<HiddenItem> = kept
                .iter()
                .map(|(n, _)| HiddenItem {
                    path: vec![],
                    body: Some(n.clone()),
                })
                .collect();
            d.model
                .set(old, |o| {
                    if let Feature::Component(c) = &mut o.data {
                        c.hidden.extend(taken);
                    }
                })
                .map_err(|e| refuse(e.text()))?;
        } else {
            d.model.remove(old).map_err(|e| refuse(e.text()))?;
        }
        solve(d, false);
        Ok(())
    })?;
    let cancel = e.cancel.clone();
    let d = e.doc_mut(p.doc)?;
    d.rebuild(&cancel);
    let names: Vec<ObjectName> = made.into_iter().map(|(_, n)| n).collect();
    plain(pa::AssemblyResult {
        tree: tree(d),
        made: names.first().cloned(),
        copies: names,
        verdicts: Default::default(),
        against: vec![],
    })
}

/// `assembly.copy` (the app's Paste and Duplicate): another
/// component of what each one asked is, its part or sub-assembly as this
/// assembly holds it (nothing read again), hiding inside what its original
/// hides, shown, floating and with no mates, named and numbered as an insert
/// is. One undo step, or part of the app's transaction.
pub fn copy(e: &mut Engine, p: pa::CopyParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    if p.components.is_empty() {
        return Err(refuse(words::COPY_TAKES_THE_COMPONENTS_TO_COPY));
    }
    if !p.placements.is_empty() && p.placements.len() != p.components.len() {
        return Err(refuse(words::COPY_TAKES_ONE_PLACEMENT_FOR_EACH));
    }
    let mut from: Vec<(String, Component)> = vec![];
    for (i, n) in p.components.iter().enumerate() {
        let id = component_id(d, n).ok_or_else(gone)?;
        let o = d.model.doc.get(id).ok_or_else(gone)?;
        let Feature::Component(c) = &o.data else {
            return Err(gone());
        };
        let mut c = c.clone();
        c.fixed = false;
        // a copy of a pattern's copy is a component of its own
        c.pattern = None;
        if let Some(at) = p.placements.get(i) {
            c.placement = *at;
        }
        from.push((o.label.clone(), c));
    }
    let d = e.doc_mut(p.doc)?;
    let a = view(d);
    let step = match from.as_slice() {
        [(label, _)] => format!("Paste {label}"),
        _ => format!("Paste {} Components", from.len()),
    };
    let made = in_step(d, &step, |d| {
        // numbered on from the last of each part's, as more inserts would be
        let mut last: BTreeMap<String, u32> = BTreeMap::new();
        let mut made = vec![];
        for (label, mut c) in from {
            let n = last.entry(use_key(&c)).or_insert_with(|| {
                a.instances_of(&c.part, c.body.as_ref())
                    .map(|c| c.instance)
                    .max()
                    .unwrap_or(0)
            });
            *n += 1;
            c.instance = *n;
            let name = fresh_name(d, &label, "Component");
            let at = d.model.doc.order().len();
            d.model.add(&name, &label, Feature::Component(c), Some(at));
            made.push(ObjectName(name));
        }
        solve(d, false);
        Ok(made)
    })?;
    let cancel = e.cancel.clone();
    let d = e.doc_mut(p.doc)?;
    d.rebuild(&cancel);
    plain(pa::AssemblyResult {
        tree: tree(d),
        made: made.first().cloned(),
        copies: made,
        verdicts: Default::default(),
        against: vec![],
    })
}

/// The undo step of a change to what shows: nothing to the mates or the solve.
fn view_step_name(shown: bool) -> &'static str {
    if shown {
        asm::SHOW_STEP
    } else {
        asm::HIDE_STEP
    }
}

/// `assembly.set_hidden`: what inside a component shows, in this assembly alone,
/// one undo step where it changes anything. Nothing of the sub-assembly or part
/// it is inside: their files and their tabs stay as they are.
pub fn set_hidden(e: &mut Engine, p: pa::SetHiddenParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    let id = component_id(d, &p.component).ok_or_else(gone)?;
    let is_now = matches!(
        d.model.doc.get(id).map(|o| &o.data),
        Some(Feature::Component(c)) if c.hidden.contains(&p.item)
    );
    let d = e.doc_mut(p.doc)?;
    if is_now == p.hidden {
        return result(d, None);
    }
    in_step(d, view_step_name(!p.hidden), |d| {
        d.model
            .set(id, |o| {
                if let Feature::Component(c) = &mut o.data {
                    c.hidden.retain(|h| *h != p.item);
                    if p.hidden {
                        c.hidden.push(p.item.clone());
                        c.hidden.sort();
                    }
                }
            })
            .map_err(|e| refuse(e.text()))
    })?;
    result(d, None)
}

/// `assembly.set_visible`: whole components hidden or shown, one undo step where
/// it changes anything.
pub fn set_visible(e: &mut Engine, p: pa::SetVisibleParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    let mut ids = vec![];
    for n in &p.components {
        let id = component_id(d, n).ok_or_else(gone)?;
        if d.model.doc.get(id).is_some_and(|o| o.visible != p.visible) {
            ids.push(id);
        }
    }
    let d = e.doc_mut(p.doc)?;
    if ids.is_empty() {
        return result(d, None);
    }
    in_step(d, view_step_name(p.visible), |d| {
        for id in &ids {
            d.model
                .set(*id, |o| o.visible = p.visible)
                .map_err(|e| refuse(e.text()))?;
        }
        Ok(())
    })?;
    result(d, None)
}

/// `assembly.reorder`: components put just after another
/// (none: first) in the timeline the assembly's list is read from, one undo
/// step where it changes anything. Mates and patterns are listed apart, so
/// where they sit among the components does not matter.
pub fn reorder(e: &mut Engine, p: pa::ReorderParams) -> Answer {
    if !p.mates.is_empty() {
        return reorder_mates(e, p);
    }
    let d = asm_of(e, p.doc)?;
    let mut ids = vec![];
    for n in &p.components {
        let id = component_id(d, n).ok_or_else(gone)?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let after = match &p.after {
        Some(n) => Some(component_id(d, n).ok_or_else(gone)?),
        None => None,
    };
    if ids.is_empty() || after.is_some_and(|a| ids.contains(&a)) {
        let d = e.doc_mut(p.doc)?;
        return result(d, None);
    }
    // a no-op leaves no step: tried on a copy of the order first
    let order: Vec<ObjectId> = d.model.doc.order().to_vec();
    let listed: Vec<ObjectId> = order
        .iter()
        .copied()
        .filter(|id| component_id_of(d, *id))
        .collect();
    if cad_core::assembly::moved(&listed, &ids, after.as_ref()) == listed {
        let d = e.doc_mut(p.doc)?;
        return result(d, None);
    }
    let d = e.doc_mut(p.doc)?;
    in_step(d, cad_core::assembly::REORDER_STEP, |d| {
        d.model
            .move_objects(&ids, after)
            .map(|_| ())
            .map_err(|e| refuse(e.text()))
    })?;
    result(d, None)
}

/// `assembly.reorder` of mates: put after another mate, or
/// first, one undo step, solved again: the order is how the tree lists
/// them, and which of two mates holding the same reads redundant follows
/// it.
fn reorder_mates(e: &mut Engine, p: pa::ReorderParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    let mate_id = |n: &ObjectName| -> Result<ObjectId, RpcError> {
        d.model
            .doc
            .by_name(n.as_str())
            .filter(|o| matches!(o.data, Feature::Mate(_)))
            .map(|o| o.id)
            .ok_or_else(|| {
                RpcError::new(ErrorCode::ObjectNotFound, words::THAT_MATE_IS_NO_LONGER_IN)
            })
    };
    let mut ids = vec![];
    for n in &p.mates {
        let id = mate_id(n)?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let after = match &p.after {
        Some(n) => Some(mate_id(n)?),
        None => None,
    };
    let listed: Vec<ObjectId> = mates(d).map(|(id, _)| id).collect();
    if after.is_some_and(|a| ids.contains(&a))
        || cad_core::assembly::moved(&listed, &ids, after.as_ref()) == listed
    {
        let d = e.doc_mut(p.doc)?;
        return result(d, None);
    }
    let d = e.doc_mut(p.doc)?;
    in_step(d, cad_core::assembly::MATE_REORDER_STEP, |d| {
        d.model
            .move_objects(&ids, after)
            .map(|_| ())
            .map_err(|e| refuse(e.text()))?;
        solve(d, false);
        Ok(())
    })?;
    finish(e, p.doc, None)
}

/// Whether `id` is a component.
fn component_id_of(d: &Doc, id: ObjectId) -> bool {
    matches!(
        d.model.doc.get(id).map(|o| &o.data),
        Some(Feature::Component(_))
    )
}

/// `assembly.set_mesh`: how finely components are drawn,
/// one undo step where it changes anything. Nothing is solved or built: the
/// app asks their meshes at it.
pub fn set_mesh(e: &mut Engine, p: pa::SetMeshParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    let mut ids = vec![];
    for n in &p.components {
        let id = component_id(d, n).ok_or_else(gone)?;
        if matches!(
            d.model.doc.get(id).map(|o| &o.data),
            Some(Feature::Component(c)) if c.mesh != p.level
        ) {
            ids.push(id);
        }
    }
    let d = e.doc_mut(p.doc)?;
    if ids.is_empty() {
        return result(d, None);
    }
    in_step(d, cad_core::assembly::MESH_STEP, |d| {
        for id in &ids {
            d.model
                .set(*id, |o| {
                    if let Feature::Component(c) = &mut o.data {
                        c.mesh = p.level;
                    }
                })
                .map_err(|e| refuse(e.text()))?;
        }
        Ok(())
    })?;
    result(d, None)
}

/// `assembly.replace`: components pointed at another part, one step. Where it
/// is the same part in another file (another version of it, or its working
/// copy once it is in Imbrex: one uid), each use stays the use it was: its
/// configuration, its arguments and the one body it takes.
/// Another part is that part whole, as its default.
pub fn replace(e: &mut Engine, p: pa::ReplaceParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    if p.components.is_empty() {
        return Err(refuse(words::REPLACE_TAKES_THE_COMPONENTS_TO_POINT));
    }
    // a pattern's copy named with its seed goes where the seed goes; alone,
    // it is its pattern's to change
    let alone: Vec<&ObjectName> = p
        .components
        .iter()
        .filter(|n| {
            !matches!(d.model.doc.by_name(n.as_str()).map(|o| &o.data),
                Some(Feature::Component(c))
                    if c.pattern.as_ref().is_some_and(|c| p.components.contains(&c.seed)))
        })
        .collect();
    not_a_copy(d, alone)?;
    let mut ids: Vec<ObjectId> = vec![];
    // a seed's copies go to the part it goes to
    for n in &with_copies(d, &p.components) {
        let id = component_id(d, n).ok_or_else(gone)?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    let Taken { published, sub } = take_source(e, p.doc, &p.source)?;
    let part = link_of(&published);
    let same = |was: &PartLink| was.uid.is_some() && was.uid == part.uid;
    let d = e.doc(p.doc)?;
    let uses = |id: &ObjectId| match d.model.doc.get(*id).map(|o| &o.data) {
        Some(Feature::Component(c)) => Some(c),
        _ => None,
    };
    // what a use keeps is not the default just taken: found once it points there
    let kept = ids
        .iter()
        .filter_map(uses)
        .any(|c| same(&c.part) && (c.part.configuration.is_some() || !c.part.arguments.is_empty()));
    let all_same = ids.iter().filter_map(uses).all(|c| same(&c.part));
    if !all_same && let Some(why) = clashes(d, &part, published.algo.as_ref(), &ids) {
        return Err(refuse(why));
    }
    let label = published.label.clone();
    // one that was missing, of a file opened from another program: where that
    // file has it, and which body of it it is
    let mut found: BTreeMap<ObjectId, (Placement, Option<ObjectName>)> = BTreeMap::new();
    if crate::fcstd::has_lost(d)
        && let Some(path) = &part.path
        && let Some(objects) = crate::fcstd::objects_of(e, path)
    {
        let missing = (view(d).components.into_iter())
            .filter(|c| c.part.missing)
            .filter_map(|c| {
                let id = component_id(d, &c.name).filter(|id| ids.contains(id))?;
                Some((id, crate::fcstd::located(d, &c.name, &objects)?))
            });
        found.extend(missing);
    }
    let reads = kept.then(|| crate::algo::Reads::of(e));
    let d = e.doc_mut(p.doc)?;
    if let Some(sub) = sub {
        state_mut(d).subs.insert(part.key(), sub);
    }
    state_mut(d).put(part.key(), published);
    let step = format!("Replace with {label}");
    crate::variables::in_step_apart(e, p.doc, &step, |d, docs, _| {
        for id in &ids {
            d.model
                .set(*id, |o| {
                    if let Feature::Component(c) = &mut o.data {
                        let stays = same(&c.part);
                        // a label the user gave stays; the part's follows it
                        if o.label == c.part.label || (c.body.is_some() && !stays) {
                            o.label = label.clone();
                        }
                        let was = std::mem::replace(&mut c.part, part.clone());
                        if stays {
                            c.part.configuration = was.configuration;
                            c.part.arguments = was.arguments;
                            c.part.flexible = was.flexible;
                        } else {
                            c.body = None;
                            c.kept = None;
                        }
                        if let Some((on, body)) = found.get(id) {
                            c.placement = c.placement.then(on);
                            c.body = body.clone();
                        }
                    }
                })
                .map_err(|e| refuse(e.text()))?;
        }
        if let Some(reads) = &reads {
            load_parts(docs, reads, d);
        }
        solve(d, false);
        Ok(())
    })?;
    finish(e, p.doc, None)
}

pub fn fix(e: &mut Engine, p: pa::FixParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    not_a_copy(d, &p.components)?;
    let mut ids = vec![];
    for n in &p.components {
        ids.push(component_id(d, n).ok_or_else(gone)?);
    }
    let d = e.doc_mut(p.doc)?;
    in_step(d, if p.fixed { "Fix" } else { "Float" }, |d| {
        for id in &ids {
            d.model
                .set(*id, |o| {
                    if let Feature::Component(c) = &mut o.data {
                        c.fixed = p.fixed;
                    }
                })
                .map_err(|e| refuse(e.text()))?;
        }
        solve(d, false);
        Ok(())
    })?;
    finish(e, p.doc, None)
}

/// The component moved as asked, and solved; a fixed one stays. Put at a
/// placement, it is driven there within its mates (`asm::place`), what floats
/// with it coming along only where it cannot go alone; let go of a drag the
/// app solved, everything goes where the app showed it (`others`).
fn move_now(d: &mut Doc, p: &pa::MoveParams) {
    let Some(id) = component_id(d, &p.component) else {
        return;
    };
    let fixed =
        matches!(d.model.doc.get(id).map(|o| &o.data), Some(Feature::Component(c)) if c.fixed);
    // what moves inside a flexible sub-assembly does so where that is fixed too
    let fixed = fixed && p.within.is_empty();
    if let Some(pull) = p.pull {
        if !fixed {
            pull_now(d, id, &p.within, pull);
        }
        return;
    }
    if !fixed {
        if p.others.is_empty() {
            place_now(d, id, &p.within, p.placement);
        } else if !p.within.is_empty() || p.others.iter().any(|o| !o.within.is_empty()) {
            flexible::put(d, p);
        } else {
            let mut at: Vec<(ObjectId, Placement)> = vec![(id, p.placement)];
            at.extend(
                p.others
                    .iter()
                    .filter_map(|o| Some((component_id(d, &o.component)?, o.placement))),
            );
            for (id, to) in at {
                let moves = matches!(d.model.doc.get(id).map(|o| &o.data),
                    Some(Feature::Component(c)) if !c.fixed && !c.placement.near(&to, 1e-10));
                if moves {
                    let _ = d.model.set(id, |o| {
                        if let Feature::Component(c) = &mut o.data {
                            c.placement = to;
                        }
                    });
                }
            }
        }
    }
    solve_with(d, false, Some(id));
}

/// The body a move is of: the component, or what is `within` it where that
/// moves there.
fn moving(
    ids: &[ObjectId],
    bodies: &asm::Bodies,
    id: ObjectId,
    within: &[ObjectName],
) -> Option<usize> {
    let which = ids.iter().position(|x| *x == id)?;
    match within {
        [] => Some(which),
        path => bodies.rider(which, path),
    }
}

/// `id`, or what is `within` it, driven to `to` within its mates (`asm::place`).
fn place_now(d: &mut Doc, id: ObjectId, within: &[ObjectName], to: Placement) {
    let ids: Vec<ObjectId> = components(d).map(|(x, _)| x).collect();
    find_sides(d);
    let a = view(d);
    let Live {
        constraints,
        bodies,
        ..
    } = live(d, &a);
    let Some(which) = moving(&ids, &bodies, id, within) else {
        return;
    };
    let goal = asm::Goal::Place(to);
    let moved = bodies
        .stands(&constraints, which, to)
        .unwrap_or_else(|| bodies.drive(&bodies.placements, &constraints, which, goal));
    place(d, false, &ids, &bodies, &moved);
}

/// A drag's pull: what was grabbed brought as near the pointer's ray as the
/// mates allow (`asm::pull`), only what moves with the component moving.
fn pull_now(d: &mut Doc, id: ObjectId, within: &[ObjectName], pull: pa::Pull) {
    let ids: Vec<ObjectId> = components(d).map(|(x, _)| x).collect();
    let a = view(d);
    let bodies = a.bodies();
    let Some(which) = moving(&ids, &bodies, id, within) else {
        return;
    };
    let kept = state_mut(d)
        .drag
        .as_mut()
        .and_then(|g| g.constraints.take());
    let constraints = kept.unwrap_or_else(|| live(d, &a).constraints);
    let goal = asm::Goal::Ray {
        point: glam::DVec3::from_array(pull.point),
        origin: glam::DVec3::from_array(pull.origin),
        direction: glam::DVec3::from_array(pull.direction),
    };
    let moved = bodies.drive(&bodies.placements, &constraints, which, goal);
    place(d, false, &ids, &bodies, &moved);
    // a pattern's copies go with their seed at every step of the drag
    place_copies(d, false);
    if let Some(g) = state_mut(d).drag.as_mut() {
        g.constraints = Some(constraints);
    }
}

pub fn move_component(e: &mut Engine, p: pa::MoveParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    if component_id(d, &p.component).is_none() {
        return Err(gone());
    }
    not_a_copy(d, [&p.component])?;
    // a turn's undo step is named so
    let name = if p.rotate {
        "Rotate Component"
    } else {
        "Move Component"
    };
    let d = e.doc_mut(p.doc)?;
    match p.phase {
        None => in_step(d, name, |d| {
            move_now(d, &p);
            Ok(())
        })?,
        Some(pa::MovePhase::Begin) => {
            let own = !d.app_open;
            if own {
                d.model.begin(name).map_err(|_| refuse(FINISH_FIRST))?;
            }
            state_mut(d).drag = Some(Drag {
                constraints: None,
                own,
            });
            move_now(d, &p);
        }
        Some(pa::MovePhase::Update) => move_now(d, &p),
        Some(pa::MovePhase::End) => {
            if let Some(g) = state_mut(d).drag.take()
                && g.own
            {
                let kept = d.model.history.open.as_ref().is_some_and(|s| !s.is_empty());
                d.model.commit().map_err(|e| refuse(e.text()))?;
                d.modified |= kept;
            }
        }
        Some(pa::MovePhase::Cancel) => {
            if let Some(g) = state_mut(d).drag.take()
                && g.own
            {
                let _ = d.model.abort();
            }
        }
    }
    finish(e, p.doc, None)
}

/// A mate named for its kind: its next number.
fn next_label(a: &Assembly, kind: MateKind) -> String {
    let base = kind.display_name();
    let n = a
        .mates
        .iter()
        .filter_map(|m| m.label.strip_prefix(base)?.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("{base}{}", n + 1)
}

/// A mate as its tool's call asks for it (`cad_tools::MATE`, protocol
/// 4): its kind, its two entities, which way they point (none: as they point
/// now, or as the mate edited had them), its distance or angle, the distance
/// the other way, the value as typed when it names variables.
struct Asked {
    kind: MateKind,
    first: MateRef,
    second: MateRef,
    align: Option<MateAlign>,
    value: Option<f64>,
    flip: bool,
    /// How far it may go; `value` is then where to put it, or nothing to leave
    /// it where it is.
    limits: Option<asm::Limits>,
    /// Two origins' axes lined up too.
    align_axes: bool,
    expression: Option<String>,
}

/// A mate's call read, or why not.
fn asked(call: &pf::ToolCall, bound: &pf::Expressions) -> Result<Asked, RpcError> {
    let tool = &cad_tools::MATE;
    if call.tool != tool.id {
        return Err(refuse(words::tool_is_not_a_mates_call(&call.tool)));
    }
    let call = &crate::calls::current(call.clone(), tool)?;
    let entity = |p: &pf::PickRef| {
        let element = p.element.as_str();
        MateRef::from_pick(&p.object, (!element.is_empty()).then_some(element))
    };
    let [first, second] = match call.input("entities") {
        [a, b] => [entity(a), entity(b)],
        _ => return Err(refuse(words::PICK_TWO_ENTITIES_TO_MATE)),
    };
    let kind = match call.chosen(tool, "kind") {
        Some("parallel") => MateKind::Parallel,
        Some("perpendicular") => MateKind::Perpendicular,
        Some("tangent") => MateKind::Tangent,
        Some("concentric") => MateKind::Concentric,
        Some("lock") => MateKind::Lock,
        Some("distance") => MateKind::Distance,
        Some("angle") => MateKind::Angle,
        _ => MateKind::Coincident,
    };
    let param = match kind {
        MateKind::Distance => Some("distance"),
        MateKind::Angle => Some("angle"),
        _ => None,
    };
    let limits = (param.filter(|_| call.is_on(tool, "limits"))).map(|id| {
        let (least, most) = (format!("{id}_least"), format!("{id}_most"));
        asm::Limits {
            least: call.param(&least),
            most: call.param(&most),
            least_expression: bound.get(&least).cloned(),
            most_expression: bound.get(&most).cloned(),
            about: None,
        }
    });
    Ok(Asked {
        kind,
        limits,
        first,
        second,
        // left out: as they point now (an undecided choice)
        align: match call.chosen(tool, "align") {
            Some("aligned") => Some(MateAlign::Aligned),
            Some("anti_aligned") => Some(MateAlign::AntiAligned),
            _ => None,
        },
        value: param.and_then(|id| call.param(id)),
        flip: call.is_on(tool, "flip"),
        align_axes: kind == MateKind::Coincident && call.is_on(tool, "align_axes"),
        expression: param.and_then(|id| bound.get(id).cloned()),
    })
}

/// The two entities of a mate asked for, or why not.
fn check(st: &State, a: &Assembly, spec: &Asked) -> Result<(Entity, Entity), RpcError> {
    if spec.first.component == spec.second.component {
        return Err(refuse(words::A_MATE_IS_BETWEEN_TWO_COMPONENTS));
    }
    for r in [&spec.first, &spec.second] {
        if !a.holds(&r.component) {
            return Err(gone());
        }
        if is_own(&r.component) && r.datum.is_none() {
            return Err(refuse(words::THE_ASSEMBLY_MATES_BY_ITS_PLANES));
        }
    }
    // the axes lined up are an origin's on an origin's
    if spec.align_axes
        && [&spec.first, &spec.second]
            .iter()
            .any(|r| r.datum != Some(asm::Datum::Origin))
    {
        return Err(refuse(words::ALIGN_AXES_TAKES_AN_ORIGIN_ON));
    }
    let ea = entity_of(st, a, &spec.first).map_err(refuse)?;
    let eb = entity_of(st, a, &spec.second).map_err(refuse)?;
    let params = asm::MateParams {
        value: spec.value.unwrap_or(0.0),
        align_axes: spec.align_axes,
        ..Default::default()
    };
    if let Some(l) = &spec.limits {
        l.check(spec.kind).map_err(|e| refuse(e.text()))?;
        asm::limited(spec.kind, &ea, &eb, &params, l).map_err(|e| refuse(e.text()))?;
        if spec.value.is_some_and(|v| !l.hold(v)) {
            return Err(refuse(words::THE_VALUE_IS_OUTSIDE_ITS_LIMITS));
        }
    } else {
        asm::equations(spec.kind, &ea, &eb, &params).map_err(|e| refuse(e.text()))?;
    }
    Ok((ea, eb))
}

/// Turns the moving component over when the entities point the other way
/// from what is asked (FreeCAD's "reverse" does so before it solves): the
/// first, which a new mate takes to the second, unless it is
/// fixed and the second floats.
fn start_aligned(
    d: &mut Doc,
    a: &Assembly,
    spec: &Asked,
    want: MateAlign,
    ea: &Entity,
    eb: &Entity,
) {
    let place = |r: &MateRef| a.placement_of(&r.component);
    let (Some(pa_), Some(pb)) = (place(&spec.first), place(&spec.second)) else {
        return;
    };
    if !asm::starts_turned(spec.kind, &ea.placed(&pa_), &eb.placed(&pb), want) {
        return;
    }
    let free = |r: &MateRef| a.component(&r.component).is_some_and(|c| !c.fixed);
    let (name, e) = if free(&spec.first) {
        (&spec.first.component, ea)
    } else if free(&spec.second) {
        (&spec.second.component, eb)
    } else {
        return;
    };
    if let Some(id) = component_id(d, name) {
        let e = *e;
        let _ = d.model.set(id, |o| {
            if let Feature::Component(c) = &mut o.data {
                c.placement = asm::flip_over(&c.placement, &e);
            }
        });
    }
}

fn make_mate(e: &mut Engine, doc: DocId, spec: Asked, existing: Option<ObjectName>) -> Answer {
    let d = asm_of(e, doc)?;
    let id = match &existing {
        Some(n) => {
            let o = d
                .model
                .doc
                .by_name(n.as_str())
                .filter(|o| matches!(o.data, Feature::Mate(_)));
            Some(o.map(|o| o.id).ok_or_else(|| {
                RpcError::new(ErrorCode::ObjectNotFound, words::THAT_MATE_IS_NO_LONGER_IN)
            })?)
        }
        None => None,
    };
    let a = view(d);
    // a mate on a pattern's copy moves its seed, the
    // solve taking the copy as the seed with the pattern's step after it;
    // between a seed and its copy, or two of its copies, it holds nothing
    let seed_of = |n: &ObjectName| {
        a.component(n)
            .and_then(|c| c.pattern.as_ref())
            .map_or_else(|| n.clone(), |x| x.seed.clone())
    };
    let copies = [&spec.first.component, &spec.second.component]
        .iter()
        .any(|n| a.component(n).is_some_and(|c| c.pattern.is_some()));
    if copies && seed_of(&spec.first.component) == seed_of(&spec.second.component) {
        return Err(refuse(asm::COPY_OF_ITSELF));
    }
    let (ea, eb) = check(state(d), &a, &spec)?;
    let old = existing.as_ref().and_then(|n| a.mate(n)).cloned();
    let label = match &old {
        // a mate named for its kind follows a change of kind
        Some(o)
            if o.kind != spec.kind
                && o.label
                    .strip_prefix(o.kind.display_name())
                    .is_some_and(|n| n.parse::<u32>().is_ok()) =>
        {
            next_label(&a, spec.kind)
        }
        Some(o) => o.label.clone(),
        None => next_label(&a, spec.kind),
    };
    let step = match &old {
        Some(o) => format!("Edit {}", o.label),
        None => label.clone(),
    };
    let now = || {
        let pl = |r: &MateRef| a.placement_of(&r.component).unwrap_or_default();
        asm::alignment_now(&ea.placed(&pl(&spec.first)), &eb.placed(&pl(&spec.second)))
    };
    let align = spec
        .align
        .or_else(|| old.as_ref().map(|o| o.align))
        .unwrap_or_else(now);
    // Lock holds them where they are now
    let relative = (spec.kind == MateKind::Lock).then(|| {
        let pl = |r: &MateRef| a.placement_of(&r.component).unwrap_or_default();
        pl(&spec.first).inverse().then(&pl(&spec.second))
    });
    let data = Mate {
        kind: spec.kind,
        first: side_of(state(d), &a, &spec.first),
        second: side_of(state(d), &a, &spec.second),
        align,
        // with limits it is where the part is, and nothing to save
        value: (spec.kind.has_value() && spec.limits.is_none()).then(|| spec.value.unwrap_or(0.0)),
        flip: spec.flip,
        limits: spec.limits.as_ref().map(|l| asm::Limits {
            // what it turned about still says which way is positive, where
            // it holds the same two
            about: (old.as_ref())
                .filter(|o| (&o.first, &o.second) == (&spec.first, &spec.second))
                .and_then(|o| o.limits.as_ref()?.about),
            least_expression: None,
            most_expression: None,
            ..l.clone()
        }),
        align_axes: spec.align_axes,
        relative,
    };
    let d = e.doc_mut(doc)?;
    let name = match &existing {
        Some(n) => n.clone(),
        None => ObjectName(fresh_name(d, "Mate", "Mate")),
    };
    let made = name.clone();
    // what it was at, where that is still what it says
    let was = (old.as_ref())
        .filter(|o| (&o.first, &o.second) == (&spec.first, &spec.second))
        .filter(|o| o.kind == spec.kind && o.flip == spec.flip)
        .and_then(|o| o.value);
    in_step(d, &step, |d| {
        start_aligned(d, &a, &spec, align, &ea, &eb);
        let id = match id {
            Some(id) => {
                let (data, label) = (data.clone(), label.clone());
                d.model
                    .set(id, |o| {
                        o.data = Feature::Mate(data);
                        o.label = label;
                    })
                    .map_err(|e| refuse(e.text()))?;
                id
            }
            None => {
                let at = d.model.doc.order().len();
                d.model
                    .add(name.as_str(), &label, Feature::Mate(data), Some(at))
            }
        };
        // the value as typed, bound to its variables; none
        // unbinds
        let limits = spec.limits.as_ref();
        let text =
            (spec.expression.as_deref()).filter(|_| spec.kind.has_value() && limits.is_none());
        let least = limits.and_then(|l| l.least_expression.as_deref());
        let most = limits.and_then(|l| l.most_expression.as_deref());
        for (path, text) in [(VALUE, text), (LEAST, least), (MOST, most)] {
            d.model.bind(id, path, text).map_err(|err| refuse(err.0))?;
        }
        // the first pick's component goes to the second's, the second's to a
        // plane, an axis or the origin of the assembly itself
        let mover = component_id(d, &spec.first.component)
            .or_else(|| component_id(d, &spec.second.component));
        find_axes(d)?;
        if let Some(l) = limits {
            match spec.value {
                Some(v) => put_at(d, id, v, false, mover)?,
                // limits that leave out where it was take it to the nearer of
                // them. An angle is read here as it was, 35°: with a minimum of
                // 100° alone it is 395° as well, a turn on, which it may be
                None => {
                    let now = was.or_else(|| reads(d, id));
                    if let Some(v) = now.filter(|v| !l.hold(*v)) {
                        // one that cannot go there says so as any mate does
                        let _ = put_at(d, id, l.nearest(v), false, mover);
                    }
                }
            }
        }
        solve_with(d, false, mover);
        // a hinge just made is what an angle limited before it turns about
        find_axes(d)
    })?;
    let against = against(e.doc_mut(doc)?, &made);
    // both entities used: a refused one refuses the mate, with why
    let (mut answer, files) = finish(e, doc, Some(made))?;
    let used = cad_tools::Verdict::Ok;
    answer["verdicts"] = json!({ "entities": [used.clone(), used] });
    if !against.is_empty() {
        answer["against"] = json!(against);
    }
    Ok((answer, files))
}

/// What each limited angle turns about, as its other mates leave its two
/// components now (`asm::turning_between`), kept with it. Its angle keeps the
/// sign it had.
fn find_axes(d: &mut Doc) -> Result<(), RpcError> {
    let turns = |m: &Mate| m.kind == MateKind::Angle && m.limits.is_some();
    if !mates(d).any(|(_, m)| turns(m)) {
        return Ok(());
    }
    find_sides(d);
    let a = view(d);
    let found = live(d, &a);
    let (placements, fixed) = (&found.bodies.placements, &found.bodies.fixed);
    let all = found.bodies.with_joints(&found.constraints);
    let mut set: Vec<(ObjectId, asm::Limits)> = vec![];
    for (k, id) in found.ids.iter().enumerate() {
        let Some(Feature::Mate(m)) = d.model.doc.get(*id).map(|o| &o.data) else {
            continue;
        };
        let Some(limits) = m.limits.as_ref().filter(|_| turns(m)) else {
            continue;
        };
        let Some(asm::Limit { what, .. }) = found.constraints[k].limit else {
            continue;
        };
        let Some(directions) = what.directions() else {
            continue;
        };
        let now = asm::turning_between(placements, fixed, &all, &found.constraints[k], directions);
        let about = match (now, limits.about) {
            (Some(now), Some(was)) => Some(now.the_way_of(&was)),
            (now, was) => now.or(was),
        };
        let same = match (&about, &limits.about) {
            (Some(a), Some(b)) => a.near(b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if !same {
            let limits = asm::Limits {
                about,
                ..limits.clone()
            };
            set.push((*id, limits));
        }
    }
    for (id, limits) in set {
        d.model
            .set(id, |o| {
                if let Feature::Mate(m) = &mut o.data {
                    m.limits = Some(limits);
                }
            })
            .map_err(|e| refuse(e.text()))?;
    }
    Ok(())
}

/// Limits that moved (a variable they follow changed) and now leave out what
/// their mate was at take it to the nearer of them. The solve alone reads an
/// angle afresh, and to it 35° with a minimum of 100° alone is 395°, a turn on.
fn into_limits(d: &mut Doc, outside: bool, mover: Option<ObjectId>) {
    let past: Vec<(ObjectId, f64)> = (state(d).analysis.reads.iter())
        .filter_map(|(id, was)| match d.model.doc.get(*id).map(|o| &o.data) {
            Some(Feature::Mate(m)) => {
                let l = m.limits.as_ref().filter(|l| l.check(m.kind).is_ok())?;
                (!l.hold(*was)).then(|| (*id, l.nearest(*was)))
            }
            _ => None,
        })
        .collect();
    for (id, to) in past {
        // one that cannot go there says so as any mate does
        let _ = put_at(d, id, to, outside, mover);
    }
}

/// What a limited mate is at where its components are now, an angle as -180° to
/// 180°.
fn reads(d: &mut Doc, mate: ObjectId) -> Option<f64> {
    find_sides(d);
    let a = view(d);
    let found = live(d, &a);
    let which = found.ids.iter().position(|id| *id == mate)?;
    found.constraints[which].reads(&found.bodies.placements)
}

/// A limited mate's component put where it reads `value`, once: it moves on
/// from there within its limits.
fn put_at(
    d: &mut Doc,
    mate: ObjectId,
    value: f64,
    outside: bool,
    mover: Option<ObjectId>,
) -> Result<(), RpcError> {
    // what it was at says nothing from here on
    state_mut(d).analysis.reads.remove(&mate);
    find_sides(d);
    let a = view(d);
    let found = live(d, &a);
    let Some(which) = found.ids.iter().position(|id| *id == mate) else {
        return Ok(());
    };
    let ids: Vec<ObjectId> = components(d).map(|(id, _)| id).collect();
    let mover = mover.and_then(|m| ids.iter().position(|x| *x == m));
    let mut constraints = found.constraints;
    constraints[which] = constraints[which].holding(Some(value));
    let (solved, analysis) = found.bodies.solve_and_analyse(&constraints, mover);
    if analysis.conflicting.contains(&which) {
        return Err(refuse(words::THE_OTHER_MATES_PREVENT_THIS_VALUE));
    }
    place(d, outside, &ids, &found.bodies, &solved.placements);
    place_copies(d, outside);
    Ok(())
}

/// The mates a mate that conflicts cannot be met with, each alone
/// (`AssemblyResult::against`); none for one that is met.
fn against(d: &mut Doc, mate: &ObjectName) -> Vec<ObjectName> {
    let a = view(d);
    let met = !matches!(
        a.mate(mate).map(|m| &m.status),
        Some(MateStatus::Conflicting)
    );
    let found = live(d, &a);
    let which = found.ids.iter().position(|id| d.name_of(*id) == *mate);
    let (false, Some(which)) = (met, which) else {
        return vec![];
    };
    let (placements, fixed) = (&found.bodies.placements, &found.bodies.fixed);
    asm::disagrees_with(placements, fixed, &found.constraints, which)
        .into_iter()
        .map(|k| d.name_of(found.ids[k]))
        .collect()
}

pub fn mate_create(e: &mut Engine, p: pa::MateCreateParams) -> Answer {
    let asked = asked(&p.call, &p.expressions)?;
    make_mate(e, p.doc, asked, None)
}

pub fn mate_update(e: &mut Engine, p: pa::MateUpdateParams) -> Answer {
    let asked = asked(&p.call, &p.expressions)?;
    make_mate(e, p.doc, asked, Some(p.mate))
}

pub fn mate_suppress(e: &mut Engine, p: pa::SuppressParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    let mut ids = vec![];
    for n in &p.mates {
        let o = d
            .model
            .doc
            .by_name(n.as_str())
            .filter(|o| matches!(o.data, Feature::Mate(_)))
            .ok_or_else(|| {
                RpcError::new(ErrorCode::ObjectNotFound, words::THAT_MATE_IS_NO_LONGER_IN)
            })?;
        ids.push(o.id);
    }
    let name = if p.suppressed {
        "Suppress"
    } else {
        "Unsuppress"
    };
    let d = e.doc_mut(p.doc)?;
    // always in the configuration showing
    // (`Model::suppress_here`)
    in_step(d, name, |d| {
        d.model
            .suppress_here(&ids, p.suppressed)
            .map_err(|e| refuse(e.0))?;
        solve(d, false);
        Ok(())
    })?;
    finish(e, p.doc, None)
}

/// `assembly.component_suppress`: the assembly's own
/// components suppressed or brought back, one undo step, and what is left
/// solved. A pattern's copy alone is refused, naming its pattern; a seed's
/// copies go with it.
pub fn component_suppress(e: &mut Engine, p: pa::ComponentSuppressParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    let mut ids = vec![];
    for n in &p.components {
        ids.push(component_id(d, n).ok_or_else(gone)?);
    }
    if ids.is_empty() {
        return Err(refuse(words::SELECT_THE_COMPONENTS_TO_SUPPRESS));
    }
    not_a_copy(d, &p.components)?;
    let name = if p.suppressed {
        "Suppress"
    } else {
        "Unsuppress"
    };
    let d = e.doc_mut(p.doc)?;
    // always in the configuration showing
    // (`Model::suppress_here`)
    in_step(d, name, |d| {
        d.model
            .suppress_here(&ids, p.suppressed)
            .map_err(|e| refuse(e.0))?;
        solve(d, false);
        Ok(())
    })?;
    finish(e, p.doc, None)
}

pub fn entities(e: &mut Engine, p: pa::EntitiesParams) -> Answer {
    let d = asm_of(e, p.doc)?;
    let a = view(d);
    let bodies = a.bodies();
    let mut out = pa::EntitiesResult::default();
    for (k, r) in p.refs.iter().enumerate() {
        let found = flexible::entity_in(state(d), &a, &bodies, r).ok();
        if let Some((_, within)) = found.as_ref().filter(|(_, w)| !w.is_empty()) {
            out.within.insert(k, within.clone());
        }
        out.entities.push(found.map(|(e, _)| e));
    }
    plain(out)
}

/// `object.delete` in an assembly: a component goes with every mate on it, a
/// mate alone; what is left solves.
pub fn delete(e: &mut Engine, doc: DocId, object: &ObjectName) -> Answer {
    let d = asm_of(e, doc)?;
    // (several deleted together are the app's one transaction: this joins it)
    let id = d.object_id(object)?;
    // a pattern's copy goes with a smaller count, or its pattern; a pattern and a seed take their copies, as the sync
    // after does
    not_a_copy(d, [object])?;
    let step = format!("Delete {}", d.label_of(id));
    let on_it: Vec<ObjectId> = mates(d)
        .filter(|(_, m)| &m.first.component == object || &m.second.component == object)
        .map(|(x, _)| x)
        .collect();
    let d = e.doc_mut(doc)?;
    in_step(d, &step, |d| {
        for x in on_it.iter().chain([&id]) {
            d.model.remove(*x).map_err(|e| refuse(e.text()))?;
        }
        sync_copies(d)?;
        solve(d, false);
        Ok(())
    })?;
    let cancel = e.cancel.clone();
    let d = e.doc_mut(doc)?;
    d.rebuild(&cancel);
    plain(tree(d))
}

/// A component as an export writes it: its part's result, and where it is.
pub struct PlacedPart {
    /// The component's.
    pub name: ObjectName,
    /// As the tree names it.
    pub label: String,
    pub part: Arc<Published>,
    pub at: cad_occt::Matrix,
}

/// A placement as OCCT's matrix: three rows of rotation and move.
pub(crate) fn matrix_of(p: &Placement) -> cad_occt::Matrix {
    let m = p.matrix();
    let (x, y, z, t) = (m.x_axis, m.y_axis, m.z_axis, m.w_axis);
    [
        x.x, y.x, z.x, t.x, //
        x.y, y.y, z.y, t.y, //
        x.z, y.z, z.z, t.z,
    ]
}

/// The motion that is `first`, then `then`.
fn after(then: &cad_occt::Matrix, first: &cad_occt::Matrix) -> cad_occt::Matrix {
    std::array::from_fn(|i| {
        let (r, c) = (i / 4, i % 4);
        let turned: f64 = (0..3).map(|k| then[4 * r + k] * first[4 * k + c]).sum();
        turned + if c == 3 { then[4 * r + 3] } else { 0.0 }
    })
}

/// The motion that takes back the rigid motion `m`: its turn the other way.
pub(crate) fn back(m: &cad_occt::Matrix) -> cad_occt::Matrix {
    std::array::from_fn(|i| {
        let (r, c) = (i / 4, i % 4);
        if c < 3 {
            m[4 * c + r]
        } else {
            -(0..3).map(|k| m[4 * k + r] * m[4 * k + 3]).sum::<f64>()
        }
    })
}

/// The components an export writes and Interference Analysis compares (those
/// not left out of the configuration showing), and the names of those whose
/// part is missing.
pub fn placed_parts(d: &Doc) -> (Vec<PlacedPart>, Vec<String>) {
    let st = state(d);
    let mut placed = vec![];
    let mut missing = vec![];
    for shown in view(d).components {
        // left out of the configuration showing, or suppressed: not in the
        // assembly as it is
        if shown.out() {
            continue;
        }
        let label = shown.display_name();
        match st.parts.get(&shown.part.key()) {
            Some(part) if !shown.part.missing && shown.missing_body.is_none() => {
                // one body of its part: that body alone
                let part = match &shown.body {
                    Some(body) => {
                        let mut one = (**part).clone();
                        one.bodies.retain(|b| &b.name == body);
                        Arc::new(one)
                    }
                    None => part.clone(),
                };
                placed.push(PlacedPart {
                    name: shown.name.clone(),
                    label,
                    part,
                    at: matrix_of(&shown.placement),
                })
            }
            _ => missing.push(label),
        }
    }
    (placed, missing)
}

/// What each of a part's or sub-assembly's bodies is called from outside it,
/// in `bodies`' order: a part's as its tree names them, a sub-assembly's down
/// through what is in it, its parts having alike names of their own.
pub fn body_names(p: &Published) -> Vec<String> {
    fn down(
        inner: &[cad_core::assembly::InnerComponent],
        bodies: &[PublishedBody],
        next: &mut usize,
        above: &str,
        out: &mut Vec<String>,
    ) {
        for c in inner {
            let here = format!("{above}{} › ", c.display_name());
            match &c.sub {
                Some(sub) => down(sub, bodies, next, &here, out),
                None => {
                    let end = (*next + c.bodies as usize).min(bodies.len());
                    for b in &bodies[(*next).min(end)..end] {
                        out.push(format!("{here}{}", b.label));
                    }
                    *next = end;
                }
            }
        }
    }
    let mut out = vec![];
    match &p.inner {
        Some(inner) => down(inner, &p.bodies, &mut 0, "", &mut out),
        None => out.extend(p.bodies.iter().map(|b| b.label.clone())),
    }
    out
}

/// What a component shows: its part's bodies at their bar, in the part's own
/// frame, as `shape.tessellate` of it lays them out.
/// The parts' results of every component drawn as finely as `object`
/// (its `mesh` level), each part once, in the tree's order: what an
/// assembly's first meshes at a fineness make together
/// (`shapes::tessellate`). None where `object` is no
/// component.
pub(crate) fn drawn_alike<'a>(d: &'a Doc, object: &ObjectName) -> Vec<&'a Arc<Published>> {
    let Ok(id) = d.object_id(object) else {
        return vec![];
    };
    let Some(Feature::Component(asked)) = d.model.doc.get(id).map(|o| &o.data) else {
        return vec![];
    };
    let mut seen = std::collections::HashSet::new();
    components(d)
        .filter(|(_, c)| c.mesh == asked.mesh)
        .filter_map(|(_, c)| {
            let key = c.part.key();
            if !seen.insert(key.clone()) {
                return None;
            }
            state(d).parts.get(&key)
        })
        .collect()
}

pub fn result_of<'a>(
    d: &'a Doc,
    object: &ObjectName,
) -> Result<Option<&'a Arc<Published>>, RpcError> {
    let id = d.object_id(object)?;
    let Some(Feature::Component(c)) = d.model.doc.get(id).map(|o| &o.data) else {
        return Err(fail(ErrorCode::InvalidParams, words::A_MATE_HAS_NO_SHAPE));
    };
    Ok(state(d).parts.get(&c.part.key()))
}

/// A component's face, edge or vertex where the component is in the
/// assembly: its part's element, moved by the component's placement
/// (Measure in an assembly). `shape.measure` reads a
/// component's elements in its part's own frame; a distance between two
/// components is only true with each where it is.
pub(crate) fn placed_element(
    d: &Doc,
    object: &ObjectName,
    element: &ElementName,
) -> Result<cad_occt::Shape, RpcError> {
    let id = d.object_id(object)?;
    let Some(Feature::Component(c)) = d.model.doc.get(id).map(|o| &o.data) else {
        return Err(refuse(words::PICK_A_FACE_AN_EDGE_OR));
    };
    let part = state(d)
        .parts
        .get(&c.part.key())
        .ok_or_else(|| refuse(words::id_s_part_is_not_loaded(d.label_of(id))))?;
    let (kind, index) = element
        .parse()
        .ok_or_else(|| refuse(words::PICK_A_FACE_AN_EDGE_OR_2))?;
    let kind = kind_of(kind);
    let again = || refuse(words::THAT_IS_NOT_ON_THE_PART);
    let (body, local) = part.locate(kind, index).ok_or_else(again)?;
    let shape = body
        .shape
        .shape
        .sub_shape(kind, local)
        .map_err(|_| again())?;
    cad_occt::solids::moved(&shape, matrix_of(&c.placement)).map_err(|err| RpcError {
        data: Some(json!({ "raw": err.to_string() })),
        ..RpcError::new(
            ErrorCode::KernelError,
            words::THE_DISTANCE_COULD_NOT_BE_MEASURED,
        )
    })
}
