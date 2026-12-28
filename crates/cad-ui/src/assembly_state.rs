//! Assemblies in the app: New Assembly, Insert
//! Components, the Mate tool's builds, Fix and Float, dragging components
//! within their mates, Hide and Show, Isolate, Open Part, and keeping each
//! assembly up with its parts as they change in their own tabs. Commands
//! and kernel jobs live here; the state is `assembly_edit.rs`, the views
//! `assembly_panels.rs`. No GPUI.

use crate::app_state::{AppState, KernelReply, OpenDocument, block, human_text};
use crate::assembly_edit::{
    AssemblyView, ComponentClip, ComponentDrag, DragTo, InnerPick, LocalDrag, MateField, MateTool,
    Motion, PatternTool, Picked, Placing, Transform, components_said,
};
use crate::busy::Task;
use cad_core::assembly::{Entity, MateKind, MateRef, MateStatus, Placement};
use cad_core::document::DocumentState;
use cad_core::ids::{DocId, ObjectName};
use cad_protocol::assembly::{MovePhase, PartSource, Placed};
use cad_protocol::envelope::ErrorCode;
use cad_render::scene::Ready;
use cad_words::ui::assembly_grab as grab_words;
use cad_words::ui::assembly_state as words;
use glam::DVec3;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

/// An assembly inserted into itself, at any depth: the engine's sentence too.
pub(crate) const INSIDE_ITSELF: cad_words::Msg = words::AN_ASSEMBLY_CANNOT_GO_INSIDE_ITSELF;

/// Whether a document is what a link names: by its file when both have one
/// (versions of one document are copies sharing its uid), else its uid.
pub(crate) fn is_linked(
    path: &Option<std::path::PathBuf>,
    uid: &Option<String>,
    link: &cad_core::assembly::PartLink,
) -> bool {
    match (path, &link.path) {
        (Some(a), Some(b)) => a == b,
        _ => uid.is_some() && link.uid == *uid,
    }
}

/// What an assembly is told of a part's file before its components point at
/// it (`AppState::fresh_for`).
enum Fresh {
    /// Nothing: the part is open in its engine, or the engine reads files.
    Nothing,
    /// The part open in a tab of another engine: its result as it is now.
    Forward(DocId, Option<std::path::PathBuf>, Option<String>),
    /// Open nowhere (or mid-edit): its file, whatever was held of it.
    Closed(std::path::PathBuf),
}

impl Fresh {
    /// Tells the assembly `doc`, then points `comps` at `source`.
    async fn replace(
        self,
        k: &cad_kernel::KernelClient,
        doc: DocId,
        comps: Vec<ObjectName>,
        source: PartSource,
    ) -> Result<cad_protocol::assembly::AssemblyResult, cad_kernel::KernelError> {
        match self {
            Fresh::Nothing => {}
            Fresh::Forward(part, p, uid) => k.forward_part_result(part, doc, p, uid).await?,
            Fresh::Closed(p) => k.assembly_part_closed(doc, Some(p), None).await?,
        }
        k.assembly_replace(doc, comps, source).await
    }
}

/// Skip Instance with no copy of a pattern to skip.
const SKIP_WHAT: cad_words::Msg = words::SELECT_A_COPY_A_COMPONENT_PATTERN;

/// What an assembly's kernel job reports back.
pub(crate) enum AssemblyReply {
    /// The assembly after a change (insert, fix, move, a mate kept, a
    /// paste), with what was made (selected), and the parts' meshes it lacked.
    Changed {
        tree: Box<DocumentState>,
        made: Vec<ObjectName>,
        meshes: Vec<(String, Ready)>,
    },
    /// The Mate tool's build: the assembly with the mate previewed.
    Mated {
        tree: Box<DocumentState>,
        mate: Option<ObjectName>,
    },
    MateFailed {
        message: cad_words::Text,
        /// The build had opened the session and dropped it again.
        dropped: bool,
    },
    /// The previewed mate dropped (the picks changed): no session now.
    MateReset { tree: Box<DocumentState> },
    /// The Mate tool's session ended (kept or dropped): the tree after.
    MateClosed {
        tree: Box<DocumentState>,
        kept: bool,
    },
    /// A component pattern's tool's build: the assembly with it previewed.
    Patterned {
        tree: Box<DocumentState>,
        made: Option<ObjectName>,
    },
    PatternFailed {
        message: cad_words::Text,
        /// The build had opened the step and dropped it again.
        dropped: bool,
    },
    /// Its step ended, kept or dropped: the tree after.
    PatternClosed {
        tree: Box<DocumentState>,
        kept: bool,
    },
    /// What picked elements are.
    Entities { entities: Vec<Described> },
    /// A drag's step.
    Moved {
        tree: Box<DocumentState>,
        last: bool,
    },
    Failed {
        what: cad_words::Text,
        message: cad_words::Text,
    },
    /// What Make or Dissolve Sub-assembly would do.
    SubPlan {
        asked: u64,
        plan: Box<Result<crate::sub_assembly::Plan, cad_words::Text>>,
    },
    /// What Split Part… would do to a component.
    SplitPlan {
        component: ObjectName,
        plan: cad_protocol::assembly::SplitPlan,
    },
}

impl AssemblyReply {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Changed { .. } => "assembly changed",
            Self::Mated { .. } => "mated",
            Self::MateFailed { .. } => "mate failed",
            Self::MateReset { .. } => "mate reset",
            Self::MateClosed { .. } => "mate closed",
            Self::Patterned { .. } => "patterned",
            Self::PatternFailed { .. } => "pattern failed",
            Self::PatternClosed { .. } => "pattern closed",
            Self::Entities { .. } => "entities",
            Self::Moved { .. } => "component moved",
            Self::Failed { .. } => "assembly failed",
            Self::SplitPlan { .. } => "split plan",
            Self::SubPlan { .. } => "sub-assembly plan",
        }
    }
}

/// A picked element, what it is as mates take it, and which of what moves
/// inside a flexible sub-assembly it is on, whose frame it is then in.
pub(crate) type Described = (MateRef, Option<Entity>, Vec<ObjectName>);

/// What the engine says each of `refs` is.
fn described(
    k: &cad_kernel::KernelClient,
    doc: DocId,
    refs: Vec<MateRef>,
) -> Result<Vec<Described>, cad_kernel::KernelError> {
    let mut r = block(k.assembly_entities_within(doc, refs.clone()))?;
    Ok(refs
        .into_iter()
        .zip(r.entities)
        .enumerate()
        .map(|(i, (of, e))| (of, e, r.within.remove(&i).unwrap_or_default()))
        .collect())
}

/// The parts' meshes an assembly lacks: one instance of each tessellated.
pub(crate) async fn meshes_for(
    k: &cad_kernel::KernelClient,
    mesh: crate::app_state::ViewMesh,
    doc: DocId,
    tree: &DocumentState,
    have: &BTreeSet<String>,
) -> Vec<(String, Ready)> {
    meshes_counted(k, mesh, doc, tree, have, None).await
}

/// [`meshes_for`], saying on `step` how many parts it meshes (an
/// assembly's first meshes, the Loading card's second line).
pub(crate) async fn meshes_counted(
    k: &cad_kernel::KernelClient,
    mesh: crate::app_state::ViewMesh,
    doc: DocId,
    tree: &DocumentState,
    have: &BTreeSet<String>,
    step: Option<&crate::load_step::LoadStep>,
) -> Vec<(String, Ready)> {
    let mut out: Vec<(String, Ready)> = Vec::new();
    let Some(a) = &tree.assembly else {
        return out;
    };
    let wanted = |c: &&cad_core::assembly::Component| !c.part.missing;
    let of = a
        .components
        .iter()
        .filter(wanted)
        .map(crate::assembly_edit::mesh_key)
        .filter(|key| !have.contains(key))
        .collect::<BTreeSet<_>>()
        .len();
    if let Some(step) = step.filter(|_| of > 0) {
        step.set(crate::load_step::meshing_parts(of));
    }
    for c in a.components.iter().filter(wanted) {
        let key = crate::assembly_edit::mesh_key(c);
        if have.contains(&key) || out.iter().any(|(k, _)| k == &key) {
            continue;
        }
        // drawn Fast: coarse whatever Settings say
        let asked = match c.mesh {
            cad_core::assembly::MeshLevel::Normal => mesh,
            cad_core::assembly::MeshLevel::Fast => mesh.fast(),
        };
        if let Ok(shape) = k
            .shape_tessellate(asked.params(doc, c.name.clone(), Default::default()))
            .await
        {
            out.push((key, Ready::of(shape)));
        }
    }
    out
}

/// Move or Rotate Component's gizmo: on the one floating component
/// selected while the tool runs, at its middle along its own axes; on
/// several (Move and Rotate Component are the formal G and R), at their
/// middle along the assembly's axes. Arrows, squares and the centre
/// move, rings turn. The gizmo, and the components it takes.
pub fn component_gizmo(d: &OpenDocument) -> Option<(cad_render::gizmo::Gizmo, Vec<ObjectName>)> {
    use cad_render::gizmo::Gizmo;
    let v = d.assembly.as_ref()?;
    let t = v.transform.as_ref()?;
    if let Some((name, within, at)) = crate::flexible::handled(d) {
        let centre = at.point(crate::flexible::middle_within(d, &name, &within));
        let axes = Gizmo::WORLD.map(|a| at.vector(a));
        let g = match t.motion {
            Motion::Move => Gizmo::translate(centre, axes),
            Motion::Rotate => Gizmo::rotate(centre, axes, [true; 3]),
        };
        return Some((g, vec![name]));
    }
    let (moving, _) = crate::assembly_grab::movable(d).ok()?;
    let (centre, axes) = match moving.as_slice() {
        [(one, at)] => {
            // where it shows now: a drag solved here goes before the
            // kernel's word
            let at = v
                .drag
                .as_ref()
                .and_then(|g| g.local.as_ref())
                .map(|l| l.at())
                .unwrap_or(*at);
            (
                at.point(middle_of(d, one)),
                Gizmo::WORLD.map(|a| at.vector(a)),
            )
        }
        // the mean of their middles: a turn about it leaves it where it
        // is, so the rings stay put as they turn
        _ => {
            let sum: DVec3 = moving
                .iter()
                .map(|(name, at)| at.point(middle_of(d, name)))
                .sum();
            (sum / moving.len() as f64, Gizmo::WORLD)
        }
    };
    let g = match t.motion {
        Motion::Move => Gizmo::translate(centre, axes),
        Motion::Rotate => Gizmo::rotate(centre, axes, [true; 3]),
    };
    Some((g, moving.into_iter().map(|(name, _)| name).collect()))
}

/// The meshes of `d` under the keys `tree` gives its components: a sub-assembly
/// made in it is kept by its file once the save has written one, and is the
/// same.
pub(crate) fn keep_meshes(d: &mut OpenDocument, tree: &DocumentState) {
    let (Some(was), Some(now), Some(v)) = (
        d.state.assembly.as_ref(),
        tree.assembly.as_ref(),
        d.assembly.as_mut(),
    ) else {
        return;
    };
    for c in &now.components {
        let Some(old) = was.component(&c.name) else {
            continue;
        };
        let (from, to) = (
            crate::assembly_edit::mesh_key(old),
            crate::assembly_edit::mesh_key(c),
        );
        if from == to || old.part.path.is_some() || v.meshes.contains_key(&to) {
            continue;
        }
        if let Some(mesh) = v.meshes.get(&from).cloned() {
            v.meshes.insert(to.clone(), mesh);
            let generation = v.generation.get(&from).copied().unwrap_or(0);
            v.generation.insert(to, generation);
        }
        let (from, to) = (old.part.key(), c.part.key());
        if let Some(generation) = v.part_generation.get(&from).copied() {
            v.part_generation.insert(to, generation);
        }
    }
}

/// The middle of a component's part, in the part's own frame.
pub(crate) fn middle_of(d: &OpenDocument, name: &ObjectName) -> DVec3 {
    d.scene
        .objects
        .iter()
        .find(|o| &o.name == name)
        .map(|o| {
            let [lo, hi] = o.mesh.bbox;
            (DVec3::from_array(lo.map(f64::from)) + DVec3::from_array(hi.map(f64::from))) / 2.0
        })
        .unwrap_or(DVec3::ZERO)
}

/// The components a selection names (a face of one names it too).
/// How many levels of Isolate are in, as the pill and the status bar say
/// it: "Isolated", then "Isolated, 2 levels".
pub fn isolated_text(levels: usize) -> cad_words::Text {
    match levels {
        0 | 1 => words::ISOLATED.into(),
        n => words::isolated_n_levels(&n),
    }
}

pub fn selected_components(d: &OpenDocument) -> Vec<ObjectName> {
    let Some(a) = &d.state.assembly else {
        return vec![];
    };
    let mut out: Vec<ObjectName> = Vec::new();
    for i in &d.selection.items {
        if a.component(&i.object).is_some() && !out.contains(&i.object) {
            out.push(i.object.clone());
        }
    }
    out
}

/// The components selected and those a pattern selected makes: what Hide,
/// Isolate and Make Transparent act on.
pub fn selected_to_show(d: &OpenDocument) -> Vec<ObjectName> {
    let mut out = selected_components(d);
    for i in &d.selection.items {
        for c in pattern_copies(d, &i.object) {
            if !out.contains(&c.name) {
                out.push(c.name.clone());
            }
        }
    }
    out
}

/// The copies pattern `name` makes; none for anything else.
pub fn pattern_copies<'a>(
    d: &'a OpenDocument,
    name: &'a ObjectName,
) -> impl Iterator<Item = &'a cad_core::assembly::Component> {
    d.state
        .assembly
        .iter()
        .flat_map(|a| &a.components)
        .filter(move |c| c.pattern.as_ref().is_some_and(|x| &x.pattern == name))
}

/// The encoded pick ids of every face of a component, to light it whole.
/// Every frame while one is picked: its mesh keeps its distinct ids
/// (`RayIndex::ids`), in order, and stays in order in the component's slot.
pub fn component_faces(d: &OpenDocument, name: &ObjectName) -> Vec<u32> {
    let Some(o) = d.scene.objects.iter().find(|o| &o.name == name) else {
        return vec![];
    };
    o.mesh
        .ray_index
        .ids(&o.mesh, |ids| ids.iter().map(|id| o.id(*id)).collect())
}

/// The encoded pick ids of every face of a component pattern's copies, to
/// light them whole while it is selected. Every frame:
/// each copy's faces through `component_faces` searched the scene, a
/// thousand copies a frame past its budget.
pub fn pattern_faces(d: &OpenDocument, pattern: &ObjectName) -> Vec<u32> {
    let Some(a) = &d.state.assembly else {
        return vec![];
    };
    let objects: std::collections::HashMap<&ObjectName, &cad_render::scene::RenderObject> =
        d.scene.objects.iter().map(|o| (&o.name, o)).collect();
    let mut out = vec![];
    for c in &a.components {
        if c.pattern.as_ref().is_none_or(|x| &x.pattern != pattern) {
            continue;
        }
        let Some(o) = objects.get(&c.name) else {
            continue;
        };
        let mesh = &o.mesh;
        mesh.ray_index
            .ids(mesh, |ids| out.extend(ids.iter().map(|id| o.id(*id))));
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// What inside its component an element of it (a face or an edge clicked in
/// the view) is of: the part in a sub-assembly, or the body of a part of
/// several; and what it is called. None for a part of one body, which is the
/// component itself, and while the mesh drawn is not the tree's yet.
pub fn inner_under(
    d: &OpenDocument,
    component: &ObjectName,
    element: &cad_core::ids::ElementName,
) -> Option<(InnerPick, String)> {
    use cad_core::assembly as asm;
    use cad_core::ids::ElementKind;
    let c = d.state.assembly.as_ref()?.component(component)?;
    let v = d.assembly.as_ref()?;
    let bodies = &v
        .meshes
        .get(&crate::assembly_edit::mesh_key(c))?
        .result
        .bodies;
    let (kind, n) = element.parse()?;
    let mut before = 0;
    let index = bodies.iter().position(|b| {
        before += match kind {
            ElementKind::Face => b.faces,
            ElementKind::Edge => b.edges,
            ElementKind::Vertex => b.vertices,
        };
        n <= before
    })?;
    let (path, body, label) = if c.sub.is_some() {
        if asm::listed_bodies(c) != Some(bodies.len()) {
            return None;
        }
        let path = asm::item_of_body(c, index)?;
        let mut list = c.sub.as_deref();
        let mut found = None;
        for name in &path {
            found = list?.iter().find(|i| &i.name == name);
            list = found?.sub.as_deref();
        }
        (path, None, found?.display_name())
    } else {
        let b = (c.own_bodies.len() == bodies.len() && bodies.len() > 1)
            .then(|| c.own_bodies.get(index))??;
        (vec![], Some(b.name.clone()), b.label.clone())
    };
    let pick = InnerPick {
        component: component.clone(),
        item: asm::HiddenItem { path, body },
    };
    Some((pick, label))
}

/// Whether Zoom to Selection has something of an assembly's own to show
/// ([`zoom_points`]).
pub fn zooms(d: &OpenDocument) -> bool {
    d.assembly.as_ref().is_some_and(|v| {
        !v.inner_picks.is_empty()
            || !v.datum_picks.is_empty()
            || v.mate.as_ref().is_some_and(|t| !t.picks.is_empty())
    })
}

/// Where what an assembly has picked beside its selection is, for Zoom to
/// Selection: what is picked inside a component, its planes
/// and axes, and, while the Mate tool is open, the components it holds, only
/// those it can move where some are: a small part is mated to a big fixed one
/// far more often than looked at with it.
pub fn zoom_points(d: &OpenDocument) -> Vec<DVec3> {
    use cad_core::ids::{ElementKind, ElementName};
    let (Some(a), Some(v)) = (d.state.assembly.as_ref(), d.assembly.as_ref()) else {
        return vec![];
    };
    let mut out = vec![];
    for p in &v.inner_picks {
        let faces: Vec<ElementName> = inner_faces(d, p)
            .into_iter()
            .filter_map(cad_render::PickId::decode)
            .map(|id| ElementName::new(ElementKind::Face, id.index))
            .collect();
        out.extend(d.element_points(&p.component, &faces));
    }
    for r in &v.datum_picks {
        use crate::assembly_datums::Shape;
        match crate::assembly_datums::shape_of(d, r) {
            Some(Shape::Plane(quad)) => out.extend(quad),
            Some(Shape::Line(ends)) => out.extend(ends),
            Some(Shape::Point(_)) | None => {}
        }
    }
    let picks = v.mate.iter().flat_map(|t| &t.picks);
    let of: Vec<&cad_core::assembly::Component> =
        picks.filter_map(|r| a.component(&r.component)).collect();
    let moves = of.iter().any(|c| !c.fixed);
    for c in of.into_iter().filter(|c| !moves || !c.fixed) {
        out.extend(d.points_of(&cad_core::selection::SelectionItem {
            object: c.name.clone(),
            element: None,
        }));
    }
    out
}

/// The encoded pick ids of the faces of something inside a component, to light
/// it alone: its bodies' faces, numbered through the component's mesh.
pub fn inner_faces(d: &OpenDocument, p: &InnerPick) -> Vec<u32> {
    use cad_core::ids::ElementKind;
    use cad_render::PickId;
    let (Some(a), Some(v)) = (d.state.assembly.as_ref(), d.assembly.as_ref()) else {
        return vec![];
    };
    let Some(c) = a.component(&p.component) else {
        return vec![];
    };
    let (Some(range), Some(mesh), Some(slot)) = (
        cad_core::assembly::item_bodies(c, &p.item),
        v.meshes.get(&crate::assembly_edit::mesh_key(c)),
        d.scene.slot_of(&c.name),
    ) else {
        return vec![];
    };
    let bodies = &mesh.result.bodies;
    let first: u32 = bodies.iter().take(range.start).map(|b| b.faces).sum();
    let faces: u32 = bodies
        .iter()
        .skip(range.start)
        .take(range.len())
        .map(|b| b.faces)
        .sum();
    (first + 1..=first + faces)
        .map(|n| PickId::element(slot, ElementKind::Face, n).encode())
        .collect()
}

/// The bodies of its part a component leaves out of its drawing, and the
/// looks of those it shows (none: its part is not known here yet). What its
/// part's state hides is the part's, drawn so here, and a sub-assembly's what
/// its state hides down through it; the finishes its bodies show, the state
/// showing's over its part state's over their own. Read
/// by its part's key, whatever its level: a Fast component's mesh key found
/// none, and it was drawn without its materials and finishes. Its edit in context draws it so too.
pub(crate) fn component_drawn(
    showing: &cad_core::display_states::DisplayState,
    linked: &BTreeMap<String, crate::assembly_edit::Linked>,
    c: &cad_core::assembly::Component,
) -> (Vec<ObjectName>, Option<crate::assembly_edit::Looks>) {
    let linked = linked.get(&c.part.key());
    let drawn = linked.map(|l| drawn_of(showing, l, c));
    let mut hides: Vec<ObjectName> = c.hidden_bodies.clone();
    if let (Some(l), Some(drawn)) = (linked, &drawn) {
        for (b, x) in l.bodies.iter().zip(&drawn.bodies) {
            if x.hidden && !hides.contains(&b.mesh) {
                hides.push(b.mesh.clone());
            }
        }
        hides.sort();
    }
    let looks = linked.zip(drawn.as_ref()).map(|(l, drawn)| l.looks(drawn));
    (hides, looks)
}

/// The bodies of its part's mesh `c` does not have, where it is one body of
/// the part: never drawn, whatever is made to show.
fn other_bodies(
    l: &crate::assembly_edit::Linked,
    c: &cad_core::assembly::Component,
) -> Vec<ObjectName> {
    let Some(own) = &c.body else {
        return vec![];
    };
    l.bodies
        .iter()
        .filter(|b| &b.id != own)
        .map(|b| b.mesh.clone())
        .collect()
}

/// What of `c` shows in the state `showing` through its part `l`: a body's
/// finish set in this assembly over the component's over its part state's.
pub(crate) fn drawn_of(
    showing: &cad_core::display_states::DisplayState,
    l: &crate::assembly_edit::Linked,
    c: &cad_core::assembly::Component,
) -> crate::assembly_edit::Drawn {
    l.drawn(
        c.sub.as_deref(),
        showing.shows.get(&c.name).copied(),
        showing.finish_over(&c.name, c.seed()),
        showing.body_finishes_over(&c.name, c.seed()),
    )
}

/// The bodies of `c`'s mesh that `state` hides, whatever shows now: what it
/// hides inside this use (`inside`) and what its part's state hides, down
/// through a sub-assembly's.
pub(crate) fn hidden_in_state(
    state: &cad_core::display_states::DisplayState,
    l: &crate::assembly_edit::Linked,
    c: &cad_core::assembly::Component,
    inside: BTreeSet<cad_core::assembly::HiddenItem>,
) -> Vec<ObjectName> {
    let inside: Vec<_> = inside.into_iter().collect();
    let drawn = l.drawn_hiding(
        c.sub.as_deref(),
        state.shows.get(&c.name).copied(),
        state.finish_over(&c.name, c.seed()),
        state.body_finishes_over(&c.name, c.seed()),
        &inside,
    );
    l.bodies
        .iter()
        .zip(&drawn.bodies)
        .filter(|(_, x)| x.hidden)
        .map(|(b, _)| b.mesh.clone())
        .collect()
}

/// Puts the assembly's components in the view: one mesh a part, each
/// instance where its placement puts it (instances share their part's
/// tessellation and the mesh made of it, in memory as on the GPU). Called every
/// frame; rebuilds only what changed.
pub fn sync_scene(doc: &mut OpenDocument) {
    // what Interference Analysis compares shows, whatever is hidden
    let forced: BTreeSet<ObjectName> = match &doc.state.assembly {
        Some(a) if crate::interference::active(doc) => a
            .components
            .iter()
            .filter(|c| !c.out() && !c.part.missing)
            .filter(|c| crate::interference::shows_component(doc, &c.name))
            .map(|c| c.name.clone())
            .collect(),
        _ => BTreeSet::new(),
    };
    // each component's faces with a finish of their own in this assembly,
    // where they are now
    let face_sets = crate::app_state::face_finishes::component_face_sets(doc);
    // drawn apart, in an exploded view
    let apart = crate::exploded::offsets(doc);
    let apart_inside = crate::exploded::inside(doc);
    let (Some(a), Some(v)) = (doc.state.assembly.as_ref(), doc.assembly.as_mut()) else {
        return;
    };
    // a component's row pointed at in the tree lights it whole, and one a face under the pointer stands for under
    // the selection filter (Bodies, not Faces), or that a click with ⌘ held
    // takes whole: while the pointer is still on it
    let under = doc.hover_element.as_ref().map(|(o, _)| o);
    let stands_for = doc
        .tool_hover
        .as_ref()
        .filter(|p| p.element == cad_tools::Element::Component)
        .map(|p| &p.at.object);
    let whole = doc
        .hover_set
        .iter()
        .find(|i| i.element.is_none())
        .map(|i| &i.object);
    let hovered = doc
        .hover
        .clone()
        .or_else(|| stands_for.or(whole).filter(|c| under == Some(*c)).cloned());
    // the one going in shows see-through until it is put down
    let placing = v.placing.clone().unwrap_or_default();
    let names: BTreeSet<ObjectName> = a.components.iter().map(|c| c.name.clone()).collect();
    // (and what Interference Analysis draws of a pair of them, the
    // assembly around a sub-assembly edited in context,
    // and a Precise section's cut)
    doc.scene.retain(|n| {
        names.contains(n)
            || n.as_str().starts_with(crate::interference::PREFIX)
            || n.as_str().starts_with(cad_render::scene::CONTEXT_PREFIX)
            || n.as_str().starts_with(crate::flexible::PREFIX)
            || crate::section_cut::is_cut(n)
    });
    crate::flexible::notice_movers(a, v);
    v.inside_drawn.retain(|n, _| names.contains(n));
    v.built.retain(|n, _| names.contains(n));
    v.drawn.retain(|n, _| names.contains(n));
    v.transparent.retain(|n| names.contains(n));
    v.inner_picks.retain(|p| names.contains(&p.component));
    if v.hover_inner
        .as_ref()
        .is_some_and(|p| !names.contains(&p.component))
    {
        v.hover_inner = None;
    }
    // what a running pattern makes is lit whole until OK: see-through,
    // a small part on a big model is hardly seen
    let running = v
        .pattern
        .as_ref()
        .filter(|t| !t.viewing)
        .and_then(|t| t.made.clone());
    let highlight = |c: &cad_core::assembly::Component| {
        let previewed =
            running.is_some() && c.pattern.as_ref().map(|x| &x.pattern) == running.as_ref();
        if placing.holds(&c.name) {
            cad_render::scene::Highlight::Preview
        } else if previewed
            || hovered.as_ref() == Some(&c.name)
            // its pattern's row pointed at
            || c.pattern.as_ref().is_some_and(|x| hovered.as_ref() == Some(&x.pattern))
        {
            cad_render::scene::Highlight::Preselected
        } else {
            cad_render::scene::Highlight::None
        }
    };
    // another configuration's shapes on their way: the picture stays as it
    // was, but for what the pointer lights, and changes in one go once they
    // are here
    if v.waits(a) {
        for c in &a.components {
            if let Some(o) = doc.scene.get_mut(&c.name) {
                o.highlight = highlight(c);
            }
        }
        return;
    }
    let showing = doc.display.resolve(doc.showing);
    let mut drawn_apart: BTreeSet<ObjectName> = BTreeSet::new();
    for (at, c) in a.components.iter().enumerate() {
        // a flexible sub-assembly whose insides moved, from the mesh it had
        let own = crate::assembly_edit::mesh_key(c);
        let Some((key, moved_inside)) = crate::flexible::drawn_from(v, c, own) else {
            continue;
        };
        let generation = v.generation.get(&key).copied().unwrap_or(0);
        let Some(mesh) = v.meshes.get(&key) else {
            continue;
        };
        // a sub-assembly shown apart has a mesh of its own
        let inner = apart_inside.get(&c.name);
        let mesh_of = key.clone();
        let key = match inner {
            Some((as_, _)) => format!("{key}{as_}"),
            None => key,
        };
        let stale = v.built.get(&c.name) != Some(&(key.clone(), generation));
        let mesh = stale.then(|| match inner {
            Some((_, by)) => std::sync::Arc::new(crate::exploded::moved(mesh, by)),
            None => mesh.clone(),
        });
        let left_out = crate::flexible::names(&v.meshes[&mesh_of], &moved_inside);
        if stale {
            v.built.insert(c.name.clone(), (key.clone(), generation));
        }
        let forced = forced.contains(&c.name);
        let shows = forced || v.shows_one(c);
        let part_key = c.part.key();
        let kept = v
            .drawn
            .get(&c.name)
            .is_some_and(|k| k.stands(showing, v.linked_generation, c, &part_key));
        if !kept {
            let now = crate::assembly_edit::KeptDrawn::of(
                showing,
                v.linked_generation,
                &v.linked,
                c,
                part_key.clone(),
            );
            v.drawn.insert(c.name.clone(), now);
        }
        // (put there just above where it was not)
        let Some(drawn) = v.drawn.get(&c.name) else {
            continue;
        };
        let (looks, looks_for) = (drawn.looks.clone(), drawn.set_for);
        let hides = if forced {
            std::rc::Rc::new(
                v.linked
                    .get(&part_key)
                    .map(|l| other_bodies(l, c))
                    .unwrap_or_default(),
            )
        } else {
            drawn.hides.clone()
        };
        let hidden = hides.clone();
        let hides = match left_out.is_empty() {
            true => hides,
            false => std::rc::Rc::new(hides.iter().cloned().chain(left_out).collect()),
        };
        if let Some(mesh) = mesh {
            doc.scene
                .upsert_shared_hiding(&c.name, &mesh, hides.iter().cloned().collect());
        } else if !hides.is_empty() || doc.scene.hides_in(&c.name) {
            doc.scene
                .set_hidden_in(&c.name, hides.iter().cloned().collect());
        }
        // faces with a finish of their own in this assembly
        let face_looks = match (face_sets.get(&c.name), v.linked.get(&part_key)) {
            (Some(sets), Some(l)) if !placing.holds(&c.name) => {
                crate::app_state::face_finishes::component_face_looks(
                    sets,
                    doc.scene.source(&c.name),
                    l,
                    &drawn_of(showing, l, c),
                )
            }
            _ => vec![],
        };
        if let Some(o) = doc.scene.get_mut_near(at, &c.name) {
            let at = match apart.get(&c.name) {
                Some(by) => glam::DMat4::from_translation(*by) * c.placement.matrix(),
                None => c.placement.matrix(),
            };
            o.transform = at.as_mat4().to_cols_array_2d();
            o.visible = shows;
            // made transparent: see-through, clicks going through it; not the one going in, see-through already
            o.see_through = v.transparent.contains(&c.name) && !placing.holds(&c.name);
            // an algorithmic part's set that fails shows as it last built,
            // see-through
            o.see_through |= a
                .parts
                .get(&part_key)
                .and_then(|l| l.algo.as_ref())
                .is_some_and(|s| s.failed.is_some());
            o.faint_edges = placing.holds(&c.name);
            o.highlight = highlight(c);
            // the GPU keeps one copy of the part's mesh for all of them, one
            // more for those hiding the same things inside it
            let shared = if hides.is_empty() {
                key.clone()
            } else {
                let hides: Vec<&str> = hides.iter().map(|b| b.as_str()).collect();
                format!("{key}#{}", hides.join(","))
            };
            o.shared = Some((shared, generation));
            o.face_looks = face_looks;
            // its bodies' looks, found again where its mesh or they are new
            if looks_for != Some(o.mesh_version) {
                o.group_looks = match &looks {
                    Some(looks) => o
                        .mesh
                        .group_bodies
                        .iter()
                        .map(|g| g.as_ref().and_then(|g| looks.get(g).copied().flatten()))
                        .collect(),
                    None => Vec::new(),
                };
                let version = o.mesh_version;
                if let Some(k) = v.drawn.get_mut(&c.name) {
                    k.set_for = Some(version);
                }
            }
        }
        if !moved_inside.is_empty() {
            crate::flexible::draw_apart(
                &mut doc.scene,
                v,
                c,
                (&mesh_of, generation),
                &moved_inside,
                (&hidden, looks.as_deref()),
                apart.get(&c.name).copied().unwrap_or_default(),
                &mut drawn_apart,
            );
        }
    }
    if !v.apart.is_empty() {
        v.apart.retain(|n, _| drawn_apart.contains(n));
        doc.scene.retain(|n| {
            !n.as_str().starts_with(crate::flexible::PREFIX) || drawn_apart.contains(n)
        });
    }
}

/// The assembly as its default display state shows it: what
/// its thumbnail is drawn from, whatever shows now, and in the bodies'
/// materials and finishes. Each component shows as that state has it, and
/// inside it what the state hides, its part's state and the finishes it
/// sets, as `sync_scene` draws the state showing; nothing isolated or being
/// put down. A component whose part is not known here yet keeps what the
/// engine hides of it now and the looks it has.
pub fn default_picture(doc: &OpenDocument) -> cad_render::scene::Scene {
    let (Some(a), Some(v)) = (doc.state.assembly.as_ref(), doc.assembly.as_ref()) else {
        return doc.scene.picture();
    };
    let default = doc.display.default_state();
    type Looks = std::collections::BTreeMap<ObjectName, Option<cad_render::looks::LookParams>>;
    let mut shown: std::collections::HashMap<ObjectName, (BTreeSet<ObjectName>, Option<Looks>)> =
        Default::default();
    let mut beside: std::collections::HashMap<ObjectName, cad_core::assembly::Placement> =
        Default::default();
    for c in &a.components {
        let (visible, inside) = default.component_shows(&c.name);
        if !visible || c.out() || c.part.missing {
            continue;
        }
        let mut entry: (BTreeSet<ObjectName>, Option<Looks>) = match v.linked.get(&c.part.key()) {
            Some(l) => {
                let inside: Vec<_> = inside.into_iter().collect();
                let drawn = l.drawn_hiding(
                    c.sub.as_deref(),
                    default.shows.get(&c.name).copied(),
                    default.finish_over(&c.name, c.seed()),
                    default.body_finishes_over(&c.name, c.seed()),
                    &inside,
                );
                let hide = l
                    .bodies
                    .iter()
                    .zip(&drawn.bodies)
                    .filter(|(_, x)| x.hidden)
                    .map(|(b, _)| b.mesh.clone())
                    .chain(other_bodies(l, c))
                    .collect();
                (hide, Some(l.looks(&drawn)))
            }
            None => (c.hidden_bodies.iter().cloned().collect(), None),
        };
        // what has moved inside a flexible sub-assembly draws beside it
        let source = doc.scene.source(&c.name);
        let all = || source.iter().flat_map(|s| &s.result.bodies);
        for (name, bodies, at) in crate::flexible::apart_now(v, c) {
            let others = (all().filter_map(|b| b.body.clone())).filter(|b| !bodies.contains(b));
            let hide = others.chain(entry.0.iter().cloned()).collect();
            shown.insert(name.clone(), (hide, entry.1.clone()));
            beside.insert(name, at);
            entry.0.extend(bodies);
        }
        shown.insert(c.name.clone(), entry);
    }
    let mut picture = doc
        .scene
        .picture_showing(&|n| shown.get(n).map(|(hide, _)| hide.clone()));
    // assembled, whatever exploded view shows
    let exploded = crate::exploded::shown(doc).is_some();
    let inside = crate::exploded::inside(doc);
    for o in &mut picture.objects {
        if let Some(at) = beside.get(&o.name) {
            o.transform = at.matrix().as_mat4().to_cols_array_2d();
        }
        if exploded && let Some(c) = a.component(&o.name) {
            o.transform = c.placement.matrix().as_mat4().to_cols_array_2d();
            if inside.contains_key(&o.name)
                && let Some(mesh) = v.meshes.get(&crate::assembly_edit::mesh_key(c))
                && let Some(slot) = doc.scene.slot_of(&o.name)
            {
                let hide = shown.get(&o.name).map(|(hide, _)| hide);
                o.mesh = std::sync::Arc::new(cad_render::MeshData::from_tessellation_hiding(
                    slot,
                    mesh,
                    &|b| hide.is_some_and(|h| h.contains(b)),
                ));
                o.mesh_version += 1;
                o.shared = None;
            }
        }
        if let Some((_, Some(looks))) = shown.get(&o.name) {
            o.group_looks = o
                .mesh
                .group_bodies
                .iter()
                .map(|g| g.as_ref().and_then(|g| looks.get(g).copied().flatten()))
                .collect();
        }
        o.highlight = cad_render::scene::Highlight::None;
        // (Interference Analysis' colours of a pair)
        o.color = None;
    }
    picture
}

/// A limited mate open in the Mate tool says where its part is now, unless
/// that is being changed.
fn read_limited(d: &mut OpenDocument) {
    let (Some(a), Some(v)) = (d.state.assembly.as_ref(), d.assembly.as_mut()) else {
        return;
    };
    let local = v.drag.as_ref().and_then(|g| g.local.as_ref());
    let Some(t) = v.mate.as_mut().filter(|t| t.is_limited() && !t.put) else {
        return;
    };
    let now = (t.mate.as_ref()).and_then(|n| local.and_then(|l| l.reads(n)).or(a.mate(n)?.value));
    if let Some(now) = now {
        t.value = now;
    }
}

/// A drag solved in the app shows where it put every component (as
/// `sync_scene` shows the kernel's answer otherwise).
fn show_local(d: &mut OpenDocument) {
    let local = d
        .assembly
        .as_ref()
        .and_then(|v| v.drag.as_ref())
        .and_then(|g| g.local.as_ref());
    // the assembly's own frame comes after the components
    // (`Assembly::solver_bodies`)
    if let (Some(local), Some(a)) = (local, d.state.assembly.as_mut())
        && local.placements.len() >= a.components.len()
    {
        crate::flexible::put_insides(a, &local.bodies, &local.placements);
        let was: std::collections::HashMap<ObjectName, Placement> = if a.patterns.is_empty() {
            Default::default()
        } else {
            a.components
                .iter()
                .map(|c| (c.name.clone(), c.placement))
                .collect()
        };
        for (c, p) in a
            .components
            .iter_mut()
            .zip(local.placements.iter().copied())
        {
            // (a copy is fixed to the solver, its place where the drag
            // began: it keeps where it shows, and follows its seed below)
            if c.pattern.is_none() {
                c.placement = p;
            }
        }
        // a pattern's copies go with their seed as it is dragged, not once
        // the engine answers: a copy is its seed's place
        // after a fixed step, so it moves as its seed does
        if !was.is_empty() {
            let now: std::collections::HashMap<ObjectName, Placement> = a
                .components
                .iter()
                .map(|c| (c.name.clone(), c.placement))
                .collect();
            for c in a.components.iter_mut() {
                if let Some(x) = &c.pattern
                    && let (Some(from), Some(to)) = (was.get(&x.seed), now.get(&x.seed))
                    && !from.near(to, 1e-12)
                {
                    c.placement = c.placement.then(&from.inverse()).then(to);
                }
            }
        }
    }
    sync_scene(d);
}

/// What goes in shows where the pointer has it, whatever the engine last said
/// (it hears on OK), copies together.
fn show_placing(d: &mut OpenDocument) {
    let placing = d.assembly.as_ref().and_then(|v| v.placing.clone());
    if let Some(p) = placing.filter(|p| p.shift.is_some())
        && let Some(a) = d.state.assembly.as_mut()
    {
        for (name, at) in p.placements() {
            if let Some(c) = a.components.iter_mut().find(|c| c.name == name) {
                c.placement = at;
            }
        }
    }
    sync_scene(d);
}

/// Where `names` take up room in the view, as drawn now: the box round
/// their meshes where their placements put them.
pub(crate) fn group_bounds(
    d: &OpenDocument,
    names: &[(ObjectName, Placement)],
) -> Option<[DVec3; 2]> {
    let mut out: Option<[DVec3; 2]> = None;
    for (name, at) in names {
        let Some(o) = d.scene.objects.iter().find(|o| &o.name == name) else {
            continue;
        };
        let [lo, hi] = o.mesh.bbox;
        let (lo, hi) = (lo.map(f64::from), hi.map(f64::from));
        for i in 0..8 {
            let corner = DVec3::new(
                if i & 1 == 0 { lo[0] } else { hi[0] },
                if i & 2 == 0 { lo[1] } else { hi[1] },
                if i & 4 == 0 { lo[2] } else { hi[2] },
            );
            let p = at.point(corner);
            out = Some(match out {
                None => [p, p],
                Some([a, b]) => [a.min(p), b.max(p)],
            });
        }
    }
    out
}

impl OpenDocument {
    /// The assembly view of an assembly document, made when it opens.
    pub(crate) fn assembly_view(state: &DocumentState) -> Option<AssemblyView> {
        state.assembly.as_ref().map(|_| AssemblyView::default())
    }
}

impl AppState {
    /// `file.new_assembly`, `file.assembly_showcase`, `assembly.*` and the
    /// Mate tool's `mate.*`.
    pub(crate) fn assembly_command(
        &mut self,
        id: &str,
        args: &Value,
        _now: Instant,
    ) -> Option<Result<(), cad_words::Text>> {
        match id {
            "file.new_assembly" => {
                self.new_assembly(args.get("name").and_then(Value::as_str));
                Some(Ok(()))
            }
            "file.assembly_showcase" => Some(self.open_assembly_showcase()),
            _ if id.starts_with("assembly.")
                || id.starts_with("mate.")
                || id.starts_with("pattern.") =>
            {
                // one tool at a time: the pattern's OK or Cancel first; its picks, the planes shown and the
                // pane's tabs go on
                let goes_on = matches!(
                    id,
                    "assembly.pick_datum"
                        | "assembly.toggle_planes"
                        | "assembly.left_tab"
                        | "assembly.linear_pattern"
                        | "assembly.circular_pattern"
                );
                if self.pattern_tool().is_some() && !id.starts_with("pattern.") && !goes_on {
                    return Some(Err(crate::app_state::FINISH_FIRST.into()));
                }
                // and Split Part…'s OK or Cancel
                if self.assembly_splitting()
                    && !id.starts_with("assembly.split")
                    && !matches!(id, "assembly.toggle_planes" | "assembly.left_tab")
                {
                    return Some(Err(crate::app_state::FINISH_FIRST.into()));
                }
                // Make and Dissolve Sub-assembly
                if self.sub_tool().is_some()
                    && !id.starts_with("assembly.sub_")
                    && !matches!(
                        id,
                        "assembly.toggle_planes"
                            | "assembly.left_tab"
                            | "assembly.pick_datum"
                            | "assembly.make_sub_assembly"
                            | "assembly.dissolve_sub_assembly"
                    )
                {
                    return Some(Err(crate::app_state::FINISH_FIRST.into()));
                }
                // an exploded view's tool
                if self.explode_tool().is_some()
                    && !id.starts_with("assembly.explode_")
                    && !matches!(
                        id,
                        "assembly.toggle_planes"
                            | "assembly.left_tab"
                            | "assembly.pick_datum"
                            | "assembly.exploded_view"
                            | "assembly.auto_explode"
                    )
                {
                    return Some(Err(crate::app_state::FINISH_FIRST.into()));
                }
                if let Some(r) = self.exploded_command(id, args) {
                    return Some(r);
                }
                if let Some(r) = self.sub_assembly_command(id, args) {
                    return Some(r);
                }
                if let Some(r) = self.virtual_command(id, args) {
                    return Some(r);
                }
                Some(self.assembly_inner(id, args))
            }
            _ => None,
        }
    }

    pub(crate) fn active_assembly(&self) -> Option<&OpenDocument> {
        self.active().filter(|d| d.state.assembly.is_some())
    }

    pub(crate) fn assembly_doc(&self) -> Result<DocId, cad_words::Text> {
        self.active_assembly()
            .map(|d| d.id)
            .ok_or_else(|| words::OPEN_AN_ASSEMBLY_FIRST.into())
    }

    pub(crate) fn view_mut(&mut self) -> Option<&mut AssemblyView> {
        self.active_mut()
            .filter(|d| d.state.assembly.is_some())
            .and_then(|d| d.assembly.as_mut())
    }

    /// Whether `doc`'s Mate tool holds a step open in it: a mate
    /// previewed, or a build of one out. What would change the document
    /// waits for OK or Cancel (`FINISH_FIRST`, said before anything is
    /// asked of the engine): it would join the preview's step (Suppress,
    /// Fix, Rename) or meet the engine's refusal in its own words (Save,
    /// Delete). Merely waiting for picks holds nothing. A
    /// component going in holds its step open just the same.
    pub(crate) fn mate_previewing(&self, doc: DocId) -> bool {
        self.doc(doc)
            .and_then(|d| d.assembly.as_ref())
            .is_some_and(|v| {
                v.placing.is_some()
                || v.mate.as_ref().is_some_and(|t| t.session || t.busy)
                // a component pattern previewed
                || v.pattern.as_ref().is_some_and(|t| t.session || t.busy)
            })
    }

    /// A component in the active assembly is following the pointer.
    pub fn assembly_placing(&self) -> bool {
        self.active_assembly()
            .and_then(|d| d.assembly.as_ref())
            .is_some_and(|v| v.placing.is_some())
    }

    /// Whether Split Part…'s card is open: a tool as
    /// the others are, Enter and a right-click its OK, no menu over it.
    pub fn assembly_splitting(&self) -> bool {
        self.active_assembly()
            .and_then(|d| d.assembly.as_ref())
            .is_some_and(|v| v.splitting.is_some())
    }

    /// Whether Move or Rotate Component is running.
    pub fn assembly_transforming(&self) -> bool {
        self.active_assembly()
            .and_then(|d| d.assembly.as_ref())
            .is_some_and(|v| v.transform.is_some())
    }

    fn assembly_inner(&mut self, id: &str, args: &Value) -> Result<(), cad_words::Text> {
        let doc = self.assembly_doc()?;
        // what changes the assembly waits for a previewed mate's OK or
        // Cancel
        let changes = matches!(
            id,
            "assembly.insert_browse"
                | "assembly.suppress_mate"
                | "assembly.fix"
                | "assembly.float"
                | "assembly.make_flexible"
                | "assembly.make_rigid"
                | "assembly.rename"
                | "assembly.locate_part"
        );
        if changes && self.mate_previewing(doc) {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        match id {
            "assembly.insert" => self.insert_component(doc, args),
            // an algorithmic part's use
            "assembly.arguments" => self.component_arguments(args),
            "assembly.edit_argument" => self.edit_component_argument(args),
            "assembly.set_argument" => self.set_component_argument(args),
            "assembly.reset_arguments" => self.reset_component_arguments(args),
            "assembly.unlink_argument" => self.unlink_component_argument(args),
            // {"component"?}: Split Part… on it, else the one selected
            "assembly.split_part" => self.split_part(doc, args),
            // {"body"}: a body kept or not on Split Part…'s card
            "assembly.split_tick" if args.get("all").is_some() => {
                self.split_tick_all(args.get("all").and_then(Value::as_bool).unwrap_or(true))
            }
            "assembly.split_tick" => {
                let body = args
                    .get("body")
                    .and_then(Value::as_str)
                    .ok_or(cad_words::Text::from(words::WHICH_BODY))?;
                self.split_tick(ObjectName(body.to_owned()))
            }
            "assembly.split_accept" => self.split_accept(doc),
            "assembly.split_cancel" => {
                if let Some(v) = self.view_mut() {
                    v.splitting = None;
                }
                Ok(())
            }
            // {"on"}: Split parts on the placing card
            "assembly.insert_split" => {
                let on = args.get("on").and_then(Value::as_bool).unwrap_or(true);
                self.insert_split(doc, on)
            }
            // {"body"}: a body ticked or unticked while Split parts is on
            "assembly.insert_tick" => {
                let body = args
                    .get("body")
                    .and_then(Value::as_str)
                    .ok_or(cad_words::Text::from(words::WHICH_BODY))?;
                self.insert_tick(doc, ObjectName(body.to_owned()))
            }
            "assembly.insert_browse" => {
                if !self.files.native {
                    return Err(words::INSERT_FROM_A_FILE_NEEDS_A.into());
                }
                let dir = self
                    .active()
                    .and_then(|d| d.state.path.as_ref())
                    .and_then(|p| p.parent().map(std::path::Path::to_owned))
                    .or_else(|| self.files.last_dir.clone())
                    .unwrap_or_else(crate::files::documents_dir);
                self.files
                    .dialogs
                    .push(crate::files::FileDialog::InsertComponent { dir });
                Ok(())
            }
            "assembly.toggle_inner" => {
                let name = args
                    .get("component")
                    .and_then(Value::as_str)
                    .map(ObjectName::from)
                    .ok_or(cad_words::Text::from(words::WHICH_COMPONENT))?;
                let item: cad_core::assembly::HiddenItem = args
                    .get("item")
                    .and_then(|i| serde_json::from_value(i.clone()).ok())
                    .ok_or(cad_words::Text::from(words::WHICH_PART_OR_BODY_IN_IT))?;
                let hide = !self
                    .active()
                    .and_then(|d| d.state.assembly.as_ref())
                    .and_then(|a| a.component(&name))
                    .ok_or(cad_words::Text::from(words::THAT_COMPONENT_IS_GONE))?
                    .hidden
                    .contains(&item);
                self.set_inner_hidden(doc, vec![(name, item)], hide);
                Ok(())
            }
            // A component's row carried over another, or
            // let go over none (null)
            "assembly.drag_over" => {
                use cad_drawing::outline::DropAt;
                let d = self
                    .active()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                let a = d
                    .state
                    .assembly
                    .as_ref()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                // what the tree lists in an order: components, not a
                // pattern's copies
                let listed = |v: Option<&Value>| {
                    v.and_then(|v| v.get("component"))
                        .and_then(Value::as_str)
                        .map(ObjectName::from)
                        .filter(|n| a.component(n).is_some_and(|c| c.pattern.is_none()))
                };
                // a folder of components takes one in
                let folder = args
                    .get("target")
                    .and_then(|t| t.get("folder"))
                    .and_then(Value::as_u64)
                    .map(|f| f as cad_core::folders::FolderId)
                    .filter(|f| {
                        d.folders
                            .get(*f)
                            .is_some_and(|f| f.tree == cad_core::folders::FolderTree::Components)
                    });
                let (drag, target) = (listed(args.get("drag")), listed(args.get("target")));
                let at = crate::outline_drag::at_of(args);
                let carrying = !args.is_null();
                // a folder carried: never into another
                let carried_folder = args
                    .get("drag")
                    .and_then(|g| g.get("folder"))
                    .and_then(Value::as_u64)
                    .map(|f| f as cad_core::folders::FolderId);
                let lands = carried_folder.and_then(|f| {
                    self.folder_over(
                        cad_core::folders::FolderTree::Components,
                        f,
                        args.get("target").unwrap_or(&Value::Null),
                        at,
                    )
                });
                let v = self
                    .view_mut()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                v.row_drop = match (&drag, target, folder) {
                    _ if carried_folder.is_some() => lands,
                    (Some(g), Some(t), _) if *g != t && at != DropAt::Into => Some((t, at)),
                    (Some(_), None, Some(f)) => {
                        Some((crate::app_state::folders::folder_key(f), at))
                    }
                    _ => None,
                };
                if !carrying {
                    v.row_carried = None;
                }
                Ok(())
            }
            // A mate's row carried in the Mates folder over
            // another, or a folder of mates; null: let go over none
            "assembly.mate_drag_over" => {
                use cad_drawing::outline::DropAt;
                let d = self
                    .active()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                let a = d
                    .state
                    .assembly
                    .as_ref()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                let listed = |v: Option<&Value>| {
                    v.and_then(|v| v.get("mate"))
                        .and_then(Value::as_str)
                        .map(ObjectName::from)
                        .filter(|n| a.mate(n).is_some())
                };
                let folder = args
                    .get("target")
                    .and_then(|t| t.get("folder"))
                    .and_then(Value::as_u64)
                    .map(|f| f as cad_core::folders::FolderId)
                    .filter(|f| {
                        d.folders
                            .get(*f)
                            .is_some_and(|f| f.tree == cad_core::folders::FolderTree::Mates)
                    });
                let (drag, target) = (listed(args.get("drag")), listed(args.get("target")));
                let at = crate::outline_drag::at_of(args);
                let carrying = !args.is_null();
                // a folder carried: never into another
                let carried_folder = args
                    .get("drag")
                    .and_then(|g| g.get("folder"))
                    .and_then(Value::as_u64)
                    .map(|f| f as cad_core::folders::FolderId);
                let lands = carried_folder.and_then(|f| {
                    self.folder_over(
                        cad_core::folders::FolderTree::Mates,
                        f,
                        args.get("target").unwrap_or(&Value::Null),
                        at,
                    )
                });
                let v = self
                    .view_mut()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                v.mate_drop = match (&drag, target, folder) {
                    _ if carried_folder.is_some() => lands,
                    (Some(g), Some(t), _) if *g != t && at != DropAt::Into => Some((t, at)),
                    (Some(_), None, Some(f)) => {
                        Some((crate::app_state::folders::folder_key(f), at))
                    }
                    _ => None,
                };
                if !carrying {
                    v.mate_carried = None;
                }
                Ok(())
            }
            // the carried mate let go where `assembly.mate_drag_over` last
            // said: moved there, into the folder it was let go in or out of
            // every one
            "assembly.mate_drop_row" => {
                // a folder of mates let go: its mates moved
                // together, the folders as they were
                if let Some(f) = args.get("folder").and_then(Value::as_u64) {
                    let v = self
                        .view_mut()
                        .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                    v.mate_carried = None;
                    let Some((target, at)) = v.mate_drop.take() else {
                        return Ok(());
                    };
                    let Some((rows, after)) = self.folder_landing(
                        cad_core::folders::FolderTree::Mates,
                        f as cad_core::folders::FolderId,
                        &target,
                        at,
                    ) else {
                        return Ok(());
                    };
                    return self.reorder_rows(doc, true, rows, after, None);
                }
                let name = args
                    .get("mate")
                    .and_then(Value::as_str)
                    .map(ObjectName::from)
                    .ok_or(cad_words::Text::from(words::WHICH_MATE))?;
                let v = self
                    .view_mut()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                v.mate_carried = None;
                let Some((target, at)) = v.mate_drop.take() else {
                    return Ok(());
                };
                let (into, after) =
                    self.landing(&name, &target, at, cad_core::folders::FolderTree::Mates)?;
                let staged = self.stage_folders(&name, into)?;
                let sent = self.reorder_rows(doc, true, vec![name], after, staged);
                if sent.is_err() {
                    self.folders_settled(doc, false);
                }
                sent
            }
            // the carried row let go where `assembly.drag_over` last said
            "assembly.drop_row" => {
                // a folder of components let go: its
                // components moved together, the folders as they were
                if let Some(f) = args.get("folder").and_then(Value::as_u64) {
                    let v = self
                        .view_mut()
                        .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                    v.row_carried = None;
                    let Some((target, at)) = v.row_drop.take() else {
                        return Ok(());
                    };
                    let Some((rows, after)) = self.folder_landing(
                        cad_core::folders::FolderTree::Components,
                        f as cad_core::folders::FolderId,
                        &target,
                        at,
                    ) else {
                        return Ok(());
                    };
                    return self.reorder_rows(doc, false, rows, after, None);
                }
                let name = args
                    .get("component")
                    .and_then(Value::as_str)
                    .map(ObjectName::from)
                    .ok_or(cad_words::Text::from(words::WHICH_COMPONENT))?;
                let v = self
                    .view_mut()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                v.row_carried = None;
                let Some((target, at)) = v.row_drop.take() else {
                    return Ok(());
                };
                // into the folder it was let go in, or out of every one
                let (into, after) = self.landing(
                    &name,
                    &target,
                    at,
                    cad_core::folders::FolderTree::Components,
                )?;
                let staged = self.stage_folders(&name, into)?;
                let sent = self.reorder_rows(doc, false, vec![name], after, staged);
                if sent.is_err() {
                    self.folders_settled(doc, false);
                }
                sent
            }
            // {"components", "after"?}: put after another, or first
            "assembly.reorder" => {
                let comps: Vec<ObjectName> = args
                    .get("components")
                    .and_then(Value::as_array)
                    .map(|v| {
                        v.iter()
                            .filter_map(Value::as_str)
                            .map(ObjectName::from)
                            .collect()
                    })
                    .unwrap_or_default();
                let after = args
                    .get("after")
                    .and_then(Value::as_str)
                    .map(ObjectName::from);
                self.reorder_components(doc, comps, after)
            }
            "assembly.toggle_visible" => {
                let name = args
                    .get("component")
                    .and_then(Value::as_str)
                    .map(ObjectName::from)
                    .ok_or(cad_words::Text::from(words::WHICH_COMPONENT))?;
                let show = self
                    .active()
                    .and_then(|d| d.state.assembly.as_ref())
                    .and_then(|a| a.component(&name))
                    .map(|c| !c.visible)
                    .ok_or(cad_words::Text::from(words::THAT_COMPONENT_IS_GONE))?;
                self.set_components_visible(doc, vec![name], show);
                Ok(())
            }
            "assembly.mesh_level" => {
                let level = args
                    .get("level")
                    .and_then(Value::as_str)
                    .and_then(cad_core::assembly::MeshLevel::parse)
                    .ok_or(cad_words::Text::from(words::NORMAL_OR_FAST))?;
                let d = self
                    .active()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                let a = d
                    .state
                    .assembly
                    .as_ref()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                let named: Vec<ObjectName> = args
                    .get("components")
                    .and_then(Value::as_array)
                    .map(|v| {
                        v.iter()
                            .filter_map(Value::as_str)
                            .map(ObjectName::from)
                            .collect()
                    })
                    .unwrap_or_default();
                // every use of a component's part, in one step: a part used
                // many times over drawn coarse at once
                let comps = match args.get("every_use_of").and_then(Value::as_str) {
                    Some(of) => {
                        let c = a
                            .component(&ObjectName::from(of))
                            .ok_or(cad_words::Text::from(words::THAT_COMPONENT_IS_GONE))?;
                        a.instances(&c.part).map(|c| c.name.clone()).collect()
                    }
                    None if !named.is_empty() => named,
                    None => selected_components(d),
                };
                if comps.is_empty() {
                    return Err(words::SELECT_THE_COMPONENTS_FIRST.into());
                }
                self.set_components_mesh(doc, comps, level);
                Ok(())
            }
            "assembly.insert_close" => {
                self.place_cancel(doc);
                if let Some(v) = self.view_mut() {
                    v.inserting = false;
                }
                Ok(())
            }
            "assembly.place_accept" => self.place_accept(doc),
            "assembly.place_cancel" => {
                self.place_cancel(doc);
                Ok(())
            }
            "assembly.mate" => self.start_mate(doc),
            "assembly.linear_pattern" | "assembly.circular_pattern" => {
                self.start_component_pattern(doc, id == "assembly.circular_pattern")
            }
            "assembly.edit_pattern" => {
                let name = args
                    .get("pattern")
                    .and_then(Value::as_str)
                    .map(ObjectName::from)
                    .or_else(|| {
                        self.active()
                            .and_then(|d| d.selection.items.first())
                            .map(|i| i.object.clone())
                    })
                    .ok_or(cad_words::Text::from(words::PICK_A_PATTERN_TO_EDIT))?;
                self.edit_pattern(&name)
            }
            "assembly.skip_instance" => {
                let name = args
                    .get("component")
                    .and_then(Value::as_str)
                    .map(ObjectName::from)
                    .or_else(|| {
                        self.active()
                            .and_then(|d| d.selection.items.first())
                            .map(|i| i.object.clone())
                    })
                    .ok_or(SKIP_WHAT)?;
                self.skip_instance(doc, &name)
            }
            "pattern.box" => {
                let i = args.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let t = self
                    .pattern_tool_mut()
                    .ok_or(cad_words::Text::from(words::THE_PATTERN_TOOL_IS_NOT_OPEN))?;
                let last = t.contract().inputs.len() - 1;
                t.active = i.min(last);
                Ok(())
            }
            "pattern.next_box" => {
                let t = self
                    .pattern_tool_mut()
                    .ok_or(cad_words::Text::from(words::THE_PATTERN_TOOL_IS_NOT_OPEN))?;
                t.active = t.next_box();
                Ok(())
            }
            "pattern.unpick" => {
                let i = args.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let t = self
                    .pattern_tool_mut()
                    .ok_or(cad_words::Text::from(words::THE_PATTERN_TOOL_IS_NOT_OPEN))?;
                match args.get("box").and_then(Value::as_u64) {
                    Some(0) => {
                        t.along = None;
                        t.active = 0;
                    }
                    // an instance skipped, made again
                    Some(2) => {
                        if let Some(index) = t.skipped().get(i).copied() {
                            t.toggle_skip(index);
                        }
                        t.active = 2;
                    }
                    // Direction 2's
                    Some(3) => {
                        t.across = None;
                        t.active = crate::assembly_edit::ACROSS_BOX;
                    }
                    _ if i < t.seeds.len() => {
                        t.seeds.remove(i);
                        t.active = 1;
                    }
                    _ => {}
                }
                t.error = None;
                self.pattern_build(doc);
                Ok(())
            }
            "pattern.flip" => {
                let t = self
                    .pattern_tool_mut()
                    .ok_or(cad_words::Text::from(words::THE_PATTERN_TOOL_IS_NOT_OPEN))?;
                match args.get("second").and_then(Value::as_bool) {
                    Some(true) => t.flip_across = !t.flip_across,
                    _ => t.flip = !t.flip,
                }
                self.pattern_build(doc);
                Ok(())
            }
            // Direction 2 on or off
            "pattern.second" => {
                let t = self
                    .pattern_tool_mut()
                    .ok_or(cad_words::Text::from(words::THE_PATTERN_TOOL_IS_NOT_OPEN))?;
                t.toggle_second();
                self.pattern_build(doc);
                Ok(())
            }
            "pattern.equal" => {
                let t = self
                    .pattern_tool_mut()
                    .ok_or(cad_words::Text::from(words::THE_PATTERN_TOOL_IS_NOT_OPEN))?;
                t.equal = !t.equal;
                // all round, or a step apart: the angle each reads as
                if t.equal && t.angle < 360.0 && (t.angle * f64::from(t.count - 1)) <= 360.0 {
                    t.angle = (t.angle * f64::from(t.count)).min(360.0);
                } else if !t.equal {
                    t.angle /= f64::from(t.count.max(1));
                }
                self.pattern_build(doc);
                Ok(())
            }
            "pattern.type" => {
                let field = crate::assembly_edit::PatternField::named(
                    args.get("field").and_then(Value::as_str),
                )
                .unwrap_or(crate::assembly_edit::PatternField::Gap);
                let units = self.units();
                let vars = self
                    .active()
                    .map(|d| d.state.variables().to_vec())
                    .unwrap_or_default();
                let t = self
                    .pattern_tool_mut()
                    .ok_or(cad_words::Text::from(words::THE_PATTERN_TOOL_IS_NOT_OPEN))?;
                // another field typed in is kept first
                if t.entry.is_some() && t.typing != field {
                    if t.commit_entry(&cad_core::units::Vars(&vars)) {
                        self.pattern_build(doc);
                    }
                }
                let t = self
                    .pattern_tool_mut()
                    .ok_or(cad_words::Text::from(words::THE_PATTERN_TOOL_IS_NOT_OPEN))?;
                if t.entry.is_none() {
                    // a variable that varies by configuration is set in its
                    // table alone (as a mate's value)
                    if t.expression(field)
                        .is_some_and(|e| crate::value_field::locked(e, &vars))
                    {
                        t.refused = Some(field);
                        return Ok(());
                    }
                    t.refused = None;
                    t.typing = field;
                    let expression = t.expression(field).map(str::to_owned);
                    t.entry = Some(crate::value_field::ValueField::open(
                        t.value(field),
                        expression.as_deref(),
                        t.kind(field),
                        units,
                        &cad_core::units::Vars(&vars),
                    ));
                }
                Ok(())
            }
            "pattern.accept" => self.pattern_accept(doc),
            "pattern.cancel" => {
                self.pattern_close(doc, false);
                Ok(())
            }
            "assembly.pick_datum" => self.pick_datum(args),
            "assembly.pick_inner" => self.pick_inner(args),
            "assembly.toggle_planes" => {
                if let Some(v) = self.view_mut() {
                    v.show_datums = !v.show_datums;
                }
                Ok(())
            }
            "assembly.edit_mate" => {
                let name = args
                    .get("mate")
                    .and_then(Value::as_str)
                    .map(ObjectName::from)
                    .or_else(|| {
                        self.active()
                            .and_then(|d| d.selection.items.first())
                            .map(|i| i.object.clone())
                    })
                    .ok_or(cad_words::Text::from(words::PICK_A_MATE_TO_EDIT))?;
                self.edit_mate(doc, &name)
            }
            "assembly.suppress_mate" => {
                let d = self
                    .active()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                let a = d
                    .state
                    .assembly
                    .as_ref()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                let mates: Vec<ObjectName> = d
                    .selection
                    .items
                    .iter()
                    .filter(|i| a.mate(&i.object).is_some())
                    .map(|i| i.object.clone())
                    .collect();
                if mates.is_empty() {
                    return Err(words::SELECT_MATES_IN_THE_MATES_FOLDER.into());
                }
                let suppress = !mates
                    .iter()
                    .all(|m| a.mate(m).is_some_and(|m| m.suppressed));
                self.assembly_job(doc, words::SUPPRESS, words::SUPPRESSING.text(), move |k| {
                    block(k.mate_suppress(doc, mates, suppress))
                });
                Ok(())
            }
            "assembly.suppress_component" => {
                let d = self
                    .active()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                let a = d
                    .state
                    .assembly
                    .as_ref()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                // named, else what is selected: whole components alone, a row
                // inside a sub-assembly (its own selection) never
                let named: Option<Vec<ObjectName>> =
                    args.get("components").and_then(Value::as_array).map(|l| {
                        l.iter()
                            .filter_map(Value::as_str)
                            .map(ObjectName::from)
                            .collect()
                    });
                let components: Vec<ObjectName> = named
                    .unwrap_or_else(|| {
                        d.selection
                            .items
                            .iter()
                            .filter(|i| i.element.is_none())
                            .map(|i| i.object.clone())
                            .collect()
                    })
                    .into_iter()
                    .filter(|n| a.component(n).is_some())
                    .collect();
                if components.is_empty() {
                    let inside = d
                        .assembly
                        .as_ref()
                        .is_some_and(|v| !v.inner_picks.is_empty());
                    return Err(if inside {
                        words::ONLY_THE_ASSEMBLYS_OWN_COMPONENTS_ARE.into()
                    } else {
                        words::SELECT_THE_COMPONENTS_TO_SUPPRESS.into()
                    });
                }
                let suppress = !components
                    .iter()
                    .all(|n| a.component(n).is_some_and(|c| c.out()));
                self.assembly_job(
                    doc,
                    if suppress {
                        words::SUPPRESS
                    } else {
                        words::UNSUPPRESS
                    },
                    if suppress {
                        words::SUPPRESSING.text()
                    } else {
                        words::UNSUPPRESSING.text()
                    },
                    move |k| block(k.component_suppress(doc, components, suppress)),
                );
                Ok(())
            }
            "assembly.move_component" | "assembly.rotate_component" => {
                let motion = if id == "assembly.move_component" {
                    Motion::Move
                } else {
                    Motion::Rotate
                };
                // a tool with the shared gizmo: one tool's panel at a time. A mate previewed
                // is kept as OK keeps it, then this starts once it is in (it was refused);
                // one that cannot be kept stays, saying why
                if self.mate_previewing(doc) {
                    self.mate_accept(doc)?;
                    self.wait_then(id, args.clone());
                    self.run_pending_start();
                    return Ok(());
                }
                let inside = self.loose_pick();
                if let Some(v) = self.view_mut() {
                    v.motion = motion;
                    v.mate = None;
                    v.inserting = false;
                    if inside.is_none() {
                        v.inner_picks.clear();
                    }
                    v.transform = Some(Transform {
                        inside,
                        ..Transform::new(motion)
                    });
                }
                Ok(())
            }
            "assembly.transform_accept" => self.transform_accept(doc),
            // G and R on the selection
            "assembly.grab_move" => self.grab_start(false),
            "assembly.grab_rotate" => self.grab_start(true),
            "assembly.grab_accept" => self.grab_accept(),
            "assembly.grab_cancel" => {
                self.grab_cancel();
                Ok(())
            }
            "assembly.transform_cancel" => {
                // several taken by a handle still held go back where they
                // were: the engine never heard of where they show
                let starts = self
                    .view_mut()
                    .and_then(|v| v.transform.take())
                    .map(|t| t.starts)
                    .unwrap_or_default();
                self.assembly_group_restore(&starts);
                Ok(())
            }
            "assembly.transform_type" => {
                let units = self.units();
                let t = self.view_mut().and_then(|v| v.transform.as_mut()).ok_or(
                    cad_words::Text::from(words::MOVE_OR_ROTATE_COMPONENT_IS_NOT),
                )?;
                // typed in already: a click places the caret
                if t.entry.is_none() {
                    t.entry = Some(crate::value_field::ValueField::open(
                        0.0,
                        None,
                        t.value_kind(),
                        units,
                        &cad_core::units::NoScope,
                    ));
                }
                Ok(())
            }
            "assembly.fix" | "assembly.float" => {
                let d = self
                    .active()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                let comps = selected_components(d);
                if comps.is_empty() {
                    return Err(words::SELECT_COMPONENTS_TO_FIX_OR_FLOAT.into());
                }
                let fixed = id == "assembly.fix";
                let (what, doing) = if fixed {
                    (words::FIX, words::FIXING)
                } else {
                    (words::FLOAT, words::FLOATING)
                };
                self.assembly_job(doc, what, doing.text(), move |k| {
                    block(k.assembly_fix(doc, comps, fixed))
                });
                Ok(())
            }
            "assembly.make_flexible" | "assembly.make_rigid" => {
                self.set_flexible(doc, id == "assembly.make_flexible")
            }
            "assembly.component_state" => self.set_component_state(args),
            "assembly.component_finish" => self.set_component_finish(args),
            "assembly.hide" => {
                let d = self
                    .active()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                let a = d
                    .state
                    .assembly
                    .as_ref()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                let picks = d.assembly.as_ref().map_or(&[][..], |v| &v.inner_picks);
                if !picks.is_empty() {
                    let (hide, items) = crate::assembly_edit::inner_toggle(a, picks);
                    if items.is_empty() {
                        return Err(words::IT_IS_INSIDE_SOMETHING_HIDDEN_SHOW.into());
                    }
                    self.set_inner_hidden(doc, items, hide);
                    return Ok(());
                }
                let comps = selected_to_show(d);
                if comps.is_empty() {
                    return Err(words::SELECT_COMPONENTS_TO_HIDE_OR_SHOW.into());
                }
                // H on what shows hides it, on what is hidden shows it
                let show = comps
                    .iter()
                    .all(|c| a.component(c).is_some_and(|c| !c.visible));
                self.set_components_visible(doc, comps, show);
                Ok(())
            }
            "assembly.show_all" => {
                let d = self
                    .active()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                let a = d
                    .state
                    .assembly
                    .as_ref()
                    .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
                let hidden: Vec<ObjectName> = a
                    .components
                    .iter()
                    .filter(|c| !c.visible)
                    .map(|c| c.name.clone())
                    .collect();
                if let Some(v) = self.view_mut() {
                    v.isolated.clear();
                }
                if !hidden.is_empty() {
                    self.set_components_visible(doc, hidden, true);
                }
                Ok(())
            }
            "assembly.isolate" => self.isolate(),
            "assembly.transparent" => self.toggle_transparent(),
            "assembly.exit_isolate" => {
                self.exit_isolate();
                Ok(())
            }
            "assembly.open_part" => self.open_part_of_selection(args),
            "assembly.locate_part" => self.locate_part(doc, args),
            "assembly.rename" => self.rename_assembly_item(args),
            "assembly.left_tab" => {
                let tab = match args.get("tab").and_then(Value::as_str) {
                    Some("variables") => crate::feature_tree::PartTab::Variables,
                    _ => crate::feature_tree::PartTab::Features,
                };
                if let Some(d) = self.active_mut() {
                    d.left_tab = tab;
                }
                Ok(())
            }
            "mate.kind" => {
                let kind: MateKind = args
                    .get("kind")
                    .cloned()
                    .and_then(|k| serde_json::from_value(k).ok())
                    .ok_or(cad_words::Text::from(words::WHICH_MATE))?;
                // where they were before the preview moved them
                let now = self
                    .mate_entities()
                    .ok_or(cad_words::Text::from(words::PICK_TWO_ENTITIES_FIRST))?;
                let t = self
                    .mate_tool_mut()
                    .ok_or(cad_words::Text::from(words::THE_MATE_TOOL_IS_NOT_OPEN))?;
                let (a, b) = t.placed.unwrap_or(now);
                if !t.kinds.contains(&kind) {
                    return Err(words::display_name_does_not_take_these(&kind.shown()));
                }
                t.set_kind(kind, &a, &b);
                self.mate_build(doc);
                Ok(())
            }
            "mate.align" => {
                let t = self
                    .mate_tool_mut()
                    .ok_or(cad_words::Text::from(words::THE_MATE_TOOL_IS_NOT_OPEN))?;
                if !t.aligns() {
                    return Err(words::THIS_MATE_HAS_NO_ALIGNMENT_TO.into());
                }
                t.align = t.align.flipped();
                self.mate_build(doc);
                Ok(())
            }
            "mate.flip" => {
                let t = self
                    .mate_tool_mut()
                    .ok_or(cad_words::Text::from(words::THE_MATE_TOOL_IS_NOT_OPEN))?;
                if !t.flips() {
                    return Err(words::ONLY_A_DISTANCE_OR_A_TANGENT.into());
                }
                t.flip = !t.flip;
                // as far the other way, where it moves between limits
                t.put = t.is_limited();
                self.mate_build(doc);
                Ok(())
            }
            // {"on"?}: none, the other of on and off
            "mate.limits" => {
                let on = args.get("on").and_then(Value::as_bool);
                let vars = self
                    .active()
                    .map(|d| d.state.variables().to_vec())
                    .unwrap_or_default();
                let units = self.units();
                let t = self
                    .mate_tool_mut()
                    .ok_or(cad_words::Text::from(words::THE_MATE_TOOL_IS_NOT_OPEN))?;
                if !t.kind.is_some_and(MateKind::has_value) {
                    return Err(words::ONLY_A_DISTANCE_OR_AN_ANGLE.into());
                }
                t.set_limited(on.unwrap_or(!t.limited));
                // with no end yet, the first is what comes next
                let empty = t.is_limited() && t.limits == Default::default();
                if empty {
                    t.type_value(MateField::Least, &vars, units);
                }
                self.mate_build(doc);
                Ok(())
            }
            "mate.align_axes" => {
                let t = self
                    .mate_tool_mut()
                    .ok_or(cad_words::Text::from(words::THE_MATE_TOOL_IS_NOT_OPEN))?;
                if !t.aligns_axes() {
                    return Err(words::ALIGN_AXES_TAKES_AN_ORIGIN_ON.into());
                }
                t.align_axes = !t.align_axes;
                self.mate_build(doc);
                Ok(())
            }
            "mate.type_value" => {
                let vars = self
                    .active()
                    .map(|d| d.state.variables().to_vec())
                    .unwrap_or_default();
                let units = self.units();
                let t = self
                    .mate_tool_mut()
                    .ok_or(cad_words::Text::from(words::THE_MATE_TOOL_IS_NOT_OPEN))?;
                let field = MateField::named(args.get("field").and_then(Value::as_str));
                // a click on another of its fields takes what was typed in the
                // one before
                if t.entry.is_some() && t.typing != field {
                    let changed = t.commit_entry(&cad_core::units::Vars(&vars));
                    // one its limits refuse is let go: the click may be to
                    // change them
                    t.entry = None;
                    t.type_value(field, &vars, units);
                    if changed {
                        self.mate_build(doc);
                    }
                    return Ok(());
                }
                t.type_value(field, &vars, units);
                Ok(())
            }
            "mate.unpick" => {
                let index = args.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let t = self
                    .mate_tool_mut()
                    .ok_or(cad_words::Text::from(words::THE_MATE_TOOL_IS_NOT_OPEN))?;
                if t.editing.is_some() {
                    t.let_go(index);
                } else if index < t.picks.len() {
                    let r = t.picks[index].clone();
                    t.pick(r);
                }
                self.mate_restart(doc);
                Ok(())
            }
            "mate.accept" => self.mate_accept(doc),
            "mate.cancel" => {
                let t = self
                    .mate_tool_mut()
                    .ok_or(cad_words::Text::from(words::THE_MATE_TOOL_IS_NOT_OPEN))?;
                if t.entry.take().is_some() {
                    return Ok(());
                }
                self.mate_close(doc, false);
                Ok(())
            }
            _ => Err(words::id_is_not_built_yet(&id)),
        }
    }

    // ------------------------------------------------------------ documents

    /// A new assembly, `called` that, else AssemblyN.
    pub(crate) fn new_assembly(&mut self, called: Option<&str>) {
        let n = self
            .documents
            .iter()
            .filter(|d| d.state.assembly.is_some())
            .count()
            + 1;
        let label = match called.map(str::trim).filter(|c| !c.is_empty()) {
            Some(c) => c.to_owned(),
            None => format!("Assembly{n}"),
        };
        let task = Task::named(words::creating_label(&label).to_string());
        self.worker.submit_as(task, move |k| {
            let made = block(async {
                let info = k.doc_new_assembly(&label).await?;
                k.doc_tree(info.id).await
            });
            match made {
                Ok(tree) => KernelReply::DocCreated { tree },
                Err(e) => KernelReply::Failed {
                    doc: None,
                    what: words::NEW_ASSEMBLY.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            }
        });
    }

    /// The assembly showcase (`cad_kernel::showcase::build_assembly`):
    /// the showcase part and more, every mate kind. Needs FreeCAD.
    fn open_assembly_showcase(&mut self) -> Result<(), cad_words::Text> {
        if !self.kernel_solids {
            return Err(words::THE_ASSEMBLY_SHOWCASE_NEEDS_A_REAL.into());
        }
        self.worker.submit_as(
            Task::named(words::BUILDING_THE_ASSEMBLY_SHOWCASE.text()),
            move |k| match block(cad_kernel::showcase::assembly::build(k)) {
                Ok(tree) => KernelReply::ShowcaseBuilt {
                    tree,
                    problem: None,
                },
                Err(e) => match e.doc.map(|doc| block(k.doc_tree(doc))) {
                    Some(Ok(tree)) => KernelReply::ShowcaseBuilt {
                        tree,
                        problem: Some(words::the_e(&e)),
                    },
                    _ => KernelReply::Failed {
                        doc: None,
                        what: words::OPEN_ASSEMBLY_SHOWCASE.into(),
                        message: cad_words::Text::verbatim(e.to_string()),
                        leave_sketch: false,
                    },
                },
            },
        );
        Ok(())
    }

    /// The assembly's tree and the meshes it lacks, after it opened or
    /// changed (undo, redo, a part changed).
    pub(crate) fn refresh_assembly(&mut self, doc: DocId) {
        let have = self.fresh_meshes(doc);
        let mesh = self.view_mesh();
        if let Some(v) = self.doc_mut(doc).and_then(|d| d.assembly.as_mut()) {
            v.meshes_coming = true;
        }
        // its first meshes: the Loading card counts the parts
        let step = self
            .doc(doc)
            .filter(|d| d.loading)
            .map(|d| d.load_step.clone());
        self.worker.submit(move |k| {
            let got = block(async {
                let tree = k.doc_tree(doc).await?;
                let meshes = meshes_counted(k, mesh, doc, &tree, &have, step.as_ref()).await;
                if let Some(step) = &step {
                    step.set(words::DRAWING.text());
                }
                Ok::<_, cad_kernel::KernelError>((tree, meshes))
            });
            match got {
                Ok((tree, meshes)) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Changed {
                        tree: Box::new(tree),
                        made: vec![],
                        meshes,
                    },
                },
                Err(e) => KernelReply::Failed {
                    doc: Some(doc),
                    what: words::SHOW_THE_ASSEMBLY.into(),
                    message: human_text(&e),
                    leave_sketch: false,
                },
            }
        });
    }

    /// The parts whose meshes the assembly has up to date.
    pub(crate) fn fresh_meshes(&self, doc: DocId) -> BTreeSet<String> {
        let Some(d) = self.documents.iter().find(|d| d.id == doc) else {
            return BTreeSet::new();
        };
        let Some(v) = d.assembly.as_ref() else {
            return BTreeSet::new();
        };
        // only a file a component uses now: one left (another version pinned)
        // is not told of its part's edits, so its mesh is as it was then, and
        // taken again when a component comes back to it (a part's work
        // followed again showed it as it had been)
        let used: BTreeSet<String> = d
            .state
            .assembly
            .iter()
            .flat_map(|a| a.components.iter().map(|c| c.part.key()))
            .collect();
        // at either level: one set back to the level it had is the mesh
        // held, not asked again
        v.meshes
            .keys()
            .filter(|k| {
                !v.stale.contains(*k) && used.contains(crate::assembly_edit::part_of_mesh(k))
            })
            .cloned()
            .collect()
    }

    /// Runs an assembly change and shows what it left (with meshes for
    /// new parts); `doing` names it should it hold the app ("Fixing").
    pub(crate) fn assembly_job(
        &mut self,
        doc: DocId,
        what: cad_words::Msg,
        doing: impl std::fmt::Display,
        job: impl FnOnce(
            &cad_kernel::KernelClient,
        )
            -> Result<cad_protocol::assembly::AssemblyResult, cad_kernel::KernelError>
        + Send
        + 'static,
    ) {
        let have = self.fresh_meshes(doc);
        let mesh = self.view_mesh();
        self.worker
            .submit_as(Task::named(doing.to_string()), move |k| match job(k) {
                Ok(r) => {
                    let meshes = block(meshes_for(k, mesh, doc, &r.tree, &have));
                    KernelReply::Assembly {
                        doc,
                        reply: AssemblyReply::Changed {
                            tree: Box::new(r.tree),
                            // a paste's copies, else what was made
                            made: if r.copies.is_empty() {
                                r.made.into_iter().collect()
                            } else {
                                r.copies
                            },
                            meshes,
                        },
                    }
                }
                Err(e) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Failed {
                        what: what.into(),
                        message: crate::app_state::human_text(&e),
                    },
                },
            });
    }

    /// Hides or shows something inside a component, in this assembly alone.
    /// What shows: nothing holds the app for it, as a component's own eye.
    fn set_inner_hidden(
        &mut self,
        doc: DocId,
        items: Vec<(ObjectName, cad_core::assembly::HiddenItem)>,
        hide: bool,
    ) {
        let have = self.fresh_meshes(doc);
        let mesh = self.view_mesh();
        let what = if hide { words::HIDE } else { words::SHOW };
        self.worker.submit_as(Task::Background, move |k| {
            let got = block(async {
                // several at once are one step of the Undo
                let several = items.len() > 1;
                if several {
                    k.transaction_begin(doc, what).await?;
                }
                let mut tree = None;
                for (component, item) in items {
                    match k.assembly_set_hidden(doc, component, item, hide).await {
                        Ok(r) => tree = Some(r.tree),
                        Err(e) => {
                            if several {
                                let _ = k.transaction_abort(doc).await;
                            }
                            return Err(e);
                        }
                    }
                }
                if several {
                    k.transaction_commit(doc).await?;
                }
                match tree {
                    Some(tree) if !several => Ok(tree),
                    _ => k.doc_tree(doc).await,
                }
            });
            match got {
                Ok(tree) => {
                    let meshes = block(meshes_for(k, mesh, doc, &tree, &have));
                    KernelReply::Assembly {
                        doc,
                        reply: AssemblyReply::Changed {
                            tree: Box::new(tree),
                            made: vec![],
                            meshes,
                        },
                    }
                }
                Err(e) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Failed {
                        what: what.into(),
                        message: crate::app_state::human_text(&e),
                    },
                },
            }
        });
    }

    /// What a component of a part open here starts with hidden in it:
    /// nothing. A new use shows its part's default display state, which the
    /// app applies as it draws it; said, so an engine
    /// reading the part's file starts it with nothing either. None: it is not
    /// a part.
    fn hidden_in_tab(&self, d: &OpenDocument, _into: DocId) -> Option<Vec<ObjectName>> {
        d.state.part.as_ref()?;
        Some(vec![])
    }

    /// How finely components are drawn: one undo step,
    /// the meshes of the level asked as they are not held yet; nothing
    /// holds the app.
    pub(crate) fn set_components_mesh(
        &mut self,
        doc: DocId,
        comps: Vec<ObjectName>,
        level: cad_core::assembly::MeshLevel,
    ) {
        let have = self.fresh_meshes(doc);
        let mesh = self.view_mesh();
        self.worker.submit_as(Task::Background, move |k| {
            let got = block(async {
                let tree = k.assembly_set_mesh(doc, comps, level).await?.tree;
                let meshes = meshes_for(k, mesh, doc, &tree, &have).await;
                Ok::<_, cad_kernel::KernelError>((tree, meshes))
            });
            match got {
                Ok((tree, meshes)) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Changed {
                        tree: Box::new(tree),
                        made: vec![],
                        meshes,
                    },
                },
                Err(e) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Failed {
                        what: words::MESH_QUALITY.into(),
                        message: crate::app_state::human_text(&e),
                    },
                },
            }
        });
    }

    /// `assembly.isolate` (Isolate): only the
    /// components selected show, another level inside what is isolated
    /// already, and the selection goes, so the same key with nothing
    /// selected goes out that level again.
    fn isolate(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let v = d
            .assembly
            .as_ref()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        // what is being moved or put down is the selection's
        if v.placing.is_some() || v.transform.is_some() {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        let mut comps: BTreeSet<ObjectName> = selected_to_show(d).into_iter().collect();
        let nothing =
            d.selection.items.is_empty() && v.inner_picks.is_empty() && v.datum_picks.is_empty();
        if nothing && !v.isolated.is_empty() {
            self.exit_isolate();
            return Ok(());
        }
        // a mate or what is inside a component is no component
        if comps.is_empty() {
            return Err(words::SELECT_THE_COMPONENTS_TO_ISOLATE.into());
        }
        // inside the level before: what it leaves out stays out
        if let Some(only) = v.isolated.last() {
            comps.retain(|c| only.contains(c));
            if comps.is_empty() {
                return Err(words::SELECT_COMPONENTS_THAT_SHOW_TO_ISOLATE.into());
            }
        }
        let n = comps.len();
        let levels = v.isolated.len() + 1;
        if let Some(d) = self.active_mut() {
            d.selection.clear();
            if let Some(v) = d.assembly.as_mut() {
                v.inner_picks.clear();
                v.isolated.push(comps);
            }
        }
        let said = words::levels_n_component_else_showing(isolated_text(levels), n);
        // the key's hint beside it, as the status line says it
        let said = match self.isolate_out_hint() {
            Some(hint) => cad_words::app::clauses(said, hint),
            None => said,
        };
        self.say_status(said, false);
        Ok(())
    }

    /// `assembly.transparent`: the components selected made
    /// transparent, so clicks go through them to what is behind or inside;
    /// when every one of them is already, opaque again. The selection goes,
    /// as a transparent component cannot be clicked to take it out.
    fn toggle_transparent(&mut self) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let v = d
            .assembly
            .as_ref()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        if v.placing.is_some() || v.transform.is_some() {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        let comps = selected_to_show(d);
        if comps.is_empty() {
            return Err(words::SELECT_THE_COMPONENTS_TO_MAKE_TRANSPARENT.into());
        }
        let opaque = comps.iter().all(|c| v.transparent.contains(c));
        let n = comps.len();
        if let Some(d) = self.active_mut() {
            d.selection.clear();
            if let Some(v) = d.assembly.as_mut() {
                for c in comps {
                    if opaque {
                        v.transparent.remove(&c);
                    } else {
                        v.transparent.insert(c);
                    }
                }
            }
        }
        self.say_status(
            if opaque {
                words::opaque_again_clicks_land_on_it(n)
            } else {
                words::clicks_now_go_through_it_right(n)
            },
            false,
        );
        Ok(())
    }

    /// How to go out a level of Isolate, by its key here: "Press . with
    /// nothing selected to go out one level".
    fn isolate_out_hint(&self) -> Option<cad_words::Text> {
        self.key_label("assembly.isolate")
            .map(|k| words::press_k_with_nothing_selected_to(&k))
    }

    /// `assembly.exit_isolate`, and Isolate with nothing selected: one
    /// level of Isolate out, what showed before it showing again.
    fn exit_isolate(&mut self) {
        let Some(v) = self.view_mut() else {
            return;
        };
        v.isolated.pop();
        let left = v.isolated.len();
        self.say_status(
            match left {
                0 => words::ISOLATE_IS_OFF.into(),
                n => isolated_text(n),
            },
            false,
        );
    }

    /// Components put just after another, or first: one
    /// undo step of the engine's, a change to the assembly.
    /// Where a row of `tree` let go on `target` (a row, or a folder's key)
    /// at `at` lands: the folder it goes in
    /// (one of its rows let go next to, or the folder's row; above a folder's
    /// row, none), and the row it goes after (none: first).
    fn landing(
        &self,
        name: &ObjectName,
        target: &ObjectName,
        at: cad_drawing::outline::DropAt,
        tree: cad_core::folders::FolderTree,
    ) -> Result<(Option<cad_core::folders::FolderId>, Option<ObjectName>), cad_words::Text> {
        use cad_drawing::outline::DropAt;
        let d = self.active().ok_or(words::OPEN_AN_ASSEMBLY_FIRST)?;
        let order = d.folder_order(tree);
        let list: Vec<&ObjectName> = order.iter().filter(|n| *n != name).collect();
        let before = |t: &ObjectName| {
            list.iter()
                .position(|n| *n == t)
                .and_then(|i| i.checked_sub(1))
                .map(|i| list[i].clone())
        };
        let key = target
            .as_str()
            .strip_prefix("__folder:")
            .and_then(|n| n.parse().ok());
        Ok(match key {
            // a folder's row: into it, after the last it holds; above it,
            // before the first, in none
            Some(id) => {
                let span = d
                    .folders
                    .spans(tree, &order)
                    .into_iter()
                    .find(|s| s.id == id);
                let Some(s) = span else {
                    return Ok((None, None));
                };
                match at {
                    DropAt::Before => (None, before(&order[s.start])),
                    _ => {
                        let last = order[s.start..=s.end].iter().rev().find(|n| *n != name);
                        (Some(id), last.cloned())
                    }
                }
            }
            // a row: next to it, in its folder
            None => {
                let into = d.folders.folder_of(tree, &order, target);
                let after = match at {
                    DropAt::After => Some(target.clone()),
                    _ => before(target),
                };
                (into, after)
            }
        })
    }

    /// Folder `id` of `tree` carried over a row of it:
    /// where it would land, the row and where, or nowhere. It goes before
    /// or after a row outside every folder, before another folder's row or
    /// after it closed, or after another folder's last row, which is after
    /// that folder: never inside one, as folders do not nest.
    fn folder_over(
        &self,
        tree: cad_core::folders::FolderTree,
        id: cad_core::folders::FolderId,
        target: &Value,
        at: cad_drawing::outline::DropAt,
    ) -> Option<(ObjectName, cad_drawing::outline::DropAt)> {
        use crate::app_state::folders::folder_key;
        use cad_core::folders::FolderTree;
        use cad_drawing::outline::DropAt;
        let d = self.active()?;
        let order = d.folder_order(tree);
        if let Some(f) = target
            .get("folder")
            .and_then(Value::as_u64)
            .map(|f| f as cad_core::folders::FolderId)
        {
            if f == id || d.folders.get(f).is_none_or(|g| g.tree != tree) {
                return None;
            }
            let open = d.expanded.contains(&folder_key(f));
            return match at {
                DropAt::Before => Some((folder_key(f), DropAt::Before)),
                _ if !open => Some((folder_key(f), DropAt::After)),
                _ => None,
            };
        }
        let kind = if tree == FolderTree::Mates {
            "mate"
        } else {
            "component"
        };
        let t = target
            .get(kind)
            .and_then(Value::as_str)
            .map(ObjectName::from)?;
        let i = order.iter().position(|n| *n == t)?;
        if at == DropAt::Into {
            return None;
        }
        match d
            .folders
            .spans(tree, &order)
            .into_iter()
            .find(|s| s.holds(i))
        {
            Some(s) if s.id == id => None,
            Some(s) if !(at == DropAt::After && i == s.end) => None,
            _ => Some((t, at)),
        }
    }

    /// Where folder `id` let go over `target` (its row's key, or a
    /// folder's) at `at` puts its rows: them, in order, and the row they
    /// go after (none: first). None where it is not over its tree.
    fn folder_landing(
        &self,
        tree: cad_core::folders::FolderTree,
        id: cad_core::folders::FolderId,
        target: &ObjectName,
        at: cad_drawing::outline::DropAt,
    ) -> Option<(Vec<ObjectName>, Option<ObjectName>)> {
        use cad_drawing::outline::DropAt;
        let d = self.active()?;
        let order = d.folder_order(tree);
        let spans = d.folders.spans(tree, &order);
        let mine = spans.iter().find(|s| s.id == id)?;
        let rows: Vec<ObjectName> = order[mine.start..=mine.end].to_vec();
        let rest: Vec<&ObjectName> = order.iter().filter(|n| !rows.contains(n)).collect();
        let before = |t: &ObjectName| {
            rest.iter()
                .position(|n| *n == t)
                .and_then(|i| i.checked_sub(1))
                .map(|i| rest[i].clone())
        };
        let other = target
            .as_str()
            .strip_prefix("__folder:")
            .and_then(|n| n.parse::<cad_core::folders::FolderId>().ok());
        let after = match other {
            Some(f) => {
                let s = spans.iter().find(|s| s.id == f)?;
                match at {
                    DropAt::Before => before(&order[s.start]),
                    _ => Some(order[s.end].clone()),
                }
            }
            None => match at {
                DropAt::After => Some(target.clone()),
                _ => before(target),
            },
        };
        Some((rows, after))
    }

    fn reorder_components(
        &mut self,
        doc: DocId,
        comps: Vec<ObjectName>,
        after: Option<ObjectName>,
    ) -> Result<(), cad_words::Text> {
        self.reorder_rows(doc, false, comps, after, None)
    }

    /// Components, or mates, put after another or first: one
    /// undo step, with the folders' change a drag staged with it
    /// (`stage_folders`) in the same transaction.
    fn reorder_rows(
        &mut self,
        doc: DocId,
        mates: bool,
        rows: Vec<ObjectName>,
        after: Option<ObjectName>,
        staged: Option<u64>,
    ) -> Result<(), cad_words::Text> {
        if rows.is_empty() {
            return Err(if mates {
                words::WHICH_MATE
            } else {
                words::WHICH_COMPONENT
            }
            .into());
        }
        if self.assembly_tool_running() {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        if let Some(why) = self.pdm_refuse_change(doc) {
            return Err(why.into());
        }
        let have = self.fresh_meshes(doc);
        let mesh = self.view_mesh();
        let step = if mates {
            cad_core::assembly::MATE_REORDER_STEP
        } else {
            cad_core::assembly::REORDER_STEP
        };
        let step = cad_words::StepName::plain(step);
        self.worker.submit_as(Task::Background, move |k| {
            let got = block(async {
                let reorder = async {
                    if mates {
                        k.mate_reorder(doc, rows, after).await
                    } else {
                        k.assembly_reorder(doc, rows, after).await
                    }
                };
                let tree = match staged {
                    None => reorder.await?.tree,
                    Some(number) => {
                        k.transaction_begin(doc, step.clone()).await?;
                        let made = async {
                            k.part_library_step(cad_protocol::methods::part::LibraryStepParams {
                                doc,
                                name: step,
                                step: number,
                                renames: vec![],
                            })
                            .await?;
                            reorder.await
                        }
                        .await;
                        match made {
                            Ok(_) => {
                                k.transaction_commit(doc).await?;
                                k.doc_tree(doc).await?
                            }
                            Err(e) => {
                                let _ = k.transaction_abort(doc).await;
                                return Err(e);
                            }
                        }
                    }
                };
                let meshes = meshes_for(k, mesh, doc, &tree, &have).await;
                Ok::<_, cad_kernel::KernelError>((tree, meshes))
            });
            match got {
                Ok((tree, meshes)) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Changed {
                        tree: Box::new(tree),
                        made: vec![],
                        meshes,
                    },
                },
                Err(e) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Failed {
                        what: words::REORDER.into(),
                        message: crate::app_state::human_text(&e),
                    },
                },
            }
        });
        Ok(())
    }

    fn set_components_visible(&mut self, doc: DocId, comps: Vec<ObjectName>, show: bool) {
        let have = self.fresh_meshes(doc);
        let mesh = self.view_mesh();
        // what shows: nothing holds the app for it
        self.worker.submit_as(Task::Background, move |k| {
            let got = block(async {
                let tree = match k.assembly_set_visible(doc, comps.clone(), show).await {
                    Ok(r) => r.tree,
                    // FreeCAD's adapter, frozen, has no such request: outside
                    // the undo history there, as it always was
                    Err(e) if e.rpc().is_some_and(|r| r.code == ErrorCode::MethodNotFound) => {
                        for c in &comps {
                            k.object_set_visible(doc, c, show).await?;
                        }
                        k.doc_tree(doc).await?
                    }
                    Err(e) => return Err(e),
                };
                let meshes = meshes_for(k, mesh, doc, &tree, &have).await;
                Ok::<_, cad_kernel::KernelError>((tree, meshes))
            });
            match got {
                Ok((tree, meshes)) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Changed {
                        tree: Box::new(tree),
                        made: vec![],
                        meshes,
                    },
                },
                Err(e) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Failed {
                        what: if show { words::SHOW } else { words::HIDE }.into(),
                        message: crate::app_state::human_text(&e),
                    },
                },
            }
        });
    }

    // ------------------------------------------------------------ inserting

    /// `assembly.insert`: `{"part": i}` an open part or assembly (its tab's
    /// index), `{"path"}` a file of one; none opens the list to choose from.
    pub(crate) fn insert_component(
        &mut self,
        doc: DocId,
        args: &Value,
    ) -> Result<(), cad_words::Text> {
        let straight_in = args.get("part").is_some() || args.get("path").is_some();
        // from the list or a file panel it follows the pointer until a click
        // puts it down; a command naming a part, a script's, goes in beside
        // what is there. The first stays at the origin, fixed,
        // with nothing to place it against
        let place = args.get("place").and_then(Value::as_bool).unwrap_or(false)
            && self.landing_place().is_some();
        let hidden;
        // a component goes in as a step of its own, not into a previewed
        // mate's
        if straight_in && self.mate_previewing(doc) {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        let source = if let Some(i) = args.get("part").and_then(Value::as_u64) {
            let p = self
                .documents
                .get(i as usize)
                .ok_or(cad_words::Text::from(words::THERE_IS_NO_SUCH_PART_OPEN))?;
            if p.id == doc {
                return Err(INSIDE_ITSELF.into());
            }
            if p.state.part.is_none() && p.state.assembly.is_none() {
                return Err(words::label_is_not_a_part(&p.state.label));
            }
            // a part never saved: its Save As first (an assembly links its
            // parts by their files), then it goes in (a
            // drawing's part likewise)
            if p.state.path.is_none() {
                let (part, label) = (p.id, p.state.label.clone());
                self.say_status(words::save_label_first_an_assembly_links(&label), false);
                let r = self.save_target(
                    crate::files::Target::Part(part),
                    None,
                    true,
                    crate::files::Then::Nothing,
                );
                if r.is_ok() {
                    self.files.insert_after.insert(part, doc);
                }
                return r;
            }
            // an engine that publishes: the part stays in its own engine,
            // its result goes over and it goes in by its file
            let from = crate::engines::engine_of(p.id);
            if from != crate::engines::engine_of(doc) && self.publishes(doc) {
                if Self::editing(p) {
                    // in its own tab, which is not the one looked at
                    return Err(words::finish_in_label_first(&p.state.label));
                }
                let (part, path, uid) = (p.id, p.state.path.clone(), p.state.uid.clone());
                let hidden = self.hidden_in_tab(p, doc);
                let placement = self.landing_place();
                let Some(file) = path.clone() else {
                    return Err(words::IT_HAS_NO_FILE_YET_SAVE.into());
                };
                let label = p.state.label.clone();
                let source = self.file_source(file);
                let again = source.clone();
                self.insert_job(doc, place, label.clone(), move |k| {
                    block(async {
                        k.forward_part_result(part, doc, path, uid).await?;
                        k.assembly_insert_hiding(doc, source, placement, hidden)
                            .await
                    })
                });
                self.insert_again(again, placement, label);
                return Ok(());
            }
            hidden = self.hidden_in_tab(p, doc);
            PartSource::Open { part: p.id }
        } else if let Some(path) = args.get("path").and_then(Value::as_str) {
            let path = std::path::PathBuf::from(path);
            if let Some(why) = self.takes_not(&path) {
                return Err(why.into());
            }
            // its file named, but open in a tab: what shows there now
            hidden = self
                .documents
                .iter()
                .find(|d| d.state.path.as_deref() == Some(path.as_path()))
                .and_then(|d| self.hidden_in_tab(d, doc));
            self.file_source(path)
        } else {
            // one tool's panel at a time: a Mate tool
            // only waiting for picks gives way, as starting another tool
            // ends one; one previewing a mate
            // waits for its OK or Cancel
            if self.mate_previewing(doc) {
                return Err(crate::app_state::FINISH_FIRST.into());
            }
            if let Some(v) = self.view_mut() {
                if v.mate.take().is_some() {
                    v.inserting = true;
                } else {
                    v.inserting = !v.inserting;
                }
            }
            return Ok(());
        };
        // let go in the view: put down there once made
        let drop = args
            .get("drop")
            .and_then(Value::as_array)
            .and_then(|a| {
                let n: Vec<f64> = a.iter().filter_map(Value::as_f64).collect();
                <[f64; 4]>::try_from(n).ok()
            })
            .filter(|_| place);
        // the list stays open for the next until Esc
        let placement = self.landing_place();
        let label = match &source {
            PartSource::Open { part } => self.doc(*part).map(|d| d.state.label.clone()),
            PartSource::File { path, called } => (called.clone())
                .or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned())),
        }
        .unwrap_or_else(|| words::COMPONENT.text().to_owned());
        let again = source.clone();
        self.insert_job(doc, place, label.clone(), move |k| {
            block(k.assembly_insert_hiding(doc, source, placement, hidden))
        });
        if let Some(p) = self.view_mut().and_then(|v| v.placing.as_mut()) {
            p.drop = drop;
        }
        self.insert_again(again, placement, label);
        Ok(())
    }

    /// Split Part…: its card opens on the component, and
    /// the engine is asked what it would do. Only its bodies that are their
    /// own part are offered; the rest stay as the part.
    fn split_part(&mut self, doc: DocId, args: &Value) -> Result<(), cad_words::Text> {
        let named = args
            .get("component")
            .and_then(Value::as_str)
            .map(|n| ObjectName(n.to_owned()));
        // one tool at a time: what is going in, a mate, a pattern or Move
        // first
        if self.mate_previewing(doc)
            || self.mate_tool().is_some()
            || self.pattern_tool().is_some()
            || self.assembly_transforming()
            || self.sub_tool().is_some()
            || self.explode_tool().is_some()
        {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        let d = self
            .doc(doc)
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let component = named
            .or_else(|| d.selection.items.first().map(|i| i.object.clone()))
            .ok_or(cad_words::Text::from(words::SELECT_A_COMPONENT_TO_SPLIT))?;
        let a = d
            .state
            .assembly
            .as_ref()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let c = a
            .component(&component)
            .ok_or(cad_words::Text::from(words::SELECT_A_COMPONENT_TO_SPLIT))?;
        if c.body.is_some() {
            return Err(words::display_name_is_one_body_already(&c.display_name()));
        }
        if c.own_bodies.iter().filter(|b| !b.surface).count() < 2 {
            return Err(words::display_name_has_one_solid_body(&c.display_name()));
        }
        // only a body that is its own part is split off
        if !c.own_bodies.iter().any(|b| b.own) {
            return Err(none_own(&c.display_name()));
        }
        if let Some(v) = self.view_mut() {
            v.splitting = Some(crate::assembly_edit::Splitting {
                component: component.clone(),
                ..Default::default()
            });
        }
        self.worker.submit_as(Task::Background, move |k| {
            match block(k.assembly_split_plan(doc, component.clone())) {
                Ok(plan) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::SplitPlan { component, plan },
                },
                Err(e) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Failed {
                        what: words::SPLIT_PART.into(),
                        message: crate::app_state::human_text(&e),
                    },
                },
            }
        });
        Ok(())
    }

    fn split_tick(&mut self, body: ObjectName) -> Result<(), cad_words::Text> {
        let sp = self
            .view_mut()
            .and_then(|v| v.splitting.as_mut())
            .ok_or(cad_words::Text::from(words::SPLIT_PART_IS_NOT_OPEN))?;
        if !sp
            .plan
            .as_ref()
            .is_some_and(|p| p.bodies.iter().any(|(n, _)| *n == body))
        {
            return Err(words::the_part_has_no_body_body(&body));
        }
        // the last one too: OK waits for one (a few of a hundred are kept by
        // unticking them all first)
        if !sp.ticked.remove(&body) {
            sp.ticked.insert(body);
        }
        Ok(())
    }

    /// The card's All: every body ticked, or none.
    fn split_tick_all(&mut self, on: bool) -> Result<(), cad_words::Text> {
        let sp = self
            .view_mut()
            .and_then(|v| v.splitting.as_mut())
            .ok_or(cad_words::Text::from(words::SPLIT_PART_IS_NOT_OPEN))?;
        sp.ticked = match &sp.plan {
            Some(p) if on => p.bodies.iter().map(|(n, _)| n.clone()).collect(),
            _ => Default::default(),
        };
        Ok(())
    }

    /// Split Part…'s OK: the component replaced by its bodies kept.
    fn split_accept(&mut self, doc: DocId) -> Result<(), cad_words::Text> {
        if self
            .active_assembly()
            .and_then(|d| d.assembly.as_ref()?.splitting.as_ref())
            .is_some_and(|s| s.plan.is_some() && s.ticked.is_empty())
        {
            return Err(words::AT_LEAST_ONE_BODY_IS_KEPT.into());
        }
        let sp = self
            .view_mut()
            .and_then(|v| v.splitting.take())
            .ok_or(cad_words::Text::from(words::SPLIT_PART_IS_NOT_OPEN))?;
        let plan = sp
            .plan
            .ok_or(cad_words::Text::from(words::STILL_READING_THE_PARTS_BODIES))?;
        // the bodies in the part's order
        let bodies: Vec<ObjectName> = plan
            .bodies
            .iter()
            .filter(|(n, _)| sp.ticked.contains(n))
            .map(|(n, _)| n.clone())
            .collect();
        let component = sp.component;
        self.assembly_job(
            doc,
            words::SPLIT_PART,
            words::SPLITTING_THE_PART.text(),
            move |k| block(k.assembly_split(doc, component, bodies)),
        );
        Ok(())
    }

    /// What went on the pointer, to put it in again split or whole; nothing for one put straight in.
    fn insert_again(&mut self, source: PartSource, placement: Option<Placement>, label: String) {
        if let Some(p) = self.view_mut().and_then(|v| v.placing.as_mut()) {
            p.again = Some(crate::assembly_edit::InsertAgain {
                source,
                placement,
                label,
                split: false,
                bodies: vec![],
                ticked: Default::default(),
            });
        }
    }

    /// The part's solid bodies as the part whole on the pointer shows them.
    fn bodies_going_in(&self, doc: DocId) -> Vec<(ObjectName, String)> {
        let Some(d) = self.doc(doc) else {
            return vec![];
        };
        let (Some(a), Some(p)) = (
            d.state.assembly.as_ref(),
            d.assembly.as_ref().and_then(|v| v.placing.as_ref()),
        ) else {
            return vec![];
        };
        p.made
            .first()
            .and_then(|(n, _)| a.component(n))
            .map(|c| {
                // a body that is its own part
                c.own_bodies
                    .iter()
                    .filter(|b| b.own)
                    .map(|b| (b.name.clone(), b.label.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Split parts on or off while a part is on the pointer: what went in is
    /// taken back and it goes in again, split into the bodies ticked (all at
    /// first) or whole, in the same held step.
    fn insert_split(&mut self, doc: DocId, on: bool) -> Result<(), cad_words::Text> {
        let bodies = self.bodies_going_in(doc);
        let p = self
            .doc_mut(doc)
            .and_then(|d| d.assembly.as_mut())
            .and_then(|v| v.placing.as_mut())
            .ok_or(cad_words::Text::from(words::PICK_A_PART_TO_INSERT_FIRST))?;
        if !p.ready() {
            return Err(words::IT_IS_STILL_GOING_IN.into());
        }
        let again = p
            .again
            .as_mut()
            .ok_or(cad_words::Text::from(words::ONLY_AN_INSERT_SPLITS))?;
        if again.split == on {
            return Ok(());
        }
        if on && again.bodies.is_empty() {
            if bodies.is_empty() {
                return Err(none_own(&again.label));
            }
            again.ticked = bodies.iter().map(|(n, _)| n.clone()).collect();
            again.bodies = bodies;
        }
        again.split = on;
        self.insert_redo(doc)
    }

    /// A body ticked or unticked while Split parts is on: it goes in again
    /// with the bodies ticked; the last one stays.
    fn insert_tick(&mut self, doc: DocId, body: ObjectName) -> Result<(), cad_words::Text> {
        let p = self
            .doc_mut(doc)
            .and_then(|d| d.assembly.as_mut())
            .and_then(|v| v.placing.as_mut())
            .ok_or(cad_words::Text::from(words::PICK_A_PART_TO_INSERT_FIRST))?;
        if !p.ready() {
            return Err(words::IT_IS_STILL_GOING_IN.into());
        }
        let again = p
            .again
            .as_mut()
            .filter(|a| a.split)
            .ok_or(cad_words::Text::from(words::TURN_ON_SPLIT_PARTS_FIRST))?;
        if !again.bodies.iter().any(|(n, _)| *n == body) {
            return Err(words::the_part_has_no_body_body(&body));
        }
        if again.ticked.contains(&body) {
            if again.ticked.len() == 1 {
                return Err(words::AT_LEAST_ONE_BODY_GOES_IN.into());
            }
            again.ticked.remove(&body);
        } else {
            again.ticked.insert(body);
        }
        self.insert_redo(doc)
    }

    /// What is on the pointer taken back and put in again as `again` says,
    /// in the same held step: the engine undoes it and inserts anew.
    fn insert_redo(&mut self, doc: DocId) -> Result<(), cad_words::Text> {
        let p = self
            .doc_mut(doc)
            .and_then(|d| d.assembly.as_mut())
            .and_then(|v| v.placing.as_mut())
            .ok_or(cad_words::Text::from(words::PICK_A_PART_TO_INSERT_FIRST))?;
        let again = p
            .again
            .clone()
            .ok_or(cad_words::Text::from(words::ONLY_AN_INSERT_SPLITS))?;
        // the pointer keeps them where it has them once they come back
        p.made.clear();
        let bodies: Vec<ObjectName> = if again.split {
            again
                .bodies
                .iter()
                .filter(|(n, _)| again.ticked.contains(n))
                .map(|(n, _)| n.clone())
                .collect()
        } else {
            vec![]
        };
        let label = again.label.clone();
        self.assembly_job(
            doc,
            words::INSERT_COMPONENTS,
            words::inserting_label(&label),
            move |k| {
                block(async {
                    k.transaction_abort(doc).await?;
                    k.transaction_begin(doc, words::insert_label(&label))
                        .await?;
                    let r = if bodies.is_empty() {
                        k.assembly_insert_hiding(doc, again.source, again.placement, None)
                            .await
                    } else {
                        k.assembly_insert_bodies(doc, again.source, again.placement, bodies)
                            .await
                    };
                    if r.is_err() {
                        let _ = k.transaction_abort(doc).await;
                    }
                    r
                })
            },
        );
        Ok(())
    }

    /// A component let go in the view put down where it
    /// was let go, once the engine has made it and its mesh has come (its
    /// middle goes under the pointer, as a click puts one down). Whether
    /// anything changed.
    pub(crate) fn assembly_drop_due(&mut self) -> bool {
        let Some(d) = self.active_assembly() else {
            return false;
        };
        let Some(p) = d.assembly.as_ref().and_then(|v| v.placing.as_ref()) else {
            return false;
        };
        let Some([x, y, w, h]) = p.drop.filter(|_| p.ready()) else {
            return false;
        };
        if !p
            .made
            .iter()
            .all(|(name, _)| d.scene.objects.iter().any(|o| &o.name == name))
        {
            return false;
        }
        let doc = d.id;
        self.assembly_place_to(x, y, w, h);
        if let Err(e) = self.place_accept(doc) {
            self.say_status(e, true);
        }
        true
    }

    /// Inserts by `job`. To be placed, it is made in a step held open, so OK
    /// makes one undo step of it and where it went, and Cancel leaves nothing.
    fn insert_job(
        &mut self,
        doc: DocId,
        place: bool,
        label: String,
        job: impl FnOnce(
            &cad_kernel::KernelClient,
        )
            -> Result<cad_protocol::assembly::AssemblyResult, cad_kernel::KernelError>
        + Send
        + 'static,
    ) {
        if !place {
            self.assembly_job(
                doc,
                words::INSERT_COMPONENTS,
                words::inserting_label(&label),
                job,
            );
            return;
        }
        if let Some(v) = self.view_mut() {
            v.placing = Some(Placing::default());
        }
        self.assembly_job(
            doc,
            words::INSERT_COMPONENTS,
            words::inserting_label(&label),
            move |k| {
                block(k.transaction_begin(doc, words::insert_label(&label)))?;
                job(k).inspect_err(|_| {
                    let _ = block(k.transaction_abort(doc));
                })
            },
        );
    }

    /// Where the pointer puts what goes in: its middle under the pointer, on
    /// the plane square to the view through where it is, so it moves as the
    /// pointer does at any zoom; copies together, each keeping its turn and
    /// where it sits from the others. Only the app knows
    /// until OK.
    pub fn assembly_place_to(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let Some(d) = self.active_assembly() else {
            return;
        };
        let Some(p) = d
            .assembly
            .as_ref()
            .and_then(|v| v.placing.as_ref())
            .filter(|p| p.ready())
        else {
            return;
        };
        let Some([lo, hi]) = group_bounds(d, &p.made) else {
            return;
        };
        let mid = (lo + hi) / 2.0;
        let (from, dir) = d.camera.ray(x, y, w, h);
        let (_, _, back) = d.camera.basis();
        let across = dir.dot(back);
        if across.abs() < 1e-9 {
            return;
        }
        // through where it shows now, so the pointer keeps it at its depth
        let now = mid + p.shift.unwrap_or_default();
        let along = (now - from).dot(back) / across;
        let shift = from + dir * along - mid;
        let id = d.id;
        if let Some(d) = self.doc_mut(id) {
            if let Some(p) = d.assembly.as_mut().and_then(|v| v.placing.as_mut()) {
                p.shift = Some(shift);
            }
            show_placing(d);
        }
    }

    /// OK while a component goes in: it stays where it shows, one undo step
    /// with its making; copies all together, with what the
    /// display states hold of them. Before the engine has made it, there is
    /// nothing to put down yet.
    fn place_accept(&mut self, doc: DocId) -> Result<(), cad_words::Text> {
        let ready = self
            .view_mut()
            .and_then(|v| v.placing.as_ref())
            .is_some_and(Placing::ready);
        if !ready {
            return Ok(());
        }
        let Some(p) = self.view_mut().and_then(|v| v.placing.take()) else {
            return Ok(());
        };
        // where the pointer has them: one move, the rest beside it, as a drag
        // the app solved ends (they float and nothing mates them)
        let moved = p.shift.is_some().then(|| p.placements());
        let made: Vec<ObjectName> = p.made.iter().map(|(n, _)| n.clone()).collect();
        let what = if p.copying.is_some() {
            words::PASTE
        } else {
            words::INSERT_COMPONENTS
        };
        // the copies show in every display state as what they copy does
        let states = self.copies_into_states(doc, &p);
        self.assembly_job(doc, what, words::INSERTING_COMPONENTS.text(), move |k| {
            block(async {
                if let Some(moved) = moved
                    && let Some(((first, at), rest)) = moved.split_first()
                {
                    let others = rest
                        .iter()
                        .map(|(component, placement)| cad_protocol::assembly::Placed {
                            component: component.clone(),
                            within: vec![],
                            placement: *placement,
                        })
                        .collect();
                    k.assembly_move(doc, first, *at, None, None, false, others)
                        .await?;
                }
                if let Some((name, number)) = states {
                    k.part_library_step(cad_protocol::methods::part::LibraryStepParams {
                        doc,
                        name,
                        step: number,
                        renames: vec![],
                    })
                    .await?;
                }
                k.transaction_commit(doc).await?;
                Ok(cad_protocol::assembly::AssemblyResult {
                    tree: k.doc_tree(doc).await?,
                    made: made.first().cloned(),
                    copies: made,
                    verdicts: Default::default(),
                    against: vec![],
                })
            })
        });
        Ok(())
    }

    /// Cancel while a component goes in: nothing of it stays, the list staying
    /// for another. It may still be on its way: the engine takes these in order.
    pub(crate) fn place_cancel(&mut self, doc: DocId) {
        let Some(p) = self
            .doc_mut(doc)
            .and_then(|d| d.assembly.as_mut())
            .and_then(|v| v.placing.take())
        else {
            return;
        };
        let what = p.copying.unwrap_or(words::INSERT_COMPONENTS);
        // the engine undoes it with nobody waiting
        self.worker.submit_as(Task::Background, move |k| {
            let r = block(async {
                k.transaction_abort(doc).await?;
                k.doc_tree(doc).await
            });
            match r {
                Ok(tree) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Changed {
                        tree: Box::new(tree),
                        made: vec![],
                        meshes: vec![],
                    },
                },
                Err(e) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Failed {
                        what: what.into(),
                        message: crate::app_state::human_text(&e),
                    },
                },
            }
        });
    }

    // ------------------------------------------------------ copy and paste

    /// ⌘C, ⌘V and ⌘D in an assembly (Copy and
    /// Paste of components): Copy keeps the
    /// components selected, parts and sub-assemblies; Paste makes a copy of
    /// each as it is then, all together following the pointer, see-through,
    /// until a click puts them down, as Insert Components' does; Duplicate
    /// is both at once, the clipboard as it was. A copy is of the same file,
    /// shows inside what its original does, floats and has no mates. `None`
    /// outside an assembly, or with a sketch's or a field's own to do.
    pub(crate) fn component_clipboard_command(
        &mut self,
        id: &str,
    ) -> Option<Result<(), cad_words::Text>> {
        if !matches!(id, "edit.copy" | "edit.paste" | "edit.duplicate") {
            return None;
        }
        let d = self.active_assembly()?;
        let doc = d.id;
        Some(match id {
            "edit.copy" => self.copy_components(doc),
            "edit.paste" => match self.component_clip.clone() {
                Some(clip) if clip.doc == doc => {
                    self.paste_components(doc, clip.components, words::PASTE)
                }
                Some(_) => Err(words::COPIED_IN_ANOTHER_ASSEMBLY_PASTE_PUTS.into()),
                None => Err(words::NOTHING_COPIED_YET_SELECT_COMPONENTS_AND.into()),
            },
            _ => self.copyable(doc).and_then(|comps| match comps.is_empty() {
                true => Err(words::SELECT_SOMETHING_TO_DUPLICATE.into()),
                false => self.paste_components(doc, comps, words::DUPLICATE),
            }),
        })
    }

    /// The components selected that copy: whole ones, found. Rows inside a
    /// component, or one whose part is not found, say why not.
    fn copyable(&self, doc: DocId) -> Result<Vec<ObjectName>, cad_words::Text> {
        let d = self
            .doc(doc)
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let a = d
            .state
            .assembly
            .as_ref()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let comps = selected_components(d);
        if comps.is_empty() {
            let inside = d
                .assembly
                .as_ref()
                .is_some_and(|v| !v.inner_picks.is_empty());
            // nothing selected: Copy does nothing, silently, and Duplicate
            // says so
            if !inside {
                return Ok(Vec::new());
            }
            return Err(words::SELECT_THE_COMPONENTS_ROW_TO_COPY.into());
        }
        if let Some(c) = comps
            .iter()
            .filter_map(|n| a.component(n))
            .find(|c| c.part.missing)
        {
            return Err(words::display_name_is_not_found_so(&c.display_name()));
        }
        Ok(comps)
    }

    /// `edit.copy` in an assembly: the components selected kept to paste.
    fn copy_components(&mut self, doc: DocId) -> Result<(), cad_words::Text> {
        let comps = self.copyable(doc)?;
        if comps.is_empty() {
            return Ok(());
        }
        let what = self
            .doc(doc)
            .and_then(|d| d.state.assembly.as_ref())
            .map(|a| components_said(a, &comps))
            .unwrap_or_default();
        let n = comps.len();
        self.component_clip = Some(ComponentClip {
            doc,
            components: comps,
        });
        let said = match self.key_label("edit.paste") {
            Some(k) => words::copied_what_k_pastes_them(&k, n, &what),
            None => words::copied_what(&what),
        };
        self.say(said, false);
        Ok(())
    }

    /// Copies of `components` going in (Paste or Duplicate, `copying`): made
    /// in a step held open, as Insert Components' are, so OK keeps them where
    /// they show as one undo step and Cancel leaves nothing.
    fn paste_components(
        &mut self,
        doc: DocId,
        components: Vec<ObjectName>,
        copying: cad_words::Msg,
    ) -> Result<(), cad_words::Text> {
        if self.mate_previewing(doc) || self.assembly_transforming() {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        let d = self
            .doc(doc)
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let a = d
            .state
            .assembly
            .as_ref()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        // what was copied and is still here, each once
        let mut comps: Vec<ObjectName> = vec![];
        for n in components {
            if a.component(&n).is_some() && !comps.contains(&n) {
                comps.push(n);
            }
        }
        if comps.is_empty() {
            return Err(words::WHAT_WAS_COPIED_IS_NO_LONGER.into());
        }
        let step = match comps.as_slice() {
            [one] => cad_words::StepName::plain(format!(
                "{} {}",
                copying.english(),
                a.component(one)
                    .map(|c| c.label.as_str())
                    .unwrap_or(words::COMPONENT.english())
            )),
            _ => words::copying_count_components(copying, &comps.len()).into(),
        };
        if let Some(v) = self.doc_mut(doc).and_then(|d| d.assembly.as_mut()) {
            // one tool's panel at a time: the Mate tool only waiting for
            // picks gives way, as it does to Insert Components
            v.mate = None;
            v.inserting = false;
            v.placing = Some(Placing {
                copying: Some(copying),
                of: comps.clone(),
                ..Default::default()
            });
        }
        self.assembly_job(
            doc,
            words::PASTE,
            words::PASTING_COMPONENTS.text(),
            move |k| {
                block(k.transaction_begin(doc, step))?;
                block(k.assembly_copy(doc, comps, vec![])).inspect_err(|_| {
                    let _ = block(k.transaction_abort(doc));
                })
            },
        );
        Ok(())
    }

    /// OK of copies going in: in every display state each copy is as its
    /// original is there (hidden or not, what inside it is hidden, the state
    /// of its part it shows, a finish set over its part's), but that in the
    /// state showing it shows as it does now. The app's step kept for the
    /// engine's (`part.library_step`) so one Undo takes it with the copies:
    /// its name and number, or none where nothing in the states changes.
    fn copies_into_states(
        &mut self,
        doc: DocId,
        p: &Placing,
    ) -> Option<(cad_words::StepName, u64)> {
        if p.of.is_empty() {
            return None;
        }
        let d = self.doc_mut(doc)?;
        let a = d.state.assembly.clone()?;
        let before = d.states_now();
        let showing = d.state_showing().id;
        for st in &mut d.display.states {
            for ((copy, _), of) in p.made.iter().zip(&p.of) {
                if st.id == showing {
                    let hidden = a
                        .component(copy)
                        .map(|c| c.hidden.clone())
                        .unwrap_or_default();
                    st.update_component(copy, true, &hidden);
                } else {
                    let (visible, inside) = st.component_shows(of);
                    let inside: Vec<_> = inside.into_iter().collect();
                    st.update_component(copy, visible, &inside);
                }
                match st.shows.get(of).copied() {
                    Some(s) => st.shows.insert(copy.clone(), s),
                    None => st.shows.remove(copy),
                };
                match st.finishes.get(of).cloned() {
                    Some(f) => st.finishes.insert(copy.clone(), f),
                    None => st.finishes.remove(copy),
                };
            }
        }
        let after = d.states_now();
        if after == before {
            return None;
        }
        crate::assembly_state::sync_scene(d);
        let number = self.next_library_step;
        self.next_library_step += 1;
        self.library_steps.insert(
            number,
            crate::part_state::AppStep::States(Box::new(before), Box::new(after)),
        );
        self.pane_gen += 1;
        Some((p.copying.unwrap_or(words::PASTE).into(), number))
    }

    /// Where a new component lands: beside what is there, clear of it.
    pub(crate) fn landing_place(&self) -> Option<Placement> {
        self.active_assembly().and_then(|d| {
            let has = d
                .state
                .assembly
                .as_ref()
                .is_some_and(|a| !a.components.is_empty());
            let [min, max] = d.scene.bounds()?;
            has.then(|| {
                Placement::translated(DVec3::new(
                    max[0] as f64 + 20.0,
                    min[1] as f64,
                    min[2] as f64,
                ))
            })
        })
    }

    /// Whether the engine holding `doc` takes parts' results from their own
    /// engines, so no document moves to it.
    pub(crate) fn publishes(&self, doc: DocId) -> bool {
        self.worker
            .pool
            .as_ref()
            .is_some_and(|p| p.publishes(crate::engines::engine_of(doc)))
    }

    /// Whether `c` takes `path`/`uid`'s result from its own engine: it is
    /// what `c` is, or inside it. A sub-assembly open in a tab of its own
    /// speaks for what is inside it, so nothing inside it is looked at
    /// (`Component::reaches`).
    fn takes(
        c: &cad_core::assembly::Component,
        path: &Option<std::path::PathBuf>,
        uid: &Option<String>,
        open: &[(Option<std::path::PathBuf>, Option<String>)],
    ) -> bool {
        c.reaches(&|l| is_linked(path, uid, l), &|l| {
            open.iter().any(|(path, uid)| is_linked(path, uid, l))
        })
    }

    /// The assemblies open, each speaking for what is inside it.
    fn assemblies_open(&self) -> Vec<(Option<std::path::PathBuf>, Option<String>)> {
        self.documents
            .iter()
            .filter(|d| d.state.assembly.is_some())
            .map(|d| (d.state.path.clone(), d.state.uid.clone()))
            .collect()
    }

    /// The parts and sub-assemblies open in other engines than the assembly's
    /// that it uses, by their file, else their uid, as `changed_parts_of` finds
    /// them; none mid-edit: what it shows is the last finished state.
    pub(crate) fn open_parts_of(
        &self,
        asm: DocId,
    ) -> Vec<(DocId, Option<std::path::PathBuf>, Option<String>)> {
        use crate::engines::engine_of;
        let Some(a) = self.doc(asm).and_then(|d| d.state.assembly.as_ref()) else {
            return vec![];
        };
        let open = self.assemblies_open();
        self.documents
            .iter()
            .filter(|d| d.id != asm && (d.state.part.is_some() || d.state.assembly.is_some()))
            .filter(|d| engine_of(d.id) != engine_of(asm))
            .filter(|d| !Self::editing(d))
            // opened out of sight: its file, as the assembly reads it
            .filter(|d| !d.background)
            .filter(|d| {
                a.components
                    .iter()
                    .any(|c| Self::takes(c, &d.state.path, &d.state.uid, &open))
            })
            .map(|d| (d.id, d.state.path.clone(), d.state.uid.clone()))
            .collect()
    }

    /// An assembly opened, or its engine started again, while parts of it
    /// are open in tabs of their own: their results as they are now, unsaved
    /// edits too, go over, in its own lane. A part that has not changed
    /// sends nothing but its versions.
    pub(crate) fn take_open_parts(&mut self, asm: DocId) {
        let parts = self.open_parts_of(asm);
        if parts.is_empty() {
            return;
        }
        let was = self.worker.lane;
        self.worker.lane = crate::engines::engine_of(asm);
        self.assembly_job(
            asm,
            words::UPDATE_THE_ASSEMBLY,
            words::UPDATING_THE_ASSEMBLY.text(),
            move |k| {
                block(async {
                    for (part, path, uid) in parts {
                        k.forward_part_result(part, asm, path, uid).await?;
                    }
                    k.assembly_update(asm).await
                })
            },
        );
        self.worker.lane = was;
    }

    /// A part's or sub-assembly's tab closing: assemblies in other engines go
    /// back to its file, its unsaved changes gone with it, and take anew what
    /// inside it is open in a tab of its own, which it spoke for until now.
    pub(crate) fn part_closed_under_assemblies(
        &mut self,
        path: Option<std::path::PathBuf>,
        uid: Option<String>,
    ) {
        let open = self.assemblies_open();
        let users: Vec<DocId> = self
            .documents
            .iter()
            .filter(|d| self.publishes(d.id))
            .filter(|d| {
                d.state.assembly.as_ref().is_some_and(|a| {
                    a.components
                        .iter()
                        .any(|c| Self::takes(c, &path, &uid, &open))
                })
            })
            .map(|d| d.id)
            .collect();
        for asm in users {
            let (path, uid) = (path.clone(), uid.clone());
            if let Some(v) = self.doc_mut(asm).and_then(|d| d.assembly.as_mut()) {
                v.stale.extend(v.meshes.keys().cloned());
                v.entities.clear();
                v.entities_asked.clear();
                v.entities_within.clear();
            }
            let was = self.worker.lane;
            self.worker.lane = crate::engines::engine_of(asm);
            self.assembly_job(
                asm,
                words::UPDATE_THE_ASSEMBLY,
                words::UPDATING_THE_ASSEMBLY.text(),
                move |k| {
                    block(async {
                        k.assembly_part_closed(asm, path, uid).await?;
                        k.assembly_update(asm).await
                    })
                },
            );
            self.worker.lane = was;
            self.take_open_parts(asm);
        }
    }

    /// An assembly that changed tells those using it, once it stands: not
    /// while a tool or a drag has it mid-way, nor for an answer that left it
    /// as it was.
    fn tell_users(&mut self, doc: DocId) {
        let Some(d) = self.documents.iter_mut().find(|d| d.id == doc) else {
            return;
        };
        let (Some(a), Some(v)) = (d.state.assembly.as_ref(), d.assembly.as_mut()) else {
            return;
        };
        if v.drag.is_some() || v.mate.is_some() || v.pattern.is_some() || v.transform.is_some() {
            return;
        }
        // its mates too, which the flexible uses of it solve with
        let now = crate::flexible::Told::of(a);
        let inside = std::mem::take(&mut v.tell_users);
        if !inside && v.told.as_ref() == Some(&now) {
            return;
        }
        // the first answer says only what it opened as: nothing changed
        let first = v.told.is_none();
        v.told = Some(now);
        if inside || !first {
            self.assemblies_part_changed(doc);
        }
    }

    /// Whether a document is mid-edit (a tool, a sketch open): it cannot
    /// move, nor can the engine it runs in.
    pub(crate) fn editing(d: &OpenDocument) -> bool {
        d.feature_tool.is_some()
            || !matches!(d.mode, crate::app_state::Mode::Model)
            || d.assembly.as_ref().is_some_and(|v| {
                v.mate.is_some() || v.pattern.is_some() || v.drag.is_some() || v.transform.is_some()
            })
    }

    /// An assembly opened while what it uses is open in tabs of its own: each stays in its own engine, and the assembly takes
    /// each one's result as it is now, unsaved edits too (`part.result`), so
    /// every edit shows in every assembly at once.
    pub(crate) fn join_assembly_engine(&mut self, asm: DocId) {
        if self.publishes(asm) {
            self.take_open_parts(asm);
        }
    }

    /// Points `comps` of the assembly `doc` at the part file `path`
    /// (another version of the same item): kept where they are, mated as
    /// they were. One undo step.
    pub(crate) fn replace_components(
        &mut self,
        doc: DocId,
        comps: Vec<ObjectName>,
        path: std::path::PathBuf,
    ) {
        let fresh = self.fresh_for(doc, &path);
        self.replace_components_with(doc, comps, path, fresh);
    }

    /// As [`Self::replace_components`], the part read from its file even
    /// where it is open: the working copy an Add just wrote, its part open
    /// out of sight and closed before this answers. A
    /// result from the open part carries no materials, finishes or display
    /// states (the open part gives those as the assembly draws), and its
    /// close told no assembly, whose components still named the file it
    /// was, so the assembly drew the part without its colours.
    pub(crate) fn replace_components_from_file(
        &mut self,
        doc: DocId,
        comps: Vec<ObjectName>,
        path: std::path::PathBuf,
    ) {
        let fresh = if self.publishes(doc) {
            Fresh::Closed(path.clone())
        } else {
            Fresh::Nothing
        };
        self.replace_components_with(doc, comps, path, fresh);
    }

    /// The virtual sub-assemblies of `doc` read each of `files` where it is
    /// now, `(was, is)` (`assembly.relink`): the files used in them go nowhere
    /// a component of the assembly's own names. Something to save, no undo
    /// step.
    pub(crate) fn relink_inside(
        &mut self,
        doc: DocId,
        files: Vec<(std::path::PathBuf, std::path::PathBuf)>,
    ) {
        if files.is_empty() {
            return;
        }
        self.files.dirty.insert(doc);
        self.assembly_job(
            doc,
            words::CHANGE_THE_VERSION_USED,
            words::CHANGING_THE_VERSION_USED.text(),
            move |k| block(k.assembly_relink(doc, files)),
        );
    }

    /// The part file at `path`, and what it is called where its file does not
    /// say: an algorithmic part's from the cache, as its item.
    fn file_source(&self, path: std::path::PathBuf) -> PartSource {
        let called = self.pdm_file_title(&path);
        PartSource::File { path, called }
    }

    fn replace_components_with(
        &mut self,
        doc: DocId,
        comps: Vec<ObjectName>,
        path: std::path::PathBuf,
        fresh: Fresh,
    ) {
        if self.mate_previewing(doc) {
            self.say_status(crate::app_state::FINISH_FIRST, true);
            return;
        }
        let source = self.file_source(path);
        self.assembly_job(
            doc,
            words::CHANGE_THE_VERSION_USED,
            words::CHANGING_THE_VERSION_USED.text(),
            move |k| block(fresh.replace(k, doc, comps, source)),
        );
    }

    /// What an assembly in an engine that publishes must be told before its
    /// components point at the file `path`: the part open in a tab of another
    /// engine sends its result as it is now, else the file is read, never a
    /// result held from when the part was open before (a part's work saved
    /// and followed again showed what it was when the assembly last took it).
    fn fresh_for(&self, asm: DocId, path: &std::path::Path) -> Fresh {
        use crate::engines::engine_of;
        if !self.publishes(asm) {
            return Fresh::Nothing;
        }
        let open = self.documents.iter().find(|d| {
            d.id != asm
                && d.state
                    .path
                    .as_deref()
                    .is_some_and(|p| crate::files::same_path(p, path))
        });
        match open {
            Some(d) if engine_of(d.id) == engine_of(asm) => Fresh::Nothing,
            // mid-edit: the file now, its result once the edit is done
            // (`changed_parts_of`)
            Some(d) if !Self::editing(d) => {
                Fresh::Forward(d.id, d.state.path.clone(), d.state.uid.clone())
            }
            _ => Fresh::Closed(path.to_owned()),
        }
    }

    /// What can go in (open parts and assemblies), for the Insert Components
    /// list: tab index, name, whether it has a file, whether it is an
    /// assembly and its document. Neither the assembly itself nor one already
    /// using it: it cannot go inside itself.
    pub fn insertable_parts(&self) -> Vec<(usize, String, bool, bool, DocId)> {
        let me = self
            .active()
            .map(|d| (d.id, d.state.path.clone(), d.state.uid.clone()));
        let holds_me = |d: &OpenDocument| {
            let (Some((_, path, uid)), Some(a)) = (&me, &d.state.assembly) else {
                return false;
            };
            a.components
                .iter()
                .any(|c| c.reaches(&|l| is_linked(path, uid, l), &|_| false))
        };
        self.documents
            .iter()
            .enumerate()
            .filter(|(_, d)| d.state.part.is_some() || d.state.assembly.is_some())
            // one opened out of sight (Add's tree) has no tab to be picked from
            .filter(|(_, d)| !d.background)
            // a sketch entity template holds no body
            .filter(|(_, d)| !d.state.template)
            .filter(|(_, d)| me.as_ref().is_none_or(|(id, ..)| *id != d.id))
            .filter(|(_, d)| !holds_me(d))
            // another assembly's virtual one goes nowhere else; this one's own, in again
            .filter(|(_, d)| {
                !crate::virtual_docs::is_virtual(d)
                    || self.virtual_in(d).map(|a| a.id) == me.as_ref().map(|(id, ..)| *id)
            })
            .map(|(i, d)| {
                (
                    i,
                    d.state.label.clone(),
                    d.state.path.is_some(),
                    d.state.assembly.is_some(),
                    d.id,
                )
            })
            .collect()
    }

    // ------------------------------------------------------------ Rename

    /// `assembly.rename {"object"?, "label"?}`: a component's name (its
    /// instance shown after it, `<1>`) or a mate's, typed in its tree row
    /// as a feature's is (F2), or set to `label`. Without `object`, the
    /// one component or mate selected.
    fn rename_assembly_item(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active_mut()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let a = d
            .state
            .assembly
            .as_ref()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        // a folder's row clicked: its name, in its row
        if args.get("object").is_none()
            && let Some(id) = d.folder_selected()
        {
            let name = d
                .folders
                .get(id)
                .map(|f| f.name.clone())
                .unwrap_or_default();
            d.begin_typing(crate::part_state::PartField::FolderName(id), name);
            return Ok(());
        }
        let object = match args.get("object").and_then(Value::as_str) {
            Some(o) => ObjectName::from(o),
            None => match d.selection.items.as_slice() {
                [one] if one.element.is_none() => one.object.clone(),
                _ => return Err(words::SELECT_A_COMPONENT_OR_A_MATE.into()),
            },
        };
        let (label, mate) = match (a.component(&object), a.mate(&object)) {
            (Some(c), _) => (c.label.clone(), false),
            (None, Some(m)) => (m.label.clone(), true),
            _ => return Err(words::SELECT_A_COMPONENT_OR_A_MATE.into()),
        };
        if let Some(to) = args.get("label").and_then(Value::as_str) {
            let to = to.trim();
            if !to.is_empty() && to != label {
                self.rename_feature(object, to.to_owned());
            }
            return Ok(());
        }
        // its row in sight to type in
        if mate {
            d.expanded
                .insert(ObjectName::from(crate::assembly_edit::MATES_FOLDER));
        }
        d.begin_typing(crate::part_state::PartField::FeatureName(object), label);
        Ok(())
    }

    // ------------------------------------------------------- Locate Part

    /// `assembly.locate_part {"component", "path"?}`: a component whose
    /// part was not found is pointed at its file, and every other
    /// component of the same part with it; they keep their places and
    /// their mates find their elements again. The
    /// file is found as a drawing's model's is (`locate_file`).
    fn locate_part(&mut self, doc: DocId, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let a = d
            .state
            .assembly
            .as_ref()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let name = args
            .get("component")
            .and_then(Value::as_str)
            .map(ObjectName::from)
            .or_else(|| selected_components(d).into_iter().next())
            .ok_or(cad_words::Text::from(
                words::SELECT_THE_COMPONENT_WHOSE_PART_IS,
            ))?;
        let c = a
            .component(&name)
            .ok_or(cad_words::Text::from(words::THAT_COMPONENT_IS_GONE))?;
        if !c.part.missing {
            return Err(words::label_is_not_missing_open_part(&c.part.label));
        }
        let key = c.part.key();
        let comps: Vec<ObjectName> = a
            .components
            .iter()
            .filter(|o| o.part.missing && o.part.key() == key)
            .map(|o| o.name.clone())
            .collect();
        let known = c.part.path.clone();
        let dir = d
            .state
            .path
            .as_ref()
            .and_then(|p| p.parent().map(std::path::Path::to_owned))
            .unwrap_or_else(crate::files::documents_dir);
        let given = args.get("path").and_then(Value::as_str);
        let component = name.to_string();
        let Some(path) = self.locate_file(given, known.as_deref(), || {
            crate::files::FileDialog::LocatePart { dir, component }
        })?
        else {
            return Ok(());
        };
        let fresh = self.fresh_for(doc, &path);
        let source = self.file_source(path);
        self.assembly_job(
            doc,
            words::LOCATE_PART,
            words::LOCATING_THE_PART.text(),
            move |k| block(fresh.replace(k, doc, comps, source)),
        );
        Ok(())
    }

    // ------------------------------------------------------------ Open Part

    pub(crate) fn open_part_of_selection(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let a = d
            .state
            .assembly
            .as_ref()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        // a row inside a sub-assembly names what it is
        let inside: Option<cad_core::assembly::PartLink> = args
            .get("inner")
            .and_then(|l| serde_json::from_value(l.clone()).ok())
            .or_else(|| {
                // its key, with something inside a component selected
                let p = d.assembly.as_ref()?.inner_picks.first()?;
                let c = a.component(&p.component)?;
                args.get("component").is_none().then_some(())?;
                crate::assembly_edit::item_part(c, &p.item).cloned()
            });
        let part = match inside {
            Some(part) => {
                if part.missing {
                    return Err(words::label_is_missing_open_the_assembly(&part.label));
                }
                part
            }
            None => {
                let name = args
                    .get("component")
                    .and_then(Value::as_str)
                    .map(ObjectName::from)
                    .or_else(|| selected_components(d).into_iter().next())
                    .ok_or(cad_words::Text::from(words::SELECT_A_COMPONENT_TO_OPEN_ITS))?;
                let c = a
                    .component(&name)
                    .ok_or(cad_words::Text::from(words::THAT_COMPONENT_IS_GONE))?;
                if c.part.missing {
                    return Err(words::label_is_missing_it_was_not(
                        &c.part.label,
                        &(c.part
                            .path
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default()),
                    ));
                }
                c.part.clone()
            }
        };
        // one a sub-assembly keeps in its file: that opens too
        if let Some(r) = self.open_virtual(&part) {
            return r;
        }
        // a part or assembly open already: its tab, one the Add's tree
        // opened out of sight taking a tab and staying, as File › Open
        // makes it
        if let Some(i) = self.documents.iter().position(|o| {
            (o.state.part.is_some() || o.state.assembly.is_some())
                && is_linked(&o.state.path, &o.state.uid, &part)
        }) {
            self.pdm_show_doc(self.documents[i].id);
            return Ok(());
        }
        let path = part
            .path
            .clone()
            .ok_or_else(|| words::label_has_no_file_to_open(&part.label))?;
        // the same version open from Imbrex by another file: its tab
        if let Some(doc) = self.pdm_open_as(&path)
            && self.pdm_show_doc(doc)
        {
            return Ok(());
        }
        self.open_path(path)
    }

    // ------------------------------------------------------- parts changing

    /// A part or sub-assembly changed in its tab: every open assembly using
    /// it, at any depth, takes its new shape and solves again; one that is
    /// itself used tells those using it once that is done (`tell_users`),
    /// as its answer to this comes back and not before.
    pub(crate) fn assemblies_part_changed(&mut self, part: DocId) {
        self.assemblies_part_changed_among(part, None);
    }

    /// [`Self::assemblies_part_changed`], only in the assemblies `only`
    /// names where it names some.
    pub(crate) fn assemblies_part_changed_among(&mut self, part: DocId, only: Option<&[DocId]>) {
        let Some(p) = self.documents.iter().find(|d| d.id == part) else {
            return;
        };
        if p.state.part.is_none() && p.state.assembly.is_none() {
            return;
        }
        // opened out of sight (an Add reading or sending it): it is its file,
        // which the assemblies read already; taking it from the open part
        // made each one update, and its close sent them back to the file, the
        // part drawn without its materials meanwhile
        if p.background {
            return;
        }
        let (uid, path) = (p.state.uid.clone(), p.state.path.clone());
        let mid_edit = Self::editing(p);
        let open = self.assemblies_open();
        // two files using each other, made outside the app, both open: what
        // `part` itself uses never takes it again, or each would tell the
        // other for ever (the engine reads such a loop as missing)
        let below: Vec<(Option<std::path::PathBuf>, Option<String>)> = self
            .documents
            .iter()
            .filter(|d| d.id != part && d.state.assembly.is_some())
            .filter(|d| {
                p.state.assembly.as_ref().is_some_and(|a| {
                    a.components.iter().any(|c| {
                        c.reaches(&|l| is_linked(&d.state.path, &d.state.uid, l), &|_| false)
                    })
                })
            })
            .map(|d| (d.state.path.clone(), d.state.uid.clone()))
            .collect();
        let mut touched = Vec::new();
        // (an assembly opening again itself takes it once it has)
        for d in self
            .documents
            .iter_mut()
            .filter(|d| d.id != part && !crate::recovery::reopening(d.id))
            .filter(|d| only.is_none_or(|o| o.contains(&d.id)))
        {
            if below
                .iter()
                .any(|(path, uid)| *path == d.state.path && *uid == d.state.uid)
            {
                continue;
            }
            let (Some(a), Some(v)) = (d.state.assembly.as_ref(), d.assembly.as_mut()) else {
                continue;
            };
            let mut changed: BTreeSet<&ObjectName> = BTreeSet::new();
            for c in &a.components {
                // by its file when both have one: versions share a uid
                if Self::takes(c, &path, &uid, &open) {
                    v.stale.insert(crate::assembly_edit::mesh_key(c));
                    // and its mesh as every other configuration of it the
                    // assembly has shown, and at the other level: one no
                    // component uses now is what another of the assembly's
                    // configurations shows next
                    let part = c.part.part_key();
                    let others = format!("{part}#");
                    let held: Vec<String> = v
                        .meshes
                        .keys()
                        .filter(|k| {
                            let k = crate::assembly_edit::part_of_mesh(k);
                            k == part || k.starts_with(&others)
                        })
                        .cloned()
                        .collect();
                    v.stale.extend(held);
                    changed.insert(&c.name);
                }
            }
            if changed.is_empty() {
                continue;
            }
            // what its elements are is asked again, so a new mate and a
            // drag take the part as it is now, not as the tool first
            // asked; the ask goes after the update below,
            // the kernel taking jobs in turn
            v.entities.retain(|r, _| !changed.contains(&r.component));
            v.entities_asked.retain(|r| !changed.contains(&r.component));
            v.entities_within
                .retain(|r, _| !changed.contains(&r.component));
            if let Some(t) = v.mate.as_mut()
                && t.picks.iter().any(|r| changed.contains(&r.component))
            {
                t.placed = None;
            }
            v.tell_users = true;
            touched.push(d.id);
        }
        let active = self.active_assembly().map(|d| d.id);
        for doc in touched {
            // an engine that publishes takes the part's result first, the
            // part in an engine of its own; mid-edit, when it is finished
            let over = self.publishes(doc)
                && crate::engines::engine_of(doc) != crate::engines::engine_of(part);
            if over && mid_edit {
                continue;
            }
            let (from, file, id) = (part, path.clone(), uid.clone());
            // and the part as the assembly's configurations a drawing shows
            // it as uses it
            let apart = self.configurations_drawn_apart(doc);
            let was = self.worker.lane;
            self.worker.lane = crate::engines::engine_of(doc);
            self.assembly_job(
                doc,
                words::UPDATE_THE_ASSEMBLY,
                words::UPDATING_THE_ASSEMBLY.text(),
                move |k| {
                    block(async {
                        if over {
                            k.forward_part_result(from, doc, file.clone(), id.clone())
                                .await?;
                            for of in apart {
                                k.forward_part_result_of(
                                    from,
                                    doc,
                                    file.clone(),
                                    id.clone(),
                                    Some(of),
                                )
                                .await?;
                            }
                        }
                        k.assembly_update(doc).await
                    })
                },
            );
            self.worker.lane = was;
            // the Mate tool's picks asked anew
            if Some(doc) == active {
                self.mate_progress(doc);
            }
        }
    }

    // ------------------------------------------------------------- replies

    pub(crate) fn apply_assembly(&mut self, doc: DocId, reply: AssemblyReply) {
        // a sub-assembly gone in: what inside it is open in a tab goes over
        // (a copy of one already here brings nothing new)
        let took_sub = match &reply {
            AssemblyReply::Changed { tree, made, .. } => {
                let had = self.doc(doc).and_then(|d| d.state.assembly.as_ref());
                made.iter().any(|made| {
                    tree.assembly
                        .as_ref()
                        .and_then(|a| a.component(made))
                        .is_some_and(|c| {
                            c.sub.is_some()
                                && !had.is_some_and(|a| {
                                    a.components
                                        .iter()
                                        .any(|o| o.name != c.name && o.part.same(&c.part))
                                })
                        })
                })
            }
            _ => false,
        };
        let changed = matches!(reply, AssemblyReply::Changed { .. });
        self.apply_assembly_reply(doc, reply);
        self.insides_follow(doc);
        // a distance Measure has between components that moved is asked
        // again
        self.measure_follow(doc);
        if took_sub {
            self.take_open_parts(doc);
        }
        // its parts' states and looks as its tree now says
        self.refresh_linked(doc);
        self.tell_users(doc);
        // what it holds of a part as a configuration it does not show may
        // have come: its views as another configuration project again
        if changed {
            self.drawings_other_configurations(doc);
        }
    }

    fn apply_assembly_reply(&mut self, doc: DocId, reply: AssemblyReply) {
        // folders staged with a reorder: kept, or put back
        match &reply {
            AssemblyReply::Changed { .. } => self.folders_settled(doc, true),
            AssemblyReply::Failed { .. } => self.folders_settled(doc, false),
            _ => {}
        }
        match reply {
            AssemblyReply::Changed { tree, made, meshes } => {
                let first = made.first().cloned();
                let scripted = self.worker.script.is_some();
                let Some(d) = self.doc_mut(doc) else {
                    return;
                };
                d.state = *tree;
                if d.assembly.is_none() {
                    d.assembly = OpenDocument::assembly_view(&d.state);
                }
                if let Some(v) = d.assembly.as_mut() {
                    v.meshes_coming = false;
                }
                // (kept to the end: the scene finds what each was made into
                // while it is)
                for (key, ready) in &meshes {
                    d.scene.take_ready(ready);
                    if let Some(v) = d.assembly.as_mut() {
                        v.set_mesh(key.clone(), ready.shape.clone());
                    }
                }
                d.prune_selection();
                // what a script put in is not selected: what the user has
                // selected stays
                let made = if scripted { vec![] } else { made };
                // a Mate tool waiting for picks through an Undo: a pick of a component gone goes
                if let (Some(a), Some(t)) = (
                    d.state.assembly.as_ref(),
                    d.assembly.as_mut().and_then(|v| v.mate.as_mut()),
                ) && !t.session
                    && t.editing.is_none()
                {
                    let before = t.picks.len();
                    t.picks.retain(|r| a.holds(&r.component));
                    if t.picks.len() != before {
                        t.kinds.clear();
                        t.kind = None;
                        t.error = None;
                        t.placed = None;
                    }
                }
                let mut landed = false;
                // the first components of an empty assembly: the view was made
                // for nothing, and shows them whole
                if !scripted
                    && !made.is_empty()
                    && d.state
                        .assembly
                        .as_ref()
                        .is_some_and(|a| a.components.iter().all(|c| made.contains(&c.name)))
                {
                    d.fit_on_load = true;
                }
                if !made.is_empty() {
                    // components inserted or pasted while Isolate is on join
                    // what shows: they are selected, so they must be seen
                    let placed: Vec<(ObjectName, Placement)> = d
                        .state
                        .assembly
                        .as_ref()
                        .map(|a| {
                            made.iter()
                                .filter_map(|n| Some((n.clone(), a.component(n)?.placement)))
                                .collect()
                        })
                        .unwrap_or_default();
                    for only in d.assembly.iter_mut().flat_map(|v| v.isolated.iter_mut()) {
                        only.extend(placed.iter().map(|(n, _)| n.clone()));
                    }
                    d.selection.items.clear();
                    // its row shown: the last of a hundred is out of sight
                    *d.pane.tree_follow.borrow_mut() = made.first().cloned();
                    // what goes in follows the pointer, selected only once it
                    // is put down
                    match d.assembly.as_mut().and_then(|v| v.placing.as_mut()) {
                        Some(p) if !p.ready() => {
                            p.made = placed;
                            landed = true;
                        }
                        _ => d.selection.items.extend(made.into_iter().map(|object| {
                            cad_core::selection::SelectionItem {
                                object,
                                element: None,
                            }
                        })),
                    }
                }
                show_placing(d);
                // copies land clear of what they copy, beside it, until the
                // pointer has them
                if landed
                    && let Some(p) = d.assembly.as_ref().and_then(|v| v.placing.clone())
                    && p.copying.is_some()
                    && let Some([lo, hi]) = group_bounds(d, &p.made)
                {
                    let wide = hi.x - lo.x;
                    let shift = DVec3::new(wide + (wide * 0.2).max(2.0), 0.0, 0.0);
                    if let Some(p) = d.assembly.as_mut().and_then(|v| v.placing.as_mut()) {
                        p.shift = Some(shift);
                    }
                    show_placing(d);
                }
                // a drag begun meanwhile stays where the pointer has it
                if d.assembly.as_ref().is_some_and(|v| v.drag.is_some()) {
                    show_local(d);
                }
                if std::mem::take(&mut d.fit_on_load) && d.scene.bounds().is_some() {
                    d.camera = d.fit_from(d.camera);
                }
                // Recent's picture of an assembly opened
                self.recent_picture_loaded(doc);
                self.sub_done(doc);
                self.virtual_job_done(doc, first.as_ref(), false);
            }
            AssemblyReply::Mated { tree, mate } => {
                let Some(d) = self.doc_mut(doc) else {
                    return;
                };
                d.state = *tree;
                sync_scene(d);
                let mut again = false;
                if let Some(t) = d.assembly.as_mut().and_then(|v| v.mate.as_mut()) {
                    t.busy = false;
                    t.session = true;
                    if mate.is_some() {
                        t.mate = mate;
                    }
                    t.error = None;
                    again = std::mem::take(&mut t.dirty);
                    t.put &= again;
                }
                read_limited(d);
                if again {
                    self.mate_send(doc);
                } else {
                    self.mate_accept_waiting(doc);
                }
            }
            AssemblyReply::MateReset { tree } => {
                let mut again = false;
                if let Some(d) = self.doc_mut(doc) {
                    d.state = *tree;
                    sync_scene(d);
                    if let Some(t) = d.assembly.as_mut().and_then(|v| v.mate.as_mut()) {
                        t.busy = false;
                        t.session = false;
                        // a mate edited is still the one built next
                        if t.editing.is_none() {
                            t.mate = None;
                        }
                        again = std::mem::take(&mut t.dirty);
                    }
                }
                if again {
                    self.mate_build(doc);
                }
            }
            AssemblyReply::MateFailed { message, dropped } => {
                let mut again = false;
                if let Some(t) = self
                    .doc_mut(doc)
                    .and_then(|d| d.assembly.as_mut())
                    .and_then(|v| v.mate.as_mut())
                {
                    t.busy = false;
                    if dropped {
                        t.session = false;
                        // a mate edited is still there, and still the one
                        // built next
                        if t.editing.is_none() {
                            t.mate = None;
                        }
                    }
                    t.error = Some(message.clone());
                    again = std::mem::take(&mut t.dirty);
                    t.accept &= again;
                    t.put &= again;
                }
                if let Some(d) = self.doc_mut(doc) {
                    read_limited(d);
                }
                self.say_status(message, true);
                if again {
                    self.mate_send(doc);
                }
            }
            AssemblyReply::MateClosed { tree, kept } => {
                if let Some(d) = self.doc_mut(doc) {
                    d.state = *tree;
                    d.prune_selection();
                    sync_scene(d);
                }
                if kept {
                    // a new mate's tool goes on for the next; an edited one's
                    // has closed
                    let goes_on = self
                        .doc(doc)
                        .and_then(|d| d.assembly.as_ref())
                        .is_some_and(|v| v.mate.is_some());
                    self.say_status(
                        if goes_on {
                            words::MATE_KEPT_PICK_TWO_MORE_ENTITIES
                        } else {
                            words::MATE_KEPT
                        },
                        false,
                    );
                }
            }
            AssemblyReply::SubPlan { asked, plan } => self.sub_planned(doc, asked, *plan),
            AssemblyReply::SplitPlan { component, plan } => {
                if let Some(sp) = self
                    .doc_mut(doc)
                    .and_then(|d| d.assembly.as_mut())
                    .and_then(|v| v.splitting.as_mut())
                    .filter(|sp| sp.component == component)
                {
                    sp.ticked = plan.bodies.iter().map(|(n, _)| n.clone()).collect();
                    sp.plan = Some(plan);
                }
            }
            AssemblyReply::Patterned { tree, made } => {
                let Some(d) = self.doc_mut(doc) else {
                    return;
                };
                d.state = *tree;
                sync_scene(d);
                let mut again = false;
                if let Some(t) = d.assembly.as_mut().and_then(|v| v.pattern.as_mut()) {
                    t.busy = false;
                    t.session = true;
                    if made.is_some() {
                        t.made = made;
                    }
                    t.error = None;
                    again = std::mem::take(&mut t.dirty);
                }
                if again {
                    self.pattern_send(doc);
                } else if (self.doc_mut(doc).and_then(|d| d.assembly.as_mut()))
                    .and_then(|v| v.pattern.as_mut())
                    .is_some_and(|t| std::mem::take(&mut t.accept))
                    && let Err(why) = self.pattern_accept(doc)
                {
                    self.say_status(why, true);
                }
            }
            AssemblyReply::PatternFailed { message, dropped } => {
                let mut again = false;
                if let Some(t) = self
                    .doc_mut(doc)
                    .and_then(|d| d.assembly.as_mut())
                    .and_then(|v| v.pattern.as_mut())
                {
                    t.busy = false;
                    if dropped {
                        t.session = false;
                        if t.editing.is_none() {
                            t.made = None;
                        }
                    }
                    t.error = Some(message.clone());
                    again = std::mem::take(&mut t.dirty);
                    t.accept &= again;
                }
                self.say_status(message, true);
                if again {
                    self.pattern_send(doc);
                }
            }
            AssemblyReply::PatternClosed { tree, kept } => {
                if let Some(d) = self.doc_mut(doc) {
                    d.state = *tree;
                    d.prune_selection();
                    sync_scene(d);
                }
                if kept {
                    self.say_status(words::PATTERN_KEPT, false);
                }
            }
            AssemblyReply::Entities { entities } => {
                if let Some(v) = self.doc_mut(doc).and_then(|d| d.assembly.as_mut()) {
                    for (r, e, within) in entities {
                        v.entities_asked.remove(&r);
                        match within.is_empty() {
                            true => v.entities_within.remove(&r),
                            false => v.entities_within.insert(r.clone(), within),
                        };
                        v.entities.insert(r, e);
                    }
                }
                // a drag waiting for them is solved here from now on
                if let Some(d) = self.doc_mut(doc)
                    && let (Some(a), Some(v)) = (d.state.assembly.as_ref(), d.assembly.as_mut())
                    && let Some(drag) = v.drag.as_ref().filter(|g| g.local.is_none())
                    && let Ok(mut local) = LocalDrag::build(a, &drag.component, &drag.within, v)
                {
                    if let Some(to) = &drag.last {
                        local.step(to);
                    }
                    if let Some(drag) = v.drag.as_mut() {
                        drag.local = Some(local);
                    }
                    show_local(d);
                }
                self.mate_progress(doc);
            }
            AssemblyReply::Moved { tree, last } => {
                let mut next = None;
                if let Some(d) = self.doc_mut(doc) {
                    d.state = *tree;
                    let synced = Instant::now();
                    // a drag solved here keeps showing where it put them
                    show_local(d);
                    read_limited(d);
                    // how far behind the pointer what was grabbed is, and
                    // since when the pointer was there
                    if let (Some(drag), Some(a)) = (
                        d.assembly.as_ref().and_then(|v| v.drag.as_ref()),
                        d.state.assembly.as_ref(),
                    ) && let (Some((o, dir, at)), Some(c)) =
                        (drag.ray, a.place_within(&drag.component, &drag.within))
                    {
                        let v = c.point(drag.point) - o;
                        let off = (v - dir * v.dot(dir)).length();
                        log::debug!(
                            target: "cad::latency",
                            "drag: grabbed point {off:.2} mm off the pointer, pointer there {:.1} ms ago, scene synced in {:.2} ms",
                            at.elapsed().as_secs_f64() * 1e3,
                            synced.elapsed().as_secs_f64() * 1e3
                        );
                    }
                    if let Some(drag) = d.assembly.as_mut().and_then(|v| v.drag.as_mut()) {
                        drag.in_flight = false;
                        next = drag.pending.take().map(|p| (drag.moving(), p, drag.turns));
                    }
                }
                // a drag solved here: how far from it the kernel landed
                if last
                    && let Some(d) = self.doc_mut(doc)
                    && let (Some(a), Some(v)) = (d.state.assembly.as_ref(), d.assembly.as_mut())
                    && let Some(shown) = v.landed.take()
                {
                    let bodies = a.bodies();
                    let worst = bodies
                        .placements
                        .iter()
                        .zip(&shown)
                        .enumerate()
                        .map(|(k, (at, s))| {
                            let d = at.translation() - s.translation();
                            let turn = at.rotation().angle_between(s.rotation());
                            let c = a.components.get(bodies.whole(k));
                            let name = c.map_or("", |c| c.name.as_str());
                            (
                                d.length(),
                                turn.to_degrees(),
                                words::name_by_d(&format!("{d:.3?}"), &name).to_string(),
                            )
                        })
                        .max_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)));
                    if let Some((off, deg, name)) = worst {
                        log::debug!(
                            target: "cad::latency",
                            "drag: the kernel landed {name} {off:.3} mm and {deg:.3}° from where it showed"
                        );
                    }
                }
                if !last && let Some((c, p, turns)) = next {
                    self.send_move(doc, c, p, MovePhase::Update, turns);
                }
            }
            AssemblyReply::Failed { what, message } => {
                if let Some(drag) = self
                    .doc_mut(doc)
                    .and_then(|d| d.assembly.as_mut())
                    .and_then(|v| v.drag.as_mut())
                {
                    drag.in_flight = false;
                }
                self.virtual_job_done(doc, None, true);
                // nor was a sub-assembly made or dissolved
                if let Some(v) = self.doc_mut(doc).and_then(|d| d.assembly.as_mut()) {
                    v.regrouped = None;
                    v.exploded_next = None;
                }
                // it never went in: nothing to place
                if let Some(v) = self.doc_mut(doc).and_then(|d| d.assembly.as_mut())
                    && v.placing.as_ref().is_some_and(|p| !p.ready())
                {
                    v.placing = None;
                }
                self.say_status(words::what_failed_message(message, what), true);
            }
        }
    }

    // ------------------------------------------- component patterns

    pub(crate) fn pattern_tool_mut(&mut self) -> Option<&mut PatternTool> {
        self.view_mut().and_then(|v| v.pattern.as_mut())
    }

    pub fn pattern_tool(&self) -> Option<&PatternTool> {
        self.active_assembly()
            .and_then(|d| d.assembly.as_ref())
            .and_then(|v| v.pattern.as_ref())
    }

    /// The other tools put away for a pattern's, or why not: a mate
    /// previewed or a component going in waits for its OK first.
    fn clear_for_pattern(&mut self, doc: DocId) -> Result<(), cad_words::Text> {
        if self.mate_previewing(doc) {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        if let Some(v) = self.view_mut() {
            v.mate = None;
            v.transform = None;
            v.inserting = false;
            v.inner_picks.clear();
        }
        Ok(())
    }

    /// Linear or Circular Component Pattern: what is selected goes in its
    /// boxes, the components whole and an edge, a face or a plane or axis
    /// as its direction; with nothing selected it waits for them.
    fn start_component_pattern(
        &mut self,
        doc: DocId,
        circular: bool,
    ) -> Result<(), cad_words::Text> {
        if let Some(t) = self.pattern_tool_mut() {
            if t.circular == circular {
                return Ok(());
            }
            if t.session || t.busy || t.editing.is_some() {
                return Err(crate::app_state::FINISH_FIRST.into());
            }
            t.circular = circular;
            t.count = if circular { 4 } else { 3 };
            t.error = None;
            self.pattern_build(doc);
            return Ok(());
        }
        self.clear_for_pattern(doc)?;
        let d = self
            .active_assembly()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let a = d
            .state
            .assembly
            .as_ref()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let mut t = PatternTool::new(circular);
        for i in &d.selection.items {
            let Some(c) = a.component(&i.object) else {
                continue;
            };
            match &i.element {
                Some(e) if !e.as_str().is_empty() && t.along.is_none() => {
                    t.along = Some(MateRef::new(i.object.as_str(), e.as_str()));
                }
                _ if c.pattern.is_none() && !t.seeds.contains(&c.name) => {
                    t.seeds.push(c.name.clone());
                }
                _ => {}
            }
        }
        if t.along.is_none()
            && let Some(r) = d.assembly.as_ref().and_then(|v| v.datum_picks.first())
        {
            t.along = Some(r.clone());
        }
        t.active = usize::from(t.along.is_some());
        if let Some(d) = self.active_mut() {
            d.selection.items.clear();
            if let Some(v) = d.assembly.as_mut() {
                v.datum_picks.clear();
                v.pattern = Some(t);
            }
        }
        self.pattern_build(doc);
        Ok(())
    }

    /// A pattern's copy left out, by its place, for every seed, one undo
    /// step (a copy's Skip Instance); the tool's own
    /// Instances to Skip while it runs.
    fn skip_instance(&mut self, doc: DocId, name: &ObjectName) -> Result<(), cad_words::Text> {
        let a = self
            .active_assembly()
            .and_then(|d| d.state.assembly.as_ref())
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let copy = a
            .component(name)
            .and_then(|c| c.pattern.clone())
            .ok_or(SKIP_WHAT)?;
        let p = a
            .patterns
            .iter()
            .find(|p| p.name == copy.pattern)
            .cloned()
            .ok_or(SKIP_WHAT)?;
        if let Some(t) = self.pattern_tool_mut() {
            if t.made.as_ref() != Some(&p.name) {
                return Err(crate::app_state::FINISH_FIRST.into());
            }
            t.toggle_skip(copy.index);
            t.error = None;
            self.pattern_build(doc);
            return Ok(());
        }
        let mut skip = p.skip.clone();
        skip.push(copy.index);
        let params = cad_protocol::assembly::PatternParams {
            doc,
            pattern: Some(p.name.clone()),
            seeds: p.seeds,
            how: p.how,
            along: p.along,
            flip: p.flip,
            across: p.across,
            flip_across: p.flip_across,
            skip: p.how.skipped(&skip),
            expressions: p.expressions,
        };
        let have = self.fresh_meshes(doc);
        let mesh = self.view_mesh();
        self.worker.submit_as(Task::Background, move |k| {
            let got = block(async {
                k.transaction_begin(doc, words::SKIP_INSTANCE).await?;
                let tree = match k.assembly_pattern(params).await {
                    Ok(r) => r.tree,
                    Err(e) => {
                        let _ = k.transaction_abort(doc).await;
                        return Err(e);
                    }
                };
                k.transaction_commit(doc).await?;
                let meshes = meshes_for(k, mesh, doc, &tree, &have).await;
                Ok::<_, cad_kernel::KernelError>((tree, meshes))
            });
            match got {
                Ok((tree, meshes)) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Changed {
                        tree: Box::new(tree),
                        made: vec![],
                        meshes,
                    },
                },
                Err(e) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Failed {
                        what: words::SKIP_INSTANCE.into(),
                        message: crate::app_state::human_text(&e),
                    },
                },
            }
        });
        Ok(())
    }

    /// A component pattern opened in its tool, to change it.
    fn edit_pattern(&mut self, name: &ObjectName) -> Result<(), cad_words::Text> {
        let doc = self.assembly_doc()?;
        let p = self
            .active_assembly()
            .and_then(|d| d.state.assembly.as_ref())
            .and_then(|a| a.patterns.iter().find(|p| &p.name == name))
            .cloned()
            .ok_or(cad_words::Text::from(words::PICK_A_PATTERN_TO_EDIT))?;
        if self.pattern_tool().is_some_and(|t| !t.viewing) {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        self.clear_for_pattern(doc)?;
        let viewing = self.only_looks(doc);
        if let Some(d) = self.active_mut() {
            d.selection.items.clear();
            if let Some(v) = d.assembly.as_mut() {
                v.pattern = Some(PatternTool {
                    viewing,
                    ..PatternTool::editing(&p)
                });
            }
        }
        Ok(())
    }

    /// A click while the tool runs (the view, or a row of the tree): a
    /// component, whole or by a face of it, into the components' box, or
    /// out of it again; an edge, a face, a plane or an axis into the
    /// direction's while that box is the one clicks go into.
    pub(crate) fn pattern_pick(&mut self, args: &Value) -> Option<Result<(), cad_words::Text>> {
        let doc = self.active_assembly()?.id;
        let active = self.pattern_tool()?.active;
        let Some(object) = args.get("object").and_then(Value::as_str) else {
            // a click on nothing is a slip: the picks stay
            return Some(Ok(()));
        };
        let element = args
            .get("element")
            .and_then(Value::as_str)
            .filter(|e| !e.is_empty());
        let object = ObjectName::from(object);
        let r = MateRef::from_pick(&object, element);
        let whole = element.is_none();
        let made = self.pattern_tool()?.made.clone();
        // Instances to Skip: a copy of this pattern clicked is left out, by
        // its place, for every seed
        // the Origin has the axes a direction takes: its row opens on them
        let way = matches!(
            active,
            crate::assembly_edit::ALONG_BOX | crate::assembly_edit::ACROSS_BOX
        );
        let origin = way && r.datum == Some(cad_core::assembly::Datum::Origin);
        if origin && let Some(d) = self.active_mut() {
            d.expanded
                .insert(crate::assembly_panels::origin_key(&object));
        }
        let Some(a) = self
            .active_assembly()
            .and_then(|d| d.state.assembly.as_ref())
        else {
            return Some(Ok(()));
        };
        let picked: Result<(), cad_words::Text> = if origin {
            Err(words::PICK_ONE_OF_THE_ORIGINS_AXES.into())
        } else if active == 2 {
            match a.component(&object).map(|c| (c, &c.pattern)) {
                Some((_, Some(x))) if Some(&x.pattern) == made.as_ref() => {
                    let index = x.index;
                    self.pattern_tool_mut()?.toggle_skip(index);
                    Ok(())
                }
                Some(_) => Err(cad_words::Text::from(
                    words::CLICK_A_COPY_THIS_PATTERN_PLACES,
                )),
                None => Ok(()),
            }
        } else if whole || active == 1 {
            match a.component(&object) {
                Some(c) => match &c.pattern {
                    Some(x) => {
                        let by = a
                            .patterns
                            .iter()
                            .find(|p| p.name == x.pattern)
                            .map_or(x.pattern.to_string(), |p| p.label.clone());
                        Err(words::by_places_display_name_pick_a(&by, &c.display_name()))
                    }
                    None => {
                        let name = c.name.clone();
                        let t = self.pattern_tool_mut()?;
                        match t.seeds.iter().position(|s| s == &name) {
                            Some(i) => {
                                t.seeds.remove(i);
                            }
                            None => t.seeds.push(name),
                        }
                        Ok(())
                    }
                },
                // the assembly's own planes go only in the direction's box
                None => Ok(()),
            }
        } else if self.pattern_takes(&object, element, &r) {
            let t = self.pattern_tool_mut()?;
            if active == crate::assembly_edit::ACROSS_BOX {
                t.across = Some(r);
            } else {
                t.along = Some(r);
            }
            // on to what it copies
            t.active = 1;
            Ok(())
        } else {
            // what the box takes, as the empty box says it
            let t = self.pattern_tool()?;
            Err(t.contract().inputs[active].prompt.into())
        };
        if let Err(why) = picked {
            return Some(Err(why.into()));
        }
        if let Some(t) = self.pattern_tool_mut() {
            t.error = None;
        }
        self.pattern_build(doc);
        Some(Ok(()))
    }

    /// Whether the pattern's direction box takes what was clicked, by its
    /// contract's set (as the Mate reads its box): a
    /// component's face or edge, or a plane or axis of one or of the
    /// assembly; never a vertex, a point or a component whole.
    fn pattern_takes(&self, object: &ObjectName, element: Option<&str>, r: &MateRef) -> bool {
        let (Some(d), Some(t)) = (self.active_assembly(), self.pattern_tool()) else {
            return false;
        };
        let Some(a) = d.state.assembly.as_ref() else {
            return false;
        };
        let what = match (r.datum, element) {
            (Some(datum), _) => match datum {
                cad_core::assembly::Datum::FrontPlane
                | cad_core::assembly::Datum::TopPlane
                | cad_core::assembly::Datum::RightPlane => cad_tools::Element::Plane,
                cad_core::assembly::Datum::XAxis
                | cad_core::assembly::Datum::YAxis
                | cad_core::assembly::Datum::ZAxis => cad_tools::Element::Axis,
                cad_core::assembly::Datum::Origin => cad_tools::Element::Point,
            },
            (None, Some(e)) => {
                match d.model_element(object, &cad_core::ids::ElementName(e.to_owned())) {
                    Some(w) => w,
                    None => return false,
                }
            }
            (None, None) => cad_tools::Element::Component,
        };
        t.contract().inputs[0].set.check(&what).is_ok()
            && (a.component(object).is_some() || (r.datum.is_some() && a.holds(object)))
    }

    /// How long what the pattern copies is in its direction, all of it
    /// together; the longest way of it while the direction is not known here
    /// (the engine reads an edge or a face). With `second`, in Direction 2.
    fn pattern_length(&self, second: bool) -> Option<f64> {
        let d = self.active_assembly()?;
        let a = d.state.assembly.as_ref()?;
        let t = self.pattern_tool()?;
        let seeds: Vec<(ObjectName, Placement)> = t
            .seeds
            .iter()
            .filter_map(|s| Some((s.clone(), a.component(s)?.placement)))
            .collect();
        let [lo, hi] = group_bounds(d, &seeds)?;
        let size = hi - lo;
        let along = match second {
            true => t.across.as_ref().filter(|_| t.has_second())?,
            false => t.along.as_ref()?,
        };
        let dir = d
            .assembly
            .as_ref()
            .and_then(|v| v.placed_entity(a, along))
            .and_then(|e| cad_core::assembly::pattern_axis(&e, false))
            .map(|(_, dir)| dir);
        Some(match dir {
            Some(dir) => size.dot(dir.abs()),
            None => size.max_element(),
        })
    }

    /// Builds the pattern as the tool has it: made in a step held open the
    /// first time (the preview), changed after. Only the latest goes while
    /// one is out; nothing holds the app for it.
    pub(crate) fn pattern_build(&mut self, doc: DocId) {
        // changed since OK was asked for: it is asked for again
        if let Some(t) = self.pattern_tool_mut() {
            t.accept = false;
        }
        self.pattern_send(doc);
    }

    fn pattern_send(&mut self, doc: DocId) {
        if self.pattern_tool().is_some_and(|t| t.viewing) {
            log::error!("a build asked of a pattern only looked at, not made");
            return;
        }
        let Some(t) = self.pattern_tool_mut() else {
            return;
        };
        if !t.ready() {
            return;
        }
        if t.busy {
            t.dirty = true;
            return;
        }
        for second in [false, true] {
            if let Some(long) = self.pattern_length(second)
                && let Some(t) = self.pattern_tool_mut()
            {
                t.room(long, second);
            }
        }
        let Some(t) = self.pattern_tool_mut() else {
            return;
        };
        let Some(along) = t.along.clone() else {
            return;
        };
        t.busy = true;
        t.busy_since = Some(Instant::now());
        let open = t.session;
        let params = cad_protocol::assembly::PatternParams {
            doc,
            pattern: t.made.clone(),
            seeds: t.seeds.clone(),
            how: t.how(),
            along,
            flip: t.flip,
            across: t.across.clone().filter(|_| t.has_second()),
            flip_across: t.flip_across && t.has_second(),
            skip: t.skipped(),
            expressions: t.sent_expressions(),
        };
        let step = match &t.editing {
            Some((_, label)) => words::edit_label(&label),
            None => t.name().into(),
        };
        self.worker.submit_as(Task::Background, move |k| {
            let r = block(async {
                if !open {
                    k.transaction_begin(doc, step).await?;
                }
                k.assembly_pattern(params).await
            });
            match r {
                Ok(r) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Patterned {
                        tree: Box::new(r.tree),
                        made: r.made,
                    },
                },
                Err(e) => {
                    if !open {
                        let _ = block(k.transaction_abort(doc));
                    }
                    KernelReply::Assembly {
                        doc,
                        reply: AssemblyReply::PatternFailed {
                            message: crate::app_state::human_text(&e),
                            dropped: !open,
                        },
                    }
                }
            }
        });
        if let Some(t) = self.pattern_tool_mut() {
            t.session = true;
        }
    }

    /// OK: the pattern kept, one undo step, and the tool closes.
    fn pattern_accept(&mut self, doc: DocId) -> Result<(), cad_words::Text> {
        if self.pattern_tool().is_some_and(|t| t.viewing) {
            self.pattern_close(doc, false);
            return Ok(());
        }
        let vars = self
            .active()
            .map(|d| d.state.variables().to_vec())
            .unwrap_or_default();
        let t = self
            .pattern_tool_mut()
            .ok_or(cad_words::Text::from(words::THE_PATTERN_TOOL_IS_NOT_OPEN))?;
        if t.entry.is_some() {
            let changed = t.commit_entry(&cad_core::units::Vars(&vars));
            if t.entry.is_some() {
                return Err(words::FIX_THE_VALUE_FIRST.into());
            }
            if changed {
                self.pattern_build(doc);
            }
        }
        let t = self
            .pattern_tool_mut()
            .ok_or(cad_words::Text::from(words::THE_PATTERN_TOOL_IS_NOT_OPEN))?;
        if let Some(why) = t.ok_waits() {
            return Err(why.into());
        }
        // what was changed last waits for the build out
        if t.dirty {
            t.accept = true;
            return Ok(());
        }
        let open = t.session;
        self.pattern_close(doc, open);
        Ok(())
    }

    /// The tool's step ended, kept or taken back, and the tool closed.
    pub(crate) fn pattern_close(&mut self, doc: DocId, keep: bool) {
        let open = self.pattern_tool().is_some_and(|t| t.session);
        if let Some(v) = self.view_mut() {
            v.pattern = None;
        }
        if !open {
            return;
        }
        let task = if keep {
            Task::named(words::PATTERNING.text())
        } else {
            Task::Background
        };
        self.worker.submit_as(task, move |k| {
            let r = block(async {
                if keep {
                    k.transaction_commit(doc).await?;
                } else {
                    k.transaction_abort(doc).await?;
                }
                k.doc_tree(doc).await
            });
            match r {
                Ok(tree) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::PatternClosed {
                        tree: Box::new(tree),
                        kept: keep,
                    },
                },
                Err(e) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Failed {
                        what: words::COMPONENT_PATTERN.into(),
                        message: crate::app_state::human_text(&e),
                    },
                },
            }
        });
    }

    /// The tool's keys: a digit types its spacing or angle, Enter is OK,
    /// Esc Cancel, Tab the next box; its field typed in takes them while
    /// open.
    pub(crate) fn pattern_key(&mut self, key: &str, ch: Option<char>) -> bool {
        let Some(doc) = self.active_assembly().map(|d| d.id) else {
            return false;
        };
        let vars = self
            .active()
            .map(|d| d.state.variables().to_vec())
            .unwrap_or_default();
        let units = self.units();
        let Some(t) = self.pattern_tool_mut() else {
            return false;
        };
        // one only looked at types nothing: Enter and Esc
        // close it
        if t.viewing && !matches!(key, "enter" | "escape") {
            return false;
        }
        use crate::value_field::Keyed;
        if t.entry.is_none() {
            if let Some(c) = ch
                && crate::value_field::starts_value(c)
            {
                t.typing = crate::assembly_edit::PatternField::Gap;
                t.entry = Some(crate::value_field::ValueField::starting(
                    c,
                    t.kind(t.typing),
                    units,
                ));
                return true;
            }
            return match key {
                "enter" => {
                    self.run("pattern.accept", Value::Null);
                    true
                }
                "escape" => {
                    self.run("pattern.cancel", Value::Null);
                    true
                }
                "tab" => {
                    // on to Instances to Skip too, as its hint says
                    t.active = t.next_box();
                    true
                }
                _ => false,
            };
        }
        match crate::value_field::field_key(&mut t.entry, key, ch) {
            // the value taken and OK, as in every other tool
            Keyed::Enter => {
                self.run("pattern.accept", Value::Null);
                true
            }
            k @ Keyed::Tab => {
                let built = t.commit_entry(&cad_core::units::Vars(&vars));
                // Tab goes on to the other value; one refused stays open
                let next = (k == Keyed::Tab && t.entry.is_none()).then(|| t.next_field());
                if built {
                    self.pattern_build(doc);
                }
                if let Some(f) = next {
                    self.run("pattern.type", serde_json::json!({ "field": f.name() }));
                }
                true
            }
            Keyed::Taken => true,
            Keyed::Not => false,
        }
    }

    // ------------------------------------------------------------ the Mate tool

    /// The value being typed in the Mate tool or in Move or Rotate
    /// Component, which the variables' list reads (`variable_list`).
    /// Freeform's Move, Rotate, Scale or Duplicate of the Curves' too, as Move Component's.
    pub(crate) fn assembly_entry(&self) -> Option<&crate::value_field::ValueField> {
        if let Some(f) = self
            .active()
            .and_then(|d| d.curves_move.as_ref())
            .and_then(|m| m.entry.as_ref())
        {
            return Some(f);
        }
        let v = self.active_assembly()?.assembly.as_ref()?;
        v.mate
            .as_ref()
            .and_then(|t| t.entry.as_ref())
            .or_else(|| v.pattern.as_ref().and_then(|t| t.entry.as_ref()))
            .or_else(|| v.transform.as_ref().and_then(|t| t.entry.as_ref()))
    }

    pub(crate) fn assembly_entry_mut(&mut self) -> Option<&mut crate::value_field::ValueField> {
        if self
            .active()
            .and_then(|d| d.curves_move.as_ref())
            .is_some_and(|m| m.entry.is_some())
        {
            return self
                .active_mut()
                .and_then(|d| d.curves_move.as_mut())
                .and_then(|m| m.entry.as_mut());
        }
        let v = self.view_mut()?;
        if v.pattern.as_ref().is_some_and(|t| t.entry.is_some()) {
            return v.pattern.as_mut().and_then(|t| t.entry.as_mut());
        }
        match v.mate.as_mut().and_then(|t| t.entry.as_mut()) {
            Some(f) => Some(f),
            None => v.transform.as_mut().and_then(|t| t.entry.as_mut()),
        }
    }

    pub(crate) fn mate_tool_mut(&mut self) -> Option<&mut MateTool> {
        self.view_mut().and_then(|v| v.mate.as_mut())
    }

    pub fn mate_tool(&self) -> Option<&MateTool> {
        self.active_assembly()
            .and_then(|d| d.assembly.as_ref())
            .and_then(|v| v.mate.as_ref())
    }

    /// The two picks' entities placed in the assembly, once known.
    fn mate_entities(&self) -> Option<(Entity, Entity)> {
        let d = self.active_assembly()?;
        let a = d.state.assembly.as_ref()?;
        let v = d.assembly.as_ref()?;
        let t = v.mate.as_ref()?;
        // a datum is known at once, on a component or the assembly's own
        Some((
            v.placed_entity(a, t.picks.first()?)?,
            v.placed_entity(a, t.picks.get(1)?)?,
        ))
    }

    /// `assembly.mate`: opens the tool, taking what is selected (two
    /// entities mate at once), else waiting for picks.
    fn start_mate(&mut self, doc: DocId) -> Result<(), cad_words::Text> {
        if self.mate_tool().is_some() {
            return Ok(());
        }
        // one floating panel at a time: Measure closes, what it picked
        // going into the mate as anything selected does
        if let Some(d) = self.active_mut()
            && d.evaluate.panel == Some(crate::evaluate::EvalPanel::Measure)
        {
            d.evaluate.panel = None;
            d.evaluate.distance = None;
        }
        // a component going in is put down where it is, as a click puts
        // it, then Mate starts once it is in; not yet
        // anywhere (the pointer never in the view), it goes as Esc takes it
        if self.assembly_placing() {
            self.place_accept(doc)?;
            if self.assembly_placing() {
                self.place_cancel(doc);
            }
            self.wait_then("assembly.mate", Value::Null);
            self.run_pending_start();
            return Ok(());
        }
        let mut selected: Vec<MateRef> = self
            .active()
            .map(|d| {
                d.selection
                    .items
                    .iter()
                    .filter(|i| {
                        d.state
                            .assembly
                            .as_ref()
                            .is_some_and(|a| a.component(&i.object).is_some())
                    })
                    .map(|i| {
                        MateRef::new(i.object.as_str(), i.element.clone().unwrap_or_default().0)
                    })
                    .collect()
            })
            .unwrap_or_default();
        // planes, axes and origins picked go in as faces do
        if let Some(v) = self.active().and_then(|d| d.assembly.as_ref()) {
            selected.extend(v.datum_picks.iter().cloned());
        }
        // faces, edges and vertices selected are mated; with none, two
        // components selected whole (their rows) lock. A
        // component selected whole beside an element is not a pick: the
        // tool would lock it to whatever comes next
        let elements: Vec<MateRef> = selected.iter().filter(|r| !r.whole()).cloned().collect();
        let picks = if elements.is_empty() && selected.len() >= 2 {
            selected
        } else {
            elements
        };
        let mut tool = MateTool::default();
        for p in picks {
            if tool.picks.len() < 2 {
                tool.pick(p);
            }
        }
        if let Some(d) = self.active_mut() {
            d.selection.items.clear();
            if let Some(v) = d.assembly.as_mut() {
                v.mate = Some(tool);
                v.inserting = false;
                v.datum_picks.clear();
                v.inner_picks.clear();
                // one tool at a time: Move or Rotate Component gives way
                v.transform = None;
            }
        }
        self.mate_progress(doc);
        Ok(())
    }

    fn edit_mate(&mut self, doc: DocId, name: &ObjectName) -> Result<(), cad_words::Text> {
        let m = self
            .active_assembly()
            .and_then(|d| d.state.assembly.as_ref())
            .and_then(|a| a.mate(name))
            .cloned()
            .ok_or(cad_words::Text::from(words::THAT_IS_NOT_A_MATE))?;
        if self.mate_previewing(doc) {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        let viewing = self.only_looks(doc);
        if let Some(v) = self.view_mut() {
            v.mate = Some(MateTool {
                viewing,
                ..MateTool::editing(&m)
            });
            v.inserting = false;
        }
        // its entities, so its kind can change
        self.mate_progress(doc);
        Ok(())
    }

    /// `assembly.pick_datum {"component", "datum", "extend"?}`: a plane,
    /// axis or origin of a component, or of the assembly (`component` its
    /// own name), from its tree row or the view: the Mate
    /// tool takes it as a face; else it is picked (Shift or Cmd adds it,
    /// or lets it go), for Mate to start with.
    fn pick_datum(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let owner = args
            .get("component")
            .and_then(Value::as_str)
            .map(ObjectName::from)
            .ok_or(cad_words::Text::from(words::WHICH_COMPONENTS))?;
        let datum: cad_core::assembly::Datum = args
            .get("datum")
            .cloned()
            .and_then(|d| serde_json::from_value(d).ok())
            .ok_or(cad_words::Text::from(words::WHICH_PLANE_AXIS_OR_ORIGIN))?;
        let holds = self
            .active_assembly()
            .and_then(|d| d.state.assembly.as_ref())
            .is_some_and(|a| a.holds(&owner));
        if !holds {
            return Err(words::THAT_COMPONENT_IS_NO_LONGER_IN.into());
        }
        if self.mate_tool().is_some() {
            let pick = json!({ "object": owner.as_str(), "element": datum.token() });
            return self.mate_pick(&pick).unwrap_or(Ok(()));
        }
        if self.pattern_tool().is_some() {
            let pick = json!({ "object": owner.as_str(), "element": datum.token() });
            return self.pattern_pick(&pick).unwrap_or(Ok(()));
        }
        if self.sub_tool().is_some() {
            return self
                .sub_pick(&json!({ "object": owner.as_str() }))
                .unwrap_or(Ok(()));
        }
        if self.explode_tool().is_some() {
            let pick = json!({ "object": owner.as_str(), "element": datum.token() });
            return self.explode_pick(&pick).unwrap_or(Ok(()));
        }
        // the Section tool open: the plane is where it cuts, the
        // assembly's own or a component's where it is placed
        let sectioning = self.active().is_some_and(|d| {
            d.evaluate.section_tool.is_some()
                && d.evaluate.panel == Some(crate::evaluate::EvalPanel::Section)
        });
        if sectioning {
            let pick = json!({ "object": owner.as_str(), "element": datum.token() });
            self.run("evaluate.section_plane", pick);
            return Ok(());
        }
        let extend = args.get("extend").and_then(Value::as_bool).unwrap_or(false);
        let r = MateRef::datum(owner.as_str(), datum);
        if let Some(d) = self.active_mut() {
            if !extend {
                d.selection.items.clear();
            }
            if let Some(v) = d.assembly.as_mut() {
                match v.datum_picks.iter().position(|p| p == &r) {
                    Some(i) if extend => {
                        v.datum_picks.remove(i);
                    }
                    Some(_) => v.datum_picks = vec![r],
                    None if extend => v.datum_picks.push(r),
                    None => v.datum_picks = vec![r],
                }
            }
        }
        Ok(())
    }

    /// Whether a tool has the assembly's clicks: a click on a row inside a
    /// component then takes the whole component, which is what they work on.
    pub(crate) fn assembly_tool_running(&self) -> bool {
        self.active_assembly()
            .and_then(|d| d.assembly.as_ref())
            .is_some_and(|v| {
                v.mate.is_some()
                    || v.pattern.is_some()
                    || v.transform.is_some()
                    || v.placing.is_some()
                    || v.drag.is_some()
                    || v.grab.is_some()
                    || v.sub.is_some()
                    || v.explode.tool.is_some()
            })
    }

    /// `assembly.pick_inner {"component", "item", "extend"?}`: a part or body
    /// inside a component, from its row: it alone is selected, lit in the view,
    /// and H hides it (Shift or Cmd adds it, or lets it go). With `"show"`,
    /// from the view's menu, the tree opens to its row.
    fn pick_inner(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let component = args
            .get("component")
            .and_then(Value::as_str)
            .map(ObjectName::from)
            .ok_or(cad_words::Text::from(words::WHICH_COMPONENT))?;
        let item: cad_core::assembly::HiddenItem = args
            .get("item")
            .and_then(|i| serde_json::from_value(i.clone()).ok())
            .ok_or(cad_words::Text::from(words::WHICH_PART_OR_BODY_IN_IT))?;
        let extend = args.get("extend").and_then(Value::as_bool).unwrap_or(false);
        if self.assembly_tool_running() {
            self.run(
                "selection.set",
                json!({ "object": component.as_str(), "extend": extend }),
            );
            return Ok(());
        }
        let holds = self
            .active_assembly()
            .and_then(|d| d.state.assembly.as_ref())
            .is_some_and(|a| a.component(&component).is_some());
        if !holds {
            return Err(words::THAT_COMPONENT_IS_NO_LONGER_IN.into());
        }
        let pick = InnerPick { component, item };
        let show = args.get("show").and_then(Value::as_bool).unwrap_or(false);
        if let Some(d) = self.active_mut() {
            d.selection.items.clear();
            d.row_picked = None;
            if show && let Some(v) = &d.assembly {
                let way = &pick.item.path;
                // open what it is in, not its own row
                let ups = if pick.item.body.is_some() {
                    way.len() + 1
                } else {
                    way.len()
                };
                d.expanded.insert(pick.component.clone());
                for n in 1..ups {
                    let key = crate::assembly_panels::inner_key(&pick.component, &way[..n]);
                    d.expanded.insert(key);
                }
                *v.follow_inner.borrow_mut() = Some(pick.clone());
            }
            if let Some(v) = d.assembly.as_mut() {
                v.datum_picks.clear();
                match v.inner_picks.iter().position(|p| p == &pick) {
                    Some(i) if extend => {
                        v.inner_picks.remove(i);
                    }
                    Some(_) => v.inner_picks = vec![pick],
                    None if extend => v.inner_picks.push(pick),
                    None => v.inner_picks = vec![pick],
                }
            }
        }
        Ok(())
    }

    /// A row inside a component right-clicked: selected (kept with the others
    /// when it is one of them), then what applies to it alone opens at `at`.
    pub fn open_inner_menu(
        &mut self,
        row: &crate::assembly_panels::InnerRow,
        hidden: bool,
        opens_assembly: bool,
        at: (f32, f32),
    ) {
        if self.assembly_tool_running() {
            return;
        }
        let Some(d) = self.active().filter(|d| {
            d.feature_tool.is_none() && matches!(d.mode, crate::app_state::Mode::Model)
        }) else {
            return;
        };
        let kept = d.assembly.as_ref().is_some_and(|v| {
            v.inner_picks
                .iter()
                .any(|p| p.component == row.top && p.item == row.item)
        });
        if !kept {
            self.run(
                "assembly.pick_inner",
                json!({ "component": row.top.as_str(), "item": row.item }),
            );
        }
        let Some(d) = self.active() else { return };
        let entries = crate::menus::inner_row(d, row, hidden, opens_assembly);
        let several = d.assembly.as_ref().is_some_and(|v| v.inner_picks.len() > 1);
        self.open_menu_on(at, entries, several);
    }

    /// OK of Move or Rotate Component: a value typed goes along or about
    /// the axis last dragged, solved by the engine (one undo step); with
    /// none, the tool ends.
    fn transform_accept(&mut self, doc: DocId) -> Result<(), cad_words::Text> {
        let vars = self
            .active()
            .map(|d| d.state.variables().to_vec())
            .unwrap_or_default();
        let Some(t) = self.view_mut().and_then(|v| v.transform.as_mut()) else {
            return Ok(());
        };
        let Some(mut f) = t.entry.take() else {
            if let Some(v) = self.view_mut() {
                v.transform = None;
            }
            return Ok(());
        };
        let value = match f.read(&cad_core::units::Vars(&vars)) {
            Ok(typed) => typed.value(),
            Err(e) => {
                f.error = Some(e);
                t.entry = Some(f);
                return Err(words::FIX_THE_VALUE_FIRST.into());
            }
        };
        let (motion, axis) = (t.motion, t.axis);
        t.amount = value;
        let d = self
            .active_assembly()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let Some((g, names)) = component_gizmo(d) else {
            return Err(crate::assembly_grab::movable(d)
                .err()
                .unwrap_or_else(|| words::SELECT_A_FLOATING_COMPONENT_TO_MOVE.into())
                .into());
        };
        let a = d
            .state
            .assembly
            .as_ref()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        // each along or about the gizmo's axis, several about their middle
        let to = |at: &Placement| match motion {
            Motion::Move => Placement::new(at.rotation(), at.translation() + g.axes[axis] * value),
            Motion::Rotate => crate::assembly_edit::turned(at, g.centre, g.axes[axis], value),
        };
        if let Some((component, within, at)) = crate::flexible::handled(d) {
            let at = to(&at);
            let turns = motion == Motion::Rotate;
            let (what, doing) = match turns {
                true => (words::ROTATE_COMPONENT, grab_words::TURNING_THE_COMPONENT),
                false => (words::MOVE_COMPONENT, grab_words::MOVING_THE_COMPONENT),
            };
            self.assembly_job(doc, what, doing.text(), move |k| {
                block(k.assembly_move_within(
                    doc,
                    &component,
                    within,
                    at,
                    None,
                    None,
                    turns,
                    vec![],
                ))
            });
            return Ok(());
        }
        let placed: Vec<(ObjectName, Placement)> = names
            .iter()
            .filter_map(|name| a.component(name))
            .map(|c| (c.name.clone(), to(&c.placement)))
            .collect();
        self.move_together(doc, placed, motion == Motion::Rotate);
        Ok(())
    }

    /// The keys while Move or Rotate Component runs: a digit starts its
    /// value, the field takes the keys typed, Enter is OK and Esc
    /// Cancel (the field's first).
    pub(crate) fn transform_key(&mut self, key: &str, ch: Option<char>) -> bool {
        // a component going in: Enter leaves it where it shows
        if key == "enter" && self.assembly_placing() {
            self.run("assembly.place_accept", Value::Null);
            return true;
        }
        // Split Part…: Enter is its OK
        if key == "enter" && self.assembly_splitting() {
            self.run("assembly.split_accept", Value::Null);
            return true;
        }
        if key == "enter" && self.sub_tool().is_some() {
            self.run("assembly.sub_accept", Value::Null);
            return true;
        }
        let units = self.units();
        let Some(t) = self.view_mut().and_then(|v| v.transform.as_mut()) else {
            return false;
        };
        use crate::value_field::Keyed;
        if t.entry.is_none() {
            if let Some(c) = ch
                && crate::value_field::starts_value(c)
            {
                t.entry = Some(crate::value_field::ValueField::starting(
                    c,
                    t.value_kind(),
                    units,
                ));
                return true;
            }
            return match key {
                "enter" => {
                    self.run("assembly.transform_accept", Value::Null);
                    true
                }
                "escape" => {
                    self.run("assembly.transform_cancel", Value::Null);
                    true
                }
                _ => false,
            };
        }
        match crate::value_field::field_key(&mut t.entry, key, ch) {
            Keyed::Enter | Keyed::Tab => {
                self.run("assembly.transform_accept", Value::Null);
                true
            }
            Keyed::Taken => true,
            Keyed::Not => false,
        }
    }

    /// The sub-assemblies selected made flexible, their insides moving here as
    /// their own mates leave them free, or rigid again as they have them.
    fn set_flexible(&mut self, doc: DocId, flexible: bool) -> Result<(), cad_words::Text> {
        let open = cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST);
        let d = self.active_assembly().ok_or(open)?;
        let comps: Vec<ObjectName> = selected_components(d)
            .into_iter()
            .filter(|n| {
                (d.state.assembly.as_ref())
                    .and_then(|a| a.component(n))
                    .is_some_and(|c| c.sub.is_some())
            })
            .collect();
        if comps.is_empty() {
            return Err(words::SELECT_A_SUB_ASSEMBLY.into());
        }
        let n = comps.len();
        let (what, doing) = match flexible {
            true => (words::MAKE_FLEXIBLE, words::making_flexible(n)),
            false => (words::MAKE_RIGID, words::making_rigid(n)),
        };
        self.assembly_job(doc, what, doing.to_string(), move |k| {
            block(k.assembly_set_flexible(doc, comps, flexible))
        });
        Ok(())
    }

    /// What is picked, one thing alone, inside a flexible sub-assembly where it
    /// moves by itself.
    fn loose_pick(&self) -> Option<(ObjectName, Vec<ObjectName>)> {
        let d = self.active_assembly()?;
        let [pick] = d.assembly.as_ref()?.inner_picks.as_slice() else {
            return None;
        };
        let within = crate::flexible::loose(d, pick);
        (!within.is_empty()).then(|| (pick.component.clone(), within))
    }

    /// A click on something that moves inside a flexible sub-assembly while
    /// Move or Rotate Component runs takes that alone. Whether it did.
    pub(crate) fn transform_takes(&mut self, args: &Value) -> bool {
        let of = || {
            let d = self.active_assembly()?;
            d.assembly.as_ref()?.transform.as_ref()?;
            if args.get("extend").and_then(Value::as_bool) == Some(true) {
                return None;
            }
            let object = ObjectName::from(args.get("object")?.as_str()?);
            let element = cad_core::ids::ElementName(args.get("element")?.as_str()?.to_owned());
            let within = crate::flexible::taken(d, &object, &element);
            (!within.is_empty()).then_some((object, within))
        };
        let Some((component, within)) = of() else {
            return false;
        };
        if let Some(d) = self.active_mut() {
            d.selection.items.clear();
            if let Some(v) = d.assembly.as_mut() {
                v.datum_picks.clear();
                v.inner_picks = vec![InnerPick {
                    component: component.clone(),
                    item: cad_core::assembly::HiddenItem {
                        path: within.clone(),
                        body: None,
                    },
                }];
                if let Some(t) = v.transform.as_mut() {
                    t.inside = Some((component, within));
                }
            }
        }
        true
    }

    /// The meshes of flexible sub-assemblies whose insides have moved, asked
    /// for once those stand.
    fn insides_follow(&mut self, doc: DocId) {
        let asks = self.doc_mut(doc).is_some_and(|d| {
            match (d.state.assembly.as_ref(), d.assembly.as_mut()) {
                (Some(a), Some(v)) => crate::flexible::to_ask(a, v),
                _ => false,
            }
        });
        if !asks {
            return;
        }
        let have = self.fresh_meshes(doc);
        let mesh = self.view_mesh();
        // drawn already where they are: nothing waits for it
        self.worker.submit_as(Task::Background, move |k| {
            let got = block(async {
                let tree = k.doc_tree(doc).await?;
                let meshes = meshes_for(k, mesh, doc, &tree, &have).await;
                Ok::<_, cad_kernel::KernelError>((tree, meshes))
            });
            let reply = match got {
                Ok((tree, meshes)) => AssemblyReply::Changed {
                    tree: Box::new(tree),
                    made: vec![],
                    meshes,
                },
                Err(e) => AssemblyReply::Failed {
                    what: words::SHOW_THE_ASSEMBLY.into(),
                    message: human_text(&e),
                },
            };
            KernelReply::Assembly { doc, reply }
        });
    }

    /// A gizmo handle taken on `component`: its drag begins, solved here
    /// once its mates' entities are known (as a drag of it in the view).
    pub(crate) fn assembly_gizmo_begin(
        &mut self,
        component: ObjectName,
        handle: cad_render::gizmo::Handle,
    ) {
        let Some(doc) = self.active_assembly().map(|d| d.id) else {
            return;
        };
        let Some(d) = self.active_assembly() else {
            return;
        };
        // what moves inside a flexible sub-assembly, or the component
        let within = crate::flexible::handled(d).map_or_else(Vec::new, |(_, within, _)| within);
        let Some(start) = d
            .state
            .assembly
            .as_ref()
            .and_then(|a| a.place_within(&component, &within))
        else {
            return;
        };
        let local = match (d.state.assembly.as_ref(), d.assembly.as_ref()) {
            (Some(a), Some(v)) => LocalDrag::build(a, &component, &within, v).ok(),
            _ => None,
        };
        if let Some(v) = self.view_mut() {
            if let Some(t) = v.transform.as_mut()
                && let Some(i) = handle.axis()
            {
                t.axis = i;
                t.amount = 0.0;
                t.entry = None;
            }
            v.drag = Some(ComponentDrag {
                component: component.clone(),
                within: within.clone(),
                start,
                point: DVec3::ZERO,
                at: (0.0, 0.0),
                centre: start.translation(),
                rotate: true,
                turns: matches!(handle, cad_render::gizmo::Handle::Ring(_)),
                in_flight: true,
                pending: None,
                began: true,
                ray: None,
                local,
                last: None,
                stopped: None,
            });
        }
        let turns = matches!(handle, cad_render::gizmo::Handle::Ring(_));
        self.send_move(
            doc,
            (component, within),
            DragTo::Place(start),
            MovePhase::Begin,
            turns,
        );
    }

    /// A gizmo handle dragged: the component asked to `to`, its mates
    /// holding it; `amount` what the label beside the pointer says.
    pub(crate) fn assembly_drag_place(&mut self, to: Placement, amount: f64) {
        let Some(doc) = self.active_assembly().map(|d| d.id) else {
            return;
        };
        let target = DragTo::Place(to);
        let mut send = None;
        if let Some(d) = self.doc_mut(doc) {
            if let Some(t) = d.assembly.as_mut().and_then(|v| v.transform.as_mut()) {
                t.amount = amount;
            }
            if let Some(drag) = d.assembly.as_mut().and_then(|v| v.drag.as_mut()) {
                drag.last = Some(target);
                if let Some(local) = drag.local.as_mut() {
                    local.step(&target);
                } else if drag.in_flight {
                    drag.pending = Some(target);
                } else {
                    drag.in_flight = true;
                    send = Some((drag.moving(), drag.turns));
                }
            }
            show_local(d);
            read_limited(d);
        }
        self.say_stops();
        if let Some((c, turns)) = send {
            self.send_move(doc, c, target, MovePhase::Update, turns);
        }
    }

    /// The row of what is inside a component the pointer came onto (`on`) or left,
    /// lit alone in the view; while a tool is at work a click there takes the whole
    /// component, so the whole component lights. Whether that changed. The row left
    /// may say so after the next has said it is on: it takes only its own light away.
    pub fn set_inner_hover(&mut self, pick: InnerPick, on: bool) -> bool {
        if on && self.assembly_tool_running() {
            return self.set_hover(Some(pick.component));
        }
        let another = self
            .active()
            .and_then(|d| d.assembly.as_ref())
            .and_then(|v| v.hover_inner.as_ref())
            .is_some_and(|h| *h != pick);
        if !on && another {
            return false;
        }
        let left = self.leave_hover(&pick.component);
        let Some(v) = self.view_mut() else {
            return left;
        };
        let now = on.then_some(pick);
        if v.hover_inner == now {
            return left;
        }
        v.hover_inner = now;
        true
    }

    /// The datum whose tree row the pointer came onto (`on`) or left, lit in the
    /// view; one left takes only its own light away. Whether that changed.
    pub fn set_datum_hover(&mut self, r: MateRef, on: bool) -> bool {
        let Some(v) = self.view_mut() else {
            return false;
        };
        if on == (v.hover_datum.as_ref() == Some(&r)) {
            return false;
        }
        v.hover_datum = on.then_some(r);
        true
    }

    /// The datum the view draws under `(x, y)`, before any face behind it.
    pub fn assembly_datum_at(&self, x: f64, y: f64, w: f64, h: f64) -> Option<MateRef> {
        use cad_core::assembly::Datum;
        let d = self.active_assembly()?;
        let face =
            cad_render::raypick::pick_face(&d.scene, &d.camera, x, y, w, h).map(|hit| hit.depth);
        let r = crate::assembly_datums::at(d, x, y, w, h, face)?;
        // as the selection filter lets it through, with the kind it looks
        // like as a part's are: a plane a face, an axis
        // an edge, the origin a point
        let f = d.filter_in_effect();
        let taken = match r.datum {
            Some(Datum::FrontPlane | Datum::TopPlane | Datum::RightPlane) => f.faces,
            Some(Datum::XAxis | Datum::YAxis | Datum::ZAxis) => f.edges,
            Some(Datum::Origin) => f.points,
            None => true,
        };
        taken.then_some(r)
    }

    /// A pick from the view or the tree while the Mate tool is open.
    /// `Some` when the tool took it.
    pub(crate) fn mate_pick(&mut self, args: &Value) -> Option<Result<(), cad_words::Text>> {
        let doc = self.active_assembly()?.id;
        self.mate_tool()?;
        let object = args.get("object").and_then(Value::as_str)?;
        let object = ObjectName::from(object);
        // a face of the view standing for its component under the selection
        // filter (Bodies, not Faces): the component whole
        let element = args.get("element").and_then(Value::as_str).filter(|e| {
            args.get("view").and_then(Value::as_bool) != Some(true)
                || self.active_assembly().is_none_or(|d| {
                    d.face_stands_for_component(
                        &object,
                        &cad_core::ids::ElementName((*e).to_owned()),
                    )
                    .is_none()
                })
        });
        // a component picked whole (the tree): Lock takes it; one of its
        // planes, axes or its origin, or the assembly's own, as a face
        let r = MateRef::from_pick(&object, element);
        // what its box takes, by its contract's set: a
        // component's face, edge or vertex (their kinds as the engine sent
        // them), one of its planes, axes or its origin, a component whole
        let d = self.active_assembly()?;
        let what = match (r.datum, element) {
            (Some(datum), _) => match datum {
                cad_core::assembly::Datum::FrontPlane
                | cad_core::assembly::Datum::TopPlane
                | cad_core::assembly::Datum::RightPlane => cad_tools::Element::Plane,
                cad_core::assembly::Datum::XAxis
                | cad_core::assembly::Datum::YAxis
                | cad_core::assembly::Datum::ZAxis => cad_tools::Element::Axis,
                cad_core::assembly::Datum::Origin => cad_tools::Element::Point,
            },
            (None, Some(e)) if !e.is_empty() => {
                d.model_element(&object, &cad_core::ids::ElementName(e.to_owned()))?
            }
            _ => cad_tools::Element::Component,
        };
        let set = cad_tools::MATE.inputs[0].set;
        let takes = set.check(&what).is_ok()
            && d.state.assembly.as_ref().is_some_and(|a| {
                a.component(&object).is_some() || (r.datum.is_some() && a.holds(&object))
            });
        if !takes {
            return None;
        }
        let t = self.mate_tool_mut()?;
        // editing, a pick takes the place of an entity
        let outcome = if t.editing.is_some() {
            t.repick(r)
        } else {
            t.pick(r)
        };
        match outcome {
            Picked::Refused(why) => {
                // in its panel too, where it still waits for a second pick
                if t.picks.len() < 2 {
                    t.error = Some(why.clone());
                }
                Some(Err(why))
            }
            _ => {
                self.mate_restart(doc);
                Some(Ok(()))
            }
        }
    }

    /// The picks changed: the mate previewed so far goes, and the new one
    /// is worked out.
    fn mate_restart(&mut self, doc: DocId) {
        let had = self
            .mate_tool_mut()
            .map(|t| {
                let had = t.session;
                t.session = false;
                if t.editing.is_none() {
                    t.mate = None;
                }
                t.busy = had;
                t.busy_since = Some(Instant::now());
                had
            })
            .unwrap_or(false);
        if had {
            // part of the tool's preview: nothing holds the app for it
            self.worker.submit_as(Task::Background, move |k| {
                let _ = block(k.transaction_abort(doc));
                match block(k.doc_tree(doc)) {
                    Ok(tree) => KernelReply::Assembly {
                        doc,
                        reply: AssemblyReply::MateReset {
                            tree: Box::new(tree),
                        },
                    },
                    Err(e) => KernelReply::Assembly {
                        doc,
                        reply: AssemblyReply::MateFailed {
                            message: crate::app_state::human_text(&e),
                            dropped: false,
                        },
                    },
                }
            });
        }
        self.mate_progress(doc);
    }

    /// Moves the tool on: asks what the picks are, then works out and
    /// builds the mate.
    /// What each side of the active assembly's mates is, asked where not
    /// known, for their rows to say: in the background,
    /// once, until its component's part changes.
    pub(crate) fn ask_mate_entities(&mut self) {
        let Some(d) = self.active() else { return };
        let doc = d.id;
        let (Some(a), Some(v)) = (d.state.assembly.as_ref(), d.assembly.as_ref()) else {
            return;
        };
        let unknown: Vec<MateRef> = a
            .mates
            .iter()
            .flat_map(|m| [&m.first, &m.second])
            .filter(|r| r.datum.is_none() && !r.element.as_str().is_empty())
            .filter(|r| !v.entities.contains_key(*r) && !v.entities_asked.contains(*r))
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        if unknown.is_empty() {
            return;
        }
        if let Some(v) = self.view_mut() {
            v.entities_asked.extend(unknown.iter().cloned());
        }
        self.worker.submit_as(Task::Background, move |k| {
            // refused: nothing recorded (none there says no mate takes the
            // element, which the Mate tool and a drag read), the sides
            // left asked and named by kind until their part changes
            let entities = described(k, doc, unknown).unwrap_or_default();
            KernelReply::Assembly {
                doc,
                reply: AssemblyReply::Entities { entities },
            }
        });
    }

    fn mate_progress(&mut self, doc: DocId) {
        let Some(d) = self.active_assembly() else {
            return;
        };
        let Some(v) = d.assembly.as_ref() else {
            return;
        };
        let Some(t) = v.mate.as_ref() else {
            return;
        };
        let unknown: Vec<MateRef> = t
            .picks
            .iter()
            .filter(|r| v.entity_of(r).is_none())
            .cloned()
            .collect();
        if !unknown.is_empty() {
            // what the picks are: the tool goes on meanwhile
            self.worker.submit_as(Task::Background, move |k| {
                match described(k, doc, unknown) {
                    Ok(entities) => KernelReply::Assembly {
                        doc,
                        reply: AssemblyReply::Entities { entities },
                    },
                    Err(e) => KernelReply::Assembly {
                        doc,
                        reply: AssemblyReply::MateFailed {
                            message: crate::app_state::human_text(&e),
                            dropped: false,
                        },
                    },
                }
            });
            return;
        }
        // an element no mate takes: let it go
        let bad: Vec<usize> = t
            .picks
            .iter()
            .enumerate()
            .filter(|(_, r)| matches!(v.entity_of(r), Some(None)))
            .map(|(i, _)| i)
            .collect();
        let editing = t.editing.is_some();
        if editing {
            // a mate edited after its part changed: what is gone shows
            // Lost in its pick box, and a pick takes its place, the other kept
            let lost = !bad.is_empty();
            if let Some(t) = self.mate_tool_mut() {
                t.lost = bad;
                if lost {
                    return;
                }
            }
        } else if let Some(&i) = bad.first() {
            if let Some(t) = self.mate_tool_mut() {
                t.picks.remove(i);
                t.error = Some(words::A_MATE_TAKES_FLAT_AND_ROUND.into());
            }
            return;
        }
        let Some(t) = self.mate_tool() else {
            return;
        };
        if t.picks.len() < 2 || editing && t.kinds.len() > 1 {
            return;
        }
        let Some((a, b)) = self.mate_entities() else {
            return;
        };
        let Some(t) = self.mate_tool_mut() else {
            return;
        };
        if editing {
            // the kinds the edited mate's entities take, its own kept;
            // picked again in place of one gone, what they take now, and
            // built with it
            let kind = t.kind;
            let repicked = std::mem::take(&mut t.repicked);
            let takes = t.choose(&a, &b).is_ok();
            if !repicked && let Some(k) = kind {
                t.kind = Some(k);
            }
            // what cannot be mated says so in the panel and builds nothing
            if repicked && takes && t.kind.is_some() {
                t.stay_put(&a, &b);
                self.mate_build(doc);
            }
            return;
        }
        if t.kind.is_some() {
            return;
        }
        if t.choose(&a, &b).is_ok() {
            self.mate_build(doc);
        }
    }

    /// Builds the mate as the tool has it: made in a transaction the
    /// first time (the preview), changed after.
    pub(crate) fn mate_build(&mut self, doc: DocId) {
        // changed since OK was asked for: it is asked for again
        if let Some(t) = self.mate_tool_mut() {
            t.accept = false;
        }
        self.mate_send(doc);
    }

    /// OK that waited for the build with the value just typed, now that it is
    /// here: kept, unless it over-defines, which the panel
    /// says; OK again keeps it as it is.
    fn mate_accept_waiting(&mut self, doc: DocId) {
        let Some(d) = self.doc_mut(doc) else { return };
        let Some(t) = d.assembly.as_mut().and_then(|v| v.mate.as_mut()) else {
            return;
        };
        if !std::mem::take(&mut t.accept) {
            return;
        }
        let made = t.mate.clone();
        let fights =
            d.state.assembly.iter().flat_map(|a| &a.mates).any(|m| {
                Some(&m.name) == made.as_ref() && matches!(m.status, MateStatus::Conflicting)
            });
        if !fights && let Err(why) = self.mate_accept(doc) {
            self.say_status(why, true);
        }
    }

    fn mate_send(&mut self, doc: DocId) {
        if self.mate_tool().is_some_and(|t| t.viewing) {
            log::error!("a build asked of a mate only looked at, not made");
            return;
        }
        let Some(t) = self.mate_tool_mut() else {
            return;
        };
        let Some(spec) = t.spec() else {
            return;
        };
        if t.busy {
            t.dirty = true;
            return;
        }
        t.busy = true;
        t.busy_since = Some(Instant::now());
        let open = t.session;
        let mate = t.mate.clone();
        let name = match &t.editing {
            Some(label) => cad_words::StepName::from(words::edit_label(&label)),
            // the engine's own, in English
            None => cad_words::StepName::plain(spec.kind.display_name()),
        };
        // its panel says Solving… while the app stays free, the tool
        // sending only the latest while one is out
        self.worker.submit_as(Task::Background, move |k| {
            let r = block(async {
                if !open {
                    k.transaction_begin(doc, name).await?;
                }
                match &mate {
                    Some(m) => k.mate_update(doc, m, &spec).await,
                    None => k.mate_create(doc, &spec).await,
                }
            });
            match r {
                Ok(r) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Mated {
                        tree: Box::new(r.tree),
                        mate: r.made.or(mate),
                    },
                },
                Err(e) => {
                    // a session open before stays (what was previewed
                    // stands until changed again or closed); one this
                    // build opened goes
                    if !open {
                        let _ = block(k.transaction_abort(doc));
                    }
                    KernelReply::Assembly {
                        doc,
                        reply: AssemblyReply::MateFailed {
                            message: crate::app_state::human_text(&e),
                            dropped: !open,
                        },
                    }
                }
            }
        });
        if let Some(t) = self.mate_tool_mut() {
            // a session is opened by this build
            t.session = true;
        }
    }

    /// OK: the mate is kept (one undo step) and the tool waits for the
    /// next two picks; editing, it closes.
    fn mate_accept(&mut self, doc: DocId) -> Result<(), cad_words::Text> {
        if self.mate_tool().is_some_and(|t| t.viewing) {
            self.mate_close(doc, false);
            return Ok(());
        }
        let lookup_vars = self
            .active()
            .map(|d| d.state.variables().to_vec())
            .unwrap_or_default();
        let t = self
            .mate_tool_mut()
            .ok_or(cad_words::Text::from(words::THE_MATE_TOOL_IS_NOT_OPEN))?;
        if t.entry.is_some() {
            let changed = t.commit_entry(&cad_core::units::Vars(&lookup_vars));
            if t.entry.is_some() {
                return Err(words::FIX_THE_VALUE_FIRST.into());
            }
            if changed {
                self.mate_build(doc);
            }
        }
        let t = self
            .mate_tool_mut()
            .ok_or(cad_words::Text::from(words::THE_MATE_TOOL_IS_NOT_OPEN))?;
        // one entity, two whose mate failed to build, a lost one to pick
        // again: OK keeps nothing, and says why, as its greyed button's
        // tooltip does
        if let Some(why) = t.ok_waits() {
            return Err(why.into());
        }
        // what was changed last waits for the build out: closed now, the mate
        // was kept without it
        if t.dirty {
            t.accept = true;
            return Ok(());
        }
        if !t.session {
            // OK with nothing picked: done mating, so a right-click ends the tool after the last;
            // nothing changed while editing: nothing to keep
            self.mate_close(doc, false);
            return Ok(());
        }
        let editing = t.editing.is_some();
        self.mate_close(doc, true);
        if !editing && let Some(v) = self.view_mut() {
            v.mate = Some(MateTool::default());
        }
        Ok(())
    }

    /// Ends the tool's session: kept (commit) or dropped (abort), and the
    /// tool closes.
    pub(crate) fn mate_close(&mut self, doc: DocId, keep: bool) {
        let open = self.mate_tool().is_some_and(|t| t.session);
        if let Some(v) = self.view_mut() {
            v.mate = None;
        }
        if !open {
            return;
        }
        // kept, it holds as any commit does; cancelled, the engine undoes
        // it with nobody waiting
        let task = if keep {
            Task::named(words::SOLVING_THE_MATES.text())
        } else {
            Task::Background
        };
        self.worker.submit_as(task, move |k| {
            let r = block(async {
                if keep {
                    k.transaction_commit(doc).await?;
                } else {
                    k.transaction_abort(doc).await?;
                }
                let tree = k.doc_tree(doc).await?;
                Ok::<_, cad_kernel::KernelError>(tree)
            });
            match r {
                Ok(tree) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::MateClosed {
                        tree: Box::new(tree),
                        kept: keep,
                    },
                },
                Err(e) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Failed {
                        what: words::MATE.into(),
                        message: crate::app_state::human_text(&e),
                    },
                }
                .into(),
            }
        });
    }

    /// The Mate tool's value field takes the keys while typed in.
    pub(crate) fn mate_key(&mut self, key: &str, ch: Option<char>) -> bool {
        let Some(doc) = self.active_assembly().map(|d| d.id) else {
            return false;
        };
        let vars = self
            .active()
            .map(|d| d.state.variables().to_vec())
            .unwrap_or_default();
        let units = self.units();
        let Some(t) = self.mate_tool_mut() else {
            return false;
        };
        // one only looked at types nothing: Enter and Esc
        // close it
        if t.viewing && !matches!(key, "enter" | "escape") {
            return false;
        }
        // a number with both picks made is how far apart they are to be,
        // whatever mate they offered first
        let number =
            ch.is_some_and(|c| crate::value_field::starts_value(c) && !matches!(c, '-' | '='));
        if number && t.types_a_distance() {
            let kind = serde_json::json!({ "kind": MateKind::Distance });
            self.run("mate.kind", kind);
        }
        let Some(t) = self.mate_tool_mut() else {
            return false;
        };
        use crate::value_field::Keyed;
        if t.entry.is_none() {
            // a digit starts typing the value (as a feature tool's does);
            // one that follows a variable is not typed over
            if let Some(c) = ch
                && t.kind.is_some_and(MateKind::has_value)
                && crate::value_field::starts_value(c)
                && c != '-'
            {
                t.typing = MateField::Value;
                if t.field(t.typing).1.is_some() {
                    t.refused = true;
                    return true;
                }
                t.entry = Some(crate::value_field::ValueField::starting(
                    c,
                    t.value_kind(),
                    units,
                ));
                return true;
            }
            return false;
        }
        match crate::value_field::field_key(&mut t.entry, key, ch) {
            // the value taken and OK, as in every other tool, once it is
            // built: the panel says so where it over-defines
            Keyed::Enter => {
                let changed = t.commit_entry(&cad_core::units::Vars(&vars));
                if t.entry.is_some() {
                    return true;
                }
                if changed {
                    self.mate_build(doc);
                }
                match self.mate_tool_mut() {
                    Some(t) if t.busy => t.accept = true,
                    _ => self.run("mate.accept", Value::Null),
                }
                true
            }
            Keyed::Tab => {
                let changed = t.commit_entry(&cad_core::units::Vars(&vars));
                // Tab goes on to the next of its limits; one refused stays open
                let next = (t.is_limited() && t.entry.is_none()).then(|| t.typing.next());
                if changed {
                    self.mate_build(doc);
                }
                if let Some(f) = next {
                    self.run("mate.type_value", serde_json::json!({ "field": f.name() }));
                }
                true
            }
            Keyed::Taken => true,
            Keyed::Not => false,
        }
    }

    /// A click anywhere confirms the value being typed (as Tab would).
    pub(crate) fn commit_mate_typing(&mut self) -> bool {
        let Some(doc) = self.active_assembly().map(|d| d.id) else {
            return false;
        };
        let vars = self
            .active()
            .map(|d| d.state.variables().to_vec())
            .unwrap_or_default();
        // a component pattern's spacing, angle or count
        if let Some(t) = self.pattern_tool_mut()
            && t.entry.is_some()
        {
            if t.commit_entry(&cad_core::units::Vars(&vars)) {
                self.pattern_build(doc);
            }
            return true;
        }
        let Some(t) = self.mate_tool_mut() else {
            return false;
        };
        if t.entry.is_none() {
            return false;
        }
        if t.commit_entry(&cad_core::units::Vars(&vars)) {
            self.mate_build(doc);
        }
        true
    }

    // ------------------------------------------------------------- dragging

    /// A press at `(x, y)`: the component under it, which a drag moves
    /// (or turns, Rotate Component); a fixed one's drag says why it stays
    /// (`assembly_drag_begin`).
    pub fn assembly_press(&self, x: f64, y: f64, w: f64, h: f64) -> Option<ObjectName> {
        // a click puts down the component going in, whatever is under it,
        // and keeps where G or R has them
        if self.assembly_placing() || self.assembly_grabbing() {
            return None;
        }
        let d = self.active_assembly()?;
        let a = d.state.assembly.as_ref()?;
        let hit = cad_render::raypick::pick_face(&d.scene, &d.camera, x, y, w, h)?;
        let name = d.scene.name_for(hit.id.slot)?;
        a.component(name).map(|c| c.name.clone())
    }

    /// Why dragging `component` moves nothing, if it does not: it is its
    /// pattern's, it is fixed (Float, to move it), or its mates hold it
    /// wholly.
    pub fn assembly_stays(&self, component: &ObjectName) -> Option<cad_words::Text> {
        let a = self.active_assembly()?.state.assembly.as_ref()?;
        let c = a.component(component)?;
        if c.pattern.is_some() {
            // fixed as its original is, which Float does not change
            return Some(grab_words::name_is_a_patterns_copy_move(&c.display_name()));
        }
        if c.fixed {
            return Some(words::display_name_is_fixed_float_it(&c.display_name()));
        }
        c.held_by_mates(a)
            .then(|| grab_words::name_is_held_by_its_mates(&c.display_name()))
    }

    /// The drag begins: the component starts following the pointer.
    pub fn assembly_drag_begin(
        &mut self,
        component: ObjectName,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    ) -> bool {
        let Some(doc) = self.active_assembly().map(|d| d.id) else {
            return false;
        };
        // a component pattern's preview holds its step open: a drag would
        // join it, and Cancel take the drag back too
        if self.pattern_tool().is_some() {
            self.say_status(crate::app_state::FINISH_FIRST, false);
            return false;
        }
        // drawn apart, it is not where the assembly has it
        if self.exploded_showing() {
            self.say_status(cad_words::ui::exploded::COLLAPSE_TO_MOVE, false);
            return false;
        }
        // what moves inside a flexible sub-assembly goes by itself, the rest
        // of it taking the whole
        let hit =
            |d: &OpenDocument| cad_render::raypick::pick_face(&d.scene, &d.camera, x, y, w, h);
        let within = self
            .active_assembly()
            .and_then(|d| {
                Some(crate::flexible::taken(
                    d,
                    &component,
                    &hit(d)?.id.element_name()?,
                ))
            })
            .unwrap_or_default();
        // a fixed one stays, and the status bar says why
        if let Some(why) = self
            .assembly_stays(&component)
            .filter(|_| within.is_empty())
        {
            self.say_status(why, false);
            return false;
        }
        // a drag moves components: not on an assembly that cannot be
        // changed here (the PDM), which the status bar says
        if let Some(why) = self.pdm_refuse_change(doc) {
            self.say_status(why, false);
            return false;
        }
        let Some(d) = self.active_assembly() else {
            return false;
        };
        let Some(start) = d
            .state
            .assembly
            .as_ref()
            .and_then(|a| a.place_within(&component, &within))
        else {
            return false;
        };
        let (o, dir) = d.camera.ray(x, y, w, h);
        let depth = hit(d)
            .map(|hit| hit.depth)
            .unwrap_or_else(|| (start.translation() - o).dot(dir));
        let grab = o + dir * depth;
        let point = start.inverse().point(grab);
        let inside = (!within.is_empty())
            .then(|| start.point(crate::flexible::middle_within(d, &component, &within)));
        let centre = d
            .scene
            .objects
            .iter()
            .find(|o| o.name == component)
            .map(|o| {
                let [lo, hi] = o.mesh.bbox;
                let mid = (DVec3::from_array(lo.map(f64::from))
                    + DVec3::from_array(hi.map(f64::from)))
                    / 2.0;
                inside.unwrap_or_else(|| start.point(mid))
            })
            .unwrap_or(grab);
        let rotate = d
            .assembly
            .as_ref()
            .is_some_and(|v| v.motion == Motion::Rotate);
        // solved here once every mate's entities are known; asked for once
        let (local, unknown) = match (d.state.assembly.as_ref(), d.assembly.as_ref()) {
            (Some(a), Some(v)) => match LocalDrag::build(a, &component, &within, v) {
                Ok(local) => (Some(local), Vec::new()),
                Err(unknown) => (None, unknown),
            },
            _ => (None, Vec::new()),
        };
        let drag = ComponentDrag {
            component: component.clone(),
            within: within.clone(),
            start,
            point,
            at: (x, y),
            centre,
            rotate,
            turns: rotate,
            in_flight: true,
            pending: None,
            began: true,
            ray: None,
            local,
            last: None,
            stopped: None,
        };
        if let Some(v) = self.view_mut() {
            v.drag = Some(drag);
        }
        self.send_move(
            doc,
            (component, within),
            DragTo::Place(start),
            MovePhase::Begin,
            rotate,
        );
        if !unknown.is_empty() {
            // what the picks are: the tool goes on meanwhile
            self.worker.submit_as(Task::Background, move |k| {
                match described(k, doc, unknown) {
                    Ok(entities) => KernelReply::Assembly {
                        doc,
                        reply: AssemblyReply::Entities { entities },
                    },
                    Err(e) => KernelReply::Assembly {
                        doc,
                        reply: AssemblyReply::Failed {
                            what: words::READING_THE_MATES.into(),
                            message: crate::app_state::human_text(&e),
                        },
                    },
                }
            });
        }
        true
    }

    pub fn assembly_drag_to(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let Some(d) = self.active_assembly() else {
            return;
        };
        let doc = d.id;
        let (o, dir) = d.camera.ray(x, y, w, h);
        let (right, up, _) = d.camera.basis();
        let Some(drag) = d.assembly.as_ref().and_then(|v| v.drag.as_ref()) else {
            return;
        };
        let target = drag.target(o, dir, (x, y), right, up);
        let moving = drag.moving();
        let turns = drag.turns;
        let busy = drag.in_flight;
        let mut solved_here = false;
        if let Some(d) = self.doc_mut(doc)
            && let Some(drag) = d.assembly.as_mut().and_then(|v| v.drag.as_mut())
        {
            drag.ray = Some((o, dir, Instant::now()));
            drag.last = Some(target);
            if let Some(local) = drag.local.as_mut() {
                // solved here, shown this frame: the kernel hears on release
                let started = Instant::now();
                local.step(&target);
                log::debug!(
                    target: "cad::latency",
                    "drag: solved in the app in {:.2} ms",
                    started.elapsed().as_secs_f64() * 1e3
                );
                solved_here = true;
            } else if busy {
                drag.pending = Some(target);
                return;
            } else {
                drag.in_flight = true;
            }
        }
        if solved_here {
            if let Some(d) = self.doc_mut(doc) {
                show_local(d);
                read_limited(d);
            }
            self.say_stops();
            return;
        }
        self.send_move(doc, moving, target, MovePhase::Update, turns);
    }

    /// Which limit the drag has come up against, in the status bar, for as long
    /// as it is there.
    fn say_stops(&mut self) {
        let Some(d) = self.active_assembly() else {
            return;
        };
        let (Some(a), Some(drag)) = (
            d.state.assembly.as_ref(),
            d.assembly.as_ref().and_then(|v| v.drag.as_ref()),
        ) else {
            return;
        };
        // of the assembly's own mates, then of those inside its flexible
        // sub-assemblies
        let stop = drag.local.as_ref().and_then(|l| {
            let own = (l.stops().into_iter())
                .find_map(|(name, end, at)| Some((name.clone(), a.mate(&name)?, end, at)));
            own.or_else(|| {
                let (j, end, at) = l.stops_inside().next()?;
                let of = &a.components.get(j.component)?.name;
                let way: Vec<&str> = (std::iter::once(of).chain(&j.path))
                    .map(|n| n.as_str())
                    .collect();
                Some((ObjectName(way.join("/")), &j.mate, end, at))
            })
        });
        let said = stop.as_ref().map(|(_, m, end, at)| {
            let (end, at) = (*end, *at);
            let q = match m.kind {
                MateKind::Angle => cad_core::units::Quantity::Angle,
                _ => cad_core::units::Quantity::Length,
            };
            let at = d.units.show(at, q);
            match end {
                cad_core::assembly::End::Least => words::mate_is_at_its_minimum(at, &m.label),
                cad_core::assembly::End::Most => words::mate_is_at_its_maximum(at, &m.label),
            }
        });
        let stop = stop.map(|(name, _, end, _)| (name, end));
        if drag.stopped == stop {
            return;
        }
        if let Some(drag) = self.view_mut().and_then(|v| v.drag.as_mut()) {
            drag.stopped = stop;
        }
        match said {
            Some(said) => self.say_status(said, false),
            None => self.status = None,
        }
    }

    pub fn assembly_drag_end(&mut self) {
        let Some(doc) = self.active_assembly().map(|d| d.id) else {
            return;
        };
        let Some(drag) = self.view_mut().and_then(|v| v.drag.take()) else {
            return;
        };
        // where it was let go goes before the end: solved here, the
        // placement it shows (the kernel solves the same equations); else
        // what the pointer last asked for
        let last = match &drag.local {
            Some(local) => drag.last.map(|_| DragTo::Place(local.at())),
            None => drag.pending,
        };
        // and where it put the rest, so the engine lands where it showed
        let others: Vec<Placed> = match (&drag.local, self.active_assembly()) {
            (Some(local), Some(d)) if drag.last.is_some() => d
                .state
                .assembly
                .as_ref()
                .map(|a| {
                    let own = (local.others(a).into_iter()).map(|(c, at)| (c, vec![], at));
                    own.chain(local.others_inside(a))
                        .map(|(component, within, placement)| Placed {
                            component,
                            within,
                            placement,
                        })
                        .collect()
                })
                .unwrap_or_default(),
            _ => vec![],
        };
        if let Some(local) = &drag.local
            && let Some(v) = self.view_mut()
        {
            v.landed = Some(local.placements.clone());
        }
        if let Some(p) = last {
            self.send_move_with(doc, drag.moving(), p, MovePhase::Update, drag.turns, others);
        }
        self.send_move(
            doc,
            drag.moving(),
            DragTo::Place(drag.start),
            MovePhase::End,
            drag.turns,
        );
    }

    pub fn assembly_dragging(&self) -> bool {
        self.active_assembly()
            .and_then(|d| d.assembly.as_ref())
            .is_some_and(|v| v.drag.is_some())
    }

    /// One step of a drag to the kernel; `turns` names its undo step
    /// Rotate Component.
    fn send_move(
        &mut self,
        doc: DocId,
        moving: (ObjectName, Vec<ObjectName>),
        to: DragTo,
        phase: MovePhase,
        turns: bool,
    ) {
        self.send_move_with(doc, moving, to, phase, turns, vec![]);
    }

    /// As [`Self::send_move`], with where the app's own solve put the others
    /// (`assembly.move`'s `others`).
    fn send_move_with(
        &mut self,
        doc: DocId,
        (component, within): (ObjectName, Vec<ObjectName>),
        to: DragTo,
        phase: MovePhase,
        turns: bool,
        others: Vec<Placed>,
    ) {
        let what = if turns {
            words::ROTATE_COMPONENT
        } else {
            words::MOVE_COMPONENT
        };
        let last = matches!(phase, MovePhase::End | MovePhase::Cancel);
        // a pull goes without a placement: the kernel finds it
        let (placement, pull) = match to {
            DragTo::Place(p) => (p, None),
            DragTo::Pull(pull) => (Placement::IDENTITY, Some(pull)),
        };
        // a step of a drag: the drag waits on none
        self.worker.submit_as(Task::Background, move |k| {
            match block(k.assembly_move_within(
                doc,
                &component,
                within,
                placement,
                Some(phase),
                pull,
                turns,
                others,
            )) {
                Ok(r) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Moved {
                        tree: Box::new(r.tree),
                        last,
                    },
                },
                Err(e) => KernelReply::Assembly {
                    doc,
                    reply: AssemblyReply::Failed {
                        what: what.into(),
                        message: crate::app_state::human_text(&e),
                    },
                },
            }
        });
    }

    /// An assembly just opened whose parts were not all found: a toast
    /// says which, and where each was looked for (as a drawing's lost
    /// part does).
    pub(crate) fn missing_parts_toast(&mut self, doc: DocId) {
        self.missing_parts_said(doc, true);
    }

    /// [`Self::missing_parts_toast`]; `wait`: while Imbrex is online, a part
    /// with a uid is asked of it first (a part whose file went to Imbrex), and the toast waits for the answer, naming only
    /// what Imbrex did not find.
    pub(crate) fn missing_parts_said(&mut self, doc: DocId, wait: bool) {
        let Some(a) = self.doc(doc).and_then(|d| d.state.assembly.as_ref()) else {
            return;
        };
        let found = &self.pdm.found;
        let online = self.pdm.online();
        let gone = |p: &cad_core::assembly::PartLink| {
            p.missing && !p.uid.as_ref().is_some_and(|u| found.files.contains_key(u))
        };
        let asked = |p: &cad_core::assembly::PartLink| {
            gone(p) && online && p.uid.as_ref().is_some_and(|u| !found.none.contains(u))
        };
        let mut waits = false;
        let mut missing: Vec<(String, Option<std::path::PathBuf>)> = Vec::new();
        for c in a.components.iter().filter(|c| gone(&c.part)) {
            waits |= asked(&c.part);
            if !missing.iter().any(|(l, _)| l == &c.part.label) {
                missing.push((c.part.label.clone(), c.part.path.clone()));
            }
        }
        // a part missing inside a sub-assembly is found from that assembly
        let mut inside: Vec<String> = Vec::new();
        for c in a.components.iter() {
            if let Some(sub) = &c.sub {
                cad_core::assembly::visit_inner(sub, &mut |i| {
                    waits |= asked(&i.part);
                    if gone(&i.part) && !inside.contains(&i.part.label) {
                        inside.push(i.part.label.clone());
                    }
                });
            }
        }
        if wait && waits {
            if !self.pdm.found.assemblies.contains(&doc) {
                self.pdm.found.assemblies.push(doc);
            }
            return;
        }
        if missing.is_empty() {
            if !inside.is_empty() {
                let title = match inside.as_slice() {
                    [one] => words::one_is_missing(&one),
                    many => words::count_parts_are_missing(&many.len()),
                };
                let detail = words::join_inside_a_sub_assembly_open(
                    &inside.join(cad_words::app::LIST_SEPARATOR.text()),
                );
                self.toast(false, title, Some(detail), None);
            }
            return;
        }
        let title = match missing.as_slice() {
            [(one, _)] => words::one_is_missing(&one),
            many => words::count_parts_are_missing(&many.len()),
        };
        // a part whose file was its copy in the Imbrex cache, any store's, is
        // named, never that folder's path, which says nothing to a reader
        let (cached, own): (Vec<_>, Vec<_>) = missing.iter().partition(|(_, path)| {
            path.as_deref()
                .is_some_and(|p| p.starts_with(&self.settings.pdm.cache))
        });
        let mut said: Vec<cad_words::Text> = vec![];
        if !cached.is_empty() {
            let names: Vec<String> = cached.iter().map(|(l, _)| l.clone()).collect();
            let listed = cad_words::few_names_text(&names);
            said.push(if online {
                words::imbrex_no_longer_has_names(names.len(), listed)
            } else {
                words::names_are_not_on_this_computer(names.len(), listed)
            });
        }
        for (label, path) in own {
            said.push(match path {
                Some(p) => words::label_was_not_at_p_nor(&label, &p.display()),
                None => words::label_has_no_file_to_look(&label),
            });
        }
        let detail = said
            .into_iter()
            .reduce(cad_words::app::reasons)
            .unwrap_or_default();
        let detail = words::detail_locate_on_its_row_finds(missing.len(), detail);
        self.toast(false, title, Some(detail), None);
    }

    // ------------------------------------------------------------- deleting

    /// Delete: the selected components (with their mates) and mates, one
    /// undo step.
    pub(crate) fn delete_assembly_items(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = self
            .active()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        let doc = d.id;
        // its own step, not in a previewed mate's
        if self.mate_previewing(doc) {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        let a = d
            .state
            .assembly
            .as_ref()
            .ok_or(cad_words::Text::from(words::OPEN_AN_ASSEMBLY_FIRST))?;
        if a.components.is_empty() && a.mates.is_empty() {
            return Err(words::NOTHING_TO_DELETE.into());
        }
        let named: Vec<ObjectName> = match args.get("objects").and_then(Value::as_array) {
            Some(list) => list
                .iter()
                .filter_map(Value::as_str)
                .map(ObjectName::from)
                .collect(),
            None => d.selection.items.iter().map(|i| i.object.clone()).collect(),
        };
        let mut names: Vec<ObjectName> = Vec::new();
        let is_pattern = |n: &ObjectName| a.patterns.iter().any(|p| &p.name == n);
        for n in named {
            if (a.component(&n).is_some() || a.mate(&n).is_some() || is_pattern(&n))
                && !names.contains(&n)
            {
                names.push(n);
            }
        }
        // a pattern's copy goes with its pattern or its seed, and a pattern
        // whose every seed goes with them; a copy alone
        // is refused, as the engine would
        let asked = names.clone();
        names.retain(|n| {
            let copy_goes = a
                .component(n)
                .and_then(|c| c.pattern.as_ref())
                .is_some_and(|x| asked.contains(&x.pattern) || asked.contains(&x.seed));
            let pattern_goes = a
                .patterns
                .iter()
                .find(|p| &p.name == n)
                .is_some_and(|p| p.seeds.iter().all(|s| asked.contains(s)));
            !copy_goes && !pattern_goes
        });
        if let Some((c, x)) = names
            .iter()
            .find_map(|n| a.component(n).and_then(|c| Some((c, c.pattern.as_ref()?))))
        {
            let by = a
                .patterns
                .iter()
                .find(|p| p.name == x.pattern)
                .map_or(x.pattern.to_string(), |p| p.label.clone());
            return Err(words::by_places_display_name_delete_by(
                &by,
                &c.display_name(),
            ));
        }
        // a mate going with its component is not deleted twice
        let comps: Vec<ObjectName> = names
            .iter()
            .filter(|n| a.component(n).is_some())
            .cloned()
            .collect();
        names.retain(|n| {
            a.mate(n).is_none_or(|m| {
                !comps.contains(&m.first.component) && !comps.contains(&m.second.component)
            })
        });
        if names.is_empty() {
            return Err(words::SELECT_COMPONENTS_OR_MATES_TO_DELETE.into());
        }
        let label = match names.as_slice() {
            [one] => words::delete_one(&d.label_of(one)),
            many => words::delete_count_items(&many.len()),
        };
        if let Some(d) = self.active_mut() {
            d.selection.clear();
            d.hover = None;
        }
        let have = self.fresh_meshes(doc);
        let mesh = self.view_mesh();
        self.worker
            .submit_as(Task::named(words::DELETING.text()), move |k| {
                let done = block(async {
                    k.transaction_begin(doc, label).await?;
                    for name in &names {
                        if let Err(e) = k.object_delete(doc, name).await {
                            let _ = k.transaction_abort(doc).await;
                            return Err(e);
                        }
                    }
                    k.transaction_commit(doc).await?;
                    let tree = k.doc_tree(doc).await?;
                    let meshes = meshes_for(k, mesh, doc, &tree, &have).await;
                    Ok((tree, meshes))
                });
                match done {
                    Ok((tree, meshes)) => KernelReply::Assembly {
                        doc,
                        reply: AssemblyReply::Changed {
                            tree: Box::new(tree),
                            made: vec![],
                            meshes,
                        },
                    },
                    Err(e) => KernelReply::Assembly {
                        doc,
                        reply: AssemblyReply::Failed {
                            what: words::DELETE.into(),
                            message: crate::app_state::human_text(&e),
                        },
                    },
                }
            });
        Ok(())
    }

    // ---------------------------------------------------------------- hints

    /// The status bar's hint in an assembly.
    pub(crate) fn assembly_hint(&self) -> Option<String> {
        let d = self.active_assembly()?;
        let v = d.assembly.as_ref()?;
        if let Some(p) = &v.placing {
            let (what, it) = match p.copying {
                // copies going in
                Some(copying) if p.of.len() > 1 => (
                    words::copying_click_where_they_go(copying).to_string(),
                    words::TAKES_THEM_OUT.text(),
                ),
                Some(copying) => (
                    words::copying_click_where_it_goes(copying).to_string(),
                    words::TAKES_IT_OUT.text(),
                ),
                None => (
                    words::INSERT_COMPONENTS_CLICK_WHERE_IT_GOES
                        .text()
                        .to_owned(),
                    words::TAKES_IT_OUT.text(),
                ),
            };
            return Some(crate::app_state::clauses([
                Some(what),
                self.key_does("selection.clear", it),
            ]));
        }
        if let Some(t) = &v.mate {
            let hint = t.hint(&|id| self.key_label(id));
            if let Some(e) = &t.error {
                return Some(cad_words::app::clauses(&hint, e.clone()).to_string());
            }
            return Some(hint);
        }
        // a component pattern's: what it waits for, else what to change
        if let Some(t) = &v.pattern {
            let title = t.title();
            let waits = t.ok_waits();
            let now = match (&t.error, &waits) {
                (Some(e), _) => e.clone(),
                (None, Some(why)) => why.clone(),
                (None, None) => words::CHANGE_THE_SPACING_OR_THE_COUNT.into(),
            };
            // how OK finishes it is the tray's [OK ↵ RMB], said once
            return Some(crate::app_state::clauses([
                Some(cad_words::app::label_value(&title, now).to_string()),
                self.key_does("selection.clear", words::CANCELS.text()),
            ]));
        }
        // Make and Dissolve Sub-assembly
        if let Some(t) = &v.sub {
            return Some(crate::app_state::clauses([
                Some(t.hint()),
                self.key_does("selection.clear", words::CANCELS.text()),
            ]));
        }
        // an exploded view's tool
        if let Some(now) = self.explode_hint() {
            return Some(crate::app_state::clauses([
                Some(now),
                self.key_does("selection.clear", words::CANCELS.text()),
            ]));
        }
        if let Some(g) = &v.grab {
            let what = if g.turns {
                words::ROTATE.text()
            } else {
                words::MOVE.text()
            };
            // each component selected that stays says why
            let parts: Vec<String> = [Some(words::what_x_y_or_z_holds(&what).to_string())]
                .into_iter()
                .chain(g.stay.iter().map(|why| Some(why.render().into_owned())))
                .chain([self.key_does("selection.clear", words::PUTS_IT_BACK.text())])
                .flatten()
                .collect();
            return Some(parts.join(cad_words::app::CLAUSE_SEPARATOR.text()));
        }
        if v.drag.is_some() {
            return Some(words::DRAGGING_THE_MATES_HOLD_IT_WHERE.text().into());
        }
        // Measure open: what it takes, over what the picks it holds would
        // say as a selection
        if d.evaluate.panel == Some(crate::evaluate::EvalPanel::Measure)
            && let Some(h) = crate::evaluate::hint(d)
        {
            return Some(h);
        }
        if crate::interference::active(d) {
            return Some(crate::interference::hint(d));
        }
        if !v.isolated.is_empty() {
            return Some(crate::app_state::clauses([
                Some(isolated_text(v.isolated.len()).render().into_owned()),
                self.isolate_out_hint().map(|h| h.render().into_owned()),
            ]));
        }
        let comps = selected_components(d);
        if let Some(first) = v.inner_picks.first() {
            let one = v.inner_picks.len() == 1;
            let what = if one {
                d.state
                    .assembly
                    .as_ref()
                    .and_then(|a| a.component(&first.component))
                    .and_then(|c| crate::assembly_edit::item_label(c, &first.item))
            } else {
                Some(words::count_selected_inside_components(&v.inner_picks.len()).to_string())
            };
            return Some(crate::app_state::clauses([
                what,
                self.key_does("assembly.hide", words::HIDES.text()),
                one.then(|| self.with_key(words::OPEN_PART.text(), "assembly.open_part")),
            ]));
        }
        let mate = d
            .selection
            .items
            .first()
            .and_then(|i| d.state.assembly.as_ref()?.mate(&i.object));
        let pattern = d.selection.items.first().and_then(|i| {
            d.state
                .assembly
                .as_ref()?
                .patterns
                .iter()
                .find(|p| p.name == i.object)
        });
        if let Some(p) = pattern {
            return Some(words::label_double_click_or_edit_pattern(&p.label).to_string());
        }
        if let Some(m) = mate {
            return Some(if matches!(m.status, MateStatus::Broken { .. }) {
                words::label_what_it_mates_is_gone(&m.label).to_string()
            } else {
                words::label_double_click_or_edit_mate(&m.label).to_string()
            });
        }
        // drawn apart, nothing moves by hand
        if self.exploded_showing() && comps.is_empty() {
            return Some(cad_words::ui::exploded::DRAG_THE_SLIDER.text().to_owned());
        }
        // keys from the keymap: a remapped one shows
        let mate = self.with_key(words::MATE.text(), "assembly.mate");
        let hides = self.key_does("assembly.hide", words::HIDES.text());
        use crate::app_state::clauses;
        Some(match comps.len() {
            0 => clauses([
                Some(
                    words::insert_brings_parts_in(
                        &self.with_key(words::INSERT_COMPONENTS.text(), "assembly.insert"),
                    )
                    .to_string(),
                ),
                Some(words::mate_puts_them_together(&mate).to_string()),
                Some(words::DRAG_A_FLOATING_COMPONENT_TO_MOVE.text().into()),
            ]),
            1 => {
                let one = d
                    .state
                    .assembly
                    .as_ref()
                    .and_then(|a| a.component(&comps[0]));
                // what it is and how it is held say what can be done with it
                let fixed = one.is_some_and(|c| c.fixed);
                let open = match one.is_some_and(|c| c.sub.is_some()) {
                    true => words::OPEN_ASSEMBLY.text(),
                    false => words::OPEN_PART.text(),
                };
                clauses([
                    Some(mate),
                    hides,
                    Some(self.with_key(open, "assembly.open_part")),
                    Some(words::DOUBLE_CLICK_A_FACE_TO_EDIT.text().into()),
                    Some(
                        match fixed {
                            true => words::FIXED_FLOAT_IT_TO_MOVE.text(),
                            false => words::DRAG_TO_MOVE_IT.text(),
                        }
                        .into(),
                    ),
                ])
            }
            n => clauses([
                Some(words::n_components(&n).to_string()),
                Some(mate),
                Some(words::FIX_OR_FLOAT.text().into()),
                hides,
                Some(words::ISOLATE.text().into()),
            ]),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LaunchOptions;
    use crate::app_state::CommandTab;
    use cad_commands::CommandHandler;
    use cad_core::assembly::{Definition, MateAlign};
    use cad_core::ids::ElementName;
    use std::collections::BTreeMap;
    use std::time::Duration;

    fn state() -> AppState {
        let mut s = AppState::new(&LaunchOptions {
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
            std::env::temp_dir().join(format!("cad-ui-assembly-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Two parts saved (Plate, Block) and a new assembly with both in.
    fn assembled(name: &str) -> (AppState, std::path::PathBuf) {
        let dir = scratch(name);
        let mut s = state();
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
        (s, dir)
    }

    fn assembly(s: &AppState) -> &cad_core::assembly::Assembly {
        s.active().unwrap().state.assembly.as_ref().unwrap()
    }

    /// A component pattern's status bar says what it waits for: its direction, then what it copies; given both,
    /// what to change. How OK finishes it is the tray's alone.
    #[test]
    fn a_component_patterns_hint_offers_ok_once_it_keeps() {
        let (mut s, _) = assembled("pattern-hint");
        run(&mut s, "selection.clear", Value::Null);
        run(&mut s, "assembly.linear_pattern", Value::Null);
        let keeps = words::CHANGE_THE_SPACING_OR_THE_COUNT.text();
        let hint = s.assembly_hint().expect("a hint");
        assert!(
            hint.contains(cad_words::ui::assembly_edit::PICK_A_DIRECTION.text())
                && !hint.contains(keeps),
            "{hint}"
        );
        let first = assembly(&s).components[0].name.clone();
        fn tool(s: &mut AppState) -> &mut crate::assembly_edit::PatternTool {
            let d = s.active_mut().unwrap();
            d.assembly.as_mut().unwrap().pattern.as_mut().unwrap()
        }
        tool(&mut s).along = Some(cad_core::assembly::MateRef {
            component: first.clone(),
            element: ElementName(String::new()),
            datum: Some(cad_core::assembly::Datum::XAxis),
        });
        let hint = s.assembly_hint().expect("a hint");
        assert!(
            hint.contains(cad_words::ui::assembly_edit::PICK_THE_COMPONENTS_TO_COPY.text())
                && !hint.contains(keeps),
            "{hint}"
        );
        tool(&mut s).seeds = vec![first];
        let hint = s.assembly_hint().expect("a hint");
        assert!(
            hint.contains(keeps) && !hint.contains(crate::command_bar::OK_KEYS.text()),
            "{hint}"
        );
    }

    /// A component pattern skips a copy by its place: a
    /// copy clicked into Instances to Skip goes, its row's × makes it again,
    /// OK keeps what is skipped, a copy's Skip Instance leaves out another in
    /// one undo step, and skipping every copy is refused.
    #[test]
    fn a_component_pattern_skips_a_copy_by_its_place() {
        use cad_core::assembly::{Datum, MateRef};
        let (mut s, _) = assembled("pattern-skip");
        let first = assembly(&s).components[0].name.clone();
        let own = assembly(&s).name.clone();
        fn tool(s: &mut AppState) -> &mut crate::assembly_edit::PatternTool {
            let d = s.active_mut().unwrap();
            d.assembly.as_mut().unwrap().pattern.as_mut().unwrap()
        }
        let copies = |s: &AppState| -> Vec<u32> {
            let mut i: Vec<u32> = assembly(s)
                .components
                .iter()
                .filter_map(|c| c.pattern.as_ref().map(|x| x.index))
                .collect();
            i.sort_unstable();
            i
        };
        let copy = |s: &AppState, index: u32| -> String {
            assembly(s)
                .components
                .iter()
                .find(|c| c.pattern.as_ref().is_some_and(|x| x.index == index))
                .map(|c| c.name.to_string())
                .unwrap()
        };
        run(&mut s, "selection.clear", Value::Null);
        run(&mut s, "assembly.linear_pattern", Value::Null);
        let t = tool(&mut s);
        t.along = Some(MateRef::datum(own.as_str(), Datum::XAxis));
        t.seeds = vec![first];
        t.count = 4;
        let doc = s.active().unwrap().id;
        s.pattern_build(doc);
        settle(&mut s);
        assert_eq!(copies(&s), [1, 2, 3]);
        // the second copy clicked into Instances to Skip
        run(&mut s, "pattern.box", json!({ "index": 2 }));
        let second = copy(&s, 2);
        run(&mut s, "selection.set", json!({ "object": second }));
        settle(&mut s);
        assert_eq!(tool(&mut s).skipped(), [2]);
        assert_eq!(copies(&s), [1, 3]);
        // its × makes it again
        run(&mut s, "pattern.unpick", json!({ "box": 2, "index": 0 }));
        settle(&mut s);
        assert!(tool(&mut s).skipped().is_empty());
        assert_eq!(copies(&s), [1, 2, 3]);
        // skipped again, and kept
        let second = copy(&s, 2);
        run(&mut s, "selection.set", json!({ "object": second }));
        settle(&mut s);
        run(&mut s, "pattern.accept", Value::Null);
        settle(&mut s);
        assert!(s.pattern_tool().is_none());
        assert_eq!(assembly(&s).patterns[0].skip, [2]);
        assert_eq!(copies(&s), [1, 3]);
        // a copy's menu offers Skip Instance, which leaves it out
        let third = copy(&s, 3);
        let menu =
            crate::menus::assembly_row(s.active().unwrap(), &ObjectName::from(third.as_str()));
        assert!(
            menu.iter()
                .any(|e| matches!(e, crate::menus::MenuEntry::Item(i)
                if i.command.as_ref().is_some_and(|(c, _)| *c == "assembly.skip_instance"))),
            "{menu:?}"
        );
        run(
            &mut s,
            "assembly.skip_instance",
            json!({ "component": third }),
        );
        settle(&mut s);
        assert_eq!(assembly(&s).patterns[0].skip, [2, 3]);
        assert_eq!(copies(&s), [1]);
        // the last copy cannot go too
        let last = copy(&s, 1);
        run(
            &mut s,
            "assembly.skip_instance",
            json!({ "component": last }),
        );
        settle(&mut s);
        assert_eq!(assembly(&s).patterns[0].skip, [2, 3]);
        assert_eq!(copies(&s), [1]);
        // one undo step
        run(&mut s, "edit.undo", Value::Null);
        settle(&mut s);
        assert_eq!(assembly(&s).patterns[0].skip, [2]);
        assert_eq!(copies(&s), [1, 3]);
    }

    /// The component pattern reads its boxes from its contract: the direction box takes the assembly's X axis by
    /// its set and leaves its origin, which no pattern goes along; the
    /// panel's boxes are the contract's, in order.
    #[test]
    fn a_component_patterns_direction_box_takes_what_its_contract_does() {
        let (mut s, _) = assembled("pattern-contract");
        let own = assembly(&s).name.to_string();
        run(&mut s, "selection.clear", Value::Null);
        run(&mut s, "assembly.linear_pattern", Value::Null);
        let along = |s: &AppState| s.pattern_tool().unwrap().along.clone();
        // the origin is no direction: refused, saying what is
        let set = s.commands.get("selection.set").unwrap().id;
        let origin = json!({ "object": own, "element": "@origin" });
        let why = s.execute(set, origin).unwrap_err();
        assert_eq!(why.english(), "Select one of the Origin's axes");
        settle(&mut s);
        assert_eq!(along(&s), None);
        pick(&mut s, &own, "@x_axis");
        assert_eq!(
            along(&s).and_then(|r| r.datum),
            Some(cad_core::assembly::Datum::XAxis)
        );
        let t = s.pattern_tool().unwrap();
        assert_eq!(t.active, 1, "on to what it copies");
        let labels: Vec<&str> = t
            .contract()
            .inputs
            .iter()
            .map(|i| i.label.english())
            .collect();
        assert_eq!(
            labels,
            [
                "Direction 1",
                "Components to copy",
                "Instances to skip",
                "Direction 2"
            ]
        );
    }

    fn pick(s: &mut AppState, object: &str, element: &str) {
        run(
            s,
            "selection.set",
            json!({ "object": object, "element": element }),
        );
    }

    /// A part never saved is not refused: its Save As
    /// opens, and once it has its file it goes in.
    /// On an engine that publishes, a part inserted
    /// stays in its own engine with its id, its tab and its undo history,
    /// and its result goes to the assembly's engine; an edit sends it again;
    /// its tab closing ends that.
    #[test]
    fn a_part_stays_in_its_own_engine_and_its_result_goes_over() {
        let dir = scratch("published");
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        settle(&mut s);
        let plate = s.documents[0].id;
        run(&mut s, "file.save", json!({"path": dir.join("Plate.vola")}));
        run(&mut s, "file.new_assembly", json!({}));
        let asm = s.active().unwrap().id;
        assert_ne!(
            crate::engines::engine_of(plate),
            crate::engines::engine_of(asm),
            "each in an engine of its own"
        );
        run(&mut s, "assembly.insert", json!({"part": 0}));
        assert_eq!(s.documents[0].id, plate, "the part did not move");
        assert_eq!(assembly(&s).components.len(), 1);
        let path = s.documents[0].state.path.clone();
        let uid = s.documents[0].state.uid.clone();
        let held = |s: &AppState| {
            let client = s
                .worker
                .pool
                .as_ref()
                .unwrap()
                .client(crate::engines::engine_of(asm));
            let reply: cad_protocol::assembly::PartHeldResult = block(client.unwrap().call_typed(
                cad_protocol::assembly::PART_HELD,
                cad_protocol::assembly::PartHeldParams {
                    doc: asm,
                    path: path.clone(),
                    uid: uid.clone(),
                    configuration: None,
                    of: None,
                },
            ))
            .unwrap();
            reply.versions
        };
        let first = held(&s);
        assert_eq!(first.len(), 1, "the assembly holds the part's result");

        // an edit in the part's tab: its new version goes over
        run(&mut s, "file.new", json!({}));
        s.active_document = Some(0);
        s.documents[0].state.undo.push("An edit".into());
        s.assemblies_part_changed(plate);
        settle(&mut s);
        assert_eq!(held(&s).len(), 1);

        // closed: the assembly no longer holds it as the part's own
        run(&mut s, "file.close", json!({"doc": plate.0, "force": true}));
        settle(&mut s);
        assert!(held(&s).is_empty(), "back to its file");
        assert_eq!(assembly(&s).components.len(), 1, "the component stays");
    }

    #[test]
    fn an_unsaved_part_is_saved_then_inserted() {
        let dir = scratch("insert-unsaved");
        let mut s = state();
        // the window's panels, as the app has them
        s.files.native = true;
        let part = s.active().unwrap().id;
        run(&mut s, "file.new_assembly", Value::Null);
        let asm = s.active().unwrap().id;
        run(&mut s, "assembly.insert", json!({ "part": 0 }));
        assert!(
            matches!(
                s.files.dialogs.last(),
                Some(crate::files::FileDialog::SaveAs { .. })
            ),
            "its Save As: {:?}",
            s.files.dialogs
        );
        assert_eq!(s.files.insert_after.get(&part), Some(&asm));
        // the Save As answered: saved, then in
        s.files.dialogs.clear();
        run(
            &mut s,
            "file.save_as",
            json!({ "path": dir.join("Part1.vola"), "doc": part.0 }),
        );
        settle(&mut s);
        assert!(s.files.insert_after.is_empty());
        let a = s
            .documents
            .iter()
            .find(|d| d.id == asm)
            .and_then(|d| d.state.assembly.as_ref())
            .unwrap();
        assert_eq!(a.components.len(), 1);
    }

    #[test]
    fn insert_shares_one_mesh_a_part_and_the_first_is_fixed() {
        let (mut s, _) = assembled("insert");
        let a = assembly(&s);
        assert_eq!(a.components.len(), 2);
        assert!(a.components[0].fixed && !a.components[1].fixed);
        assert_eq!(s.command_tab, CommandTab::Assembly);
        // the second instance of the plate shares its mesh
        run(&mut s, "assembly.insert", json!({ "part": 0 }));
        let d = s.active_mut().unwrap();
        sync_scene(d);
        let v = d.assembly.as_ref().unwrap();
        assert_eq!(v.meshes.len(), 2, "two parts, two meshes");
        let a = d.state.assembly.as_ref().unwrap();
        assert_eq!(a.components[2].display_name(), "Plate<2>");
        let shared: Vec<_> = d
            .scene
            .objects
            .iter()
            .filter_map(|o| o.shared.clone())
            .collect();
        assert_eq!(shared.len(), 3);
        assert_eq!(shared[0], shared[2], "Plate<1> and Plate<2> draw one mesh");
    }

    /// A component told to show another configuration of its
    /// part was drawn plain until that one's shapes came.
    #[test]
    fn the_picture_stays_whole_until_another_configurations_shapes_come() {
        let (mut s, _) = assembled("configuration-waits");
        let d = s.active_mut().unwrap();
        sync_scene(d);
        let look = cad_render::looks::LookParams {
            color: [1.0, 0.0, 0.0],
            metallic: 0.0,
            roughness: 0.5,
            clear: 0.0,
            coat: 0.0,
            grain: None,
        };
        let c = d.state.assembly.as_ref().unwrap().components[0].clone();
        d.scene.get_mut(&c.name).unwrap().group_looks = vec![Some(look)];
        let was = d.scene.get(&c.name).unwrap().shared.clone();
        // the tree is here, its meshes are not
        let frame = |d: &mut OpenDocument| {
            crate::part_state::sync_scene(d);
            sync_scene(d);
        };
        let a = d.state.assembly.as_mut().unwrap();
        a.components[0].part.configuration = Some(cad_core::ids::ConfigurationId(99));
        a.components[1].visible = false;
        let (key, other) = (
            crate::assembly_edit::mesh_key(&a.components[0]),
            a.components[1].name.clone(),
        );
        d.assembly.as_mut().unwrap().meshes_coming = true;
        frame(d);
        let o = d.scene.get(&c.name).unwrap();
        assert_eq!(o.group_looks, vec![Some(look)], "its finish stays");
        assert_eq!(o.shared, was, "and its shape");
        assert!(d.scene.get(&other).unwrap().visible, "all in one go");
        // they come
        let v = d.assembly.as_mut().unwrap();
        let mesh = v.meshes[&crate::assembly_edit::mesh_key(&c)].clone();
        v.meshes_coming = false;
        v.set_mesh(key.clone(), mesh);
        frame(d);
        let o = d.scene.get(&c.name).unwrap();
        assert_eq!(o.shared.as_ref().map(|(k, _)| k), Some(&key));
        assert!(!d.scene.get(&other).unwrap().visible);
    }

    #[test]
    fn the_mate_tool_waits_then_previews_and_ok_keeps_one_step() {
        let (mut s, _) = assembled("mate");
        run(&mut s, "assembly.mate", Value::Null);
        assert!(s.mate_tool().is_some());
        assert!(s.hint().contains("select a face"), "{}", s.hint());
        // a tree row's right-click is no pick and opens no menu: the tool's picks are its own
        s.open_tree_menu(ObjectName::from("Plate"), (100.0, 200.0));
        assert!(s.mate_tool().unwrap().picks.is_empty() && s.menu.is_none());
        pick(&mut s, "Plate", "Face6");
        pick(&mut s, "Block", "Face6");
        let t = s.mate_tool().unwrap();
        assert_eq!(t.kind, Some(MateKind::Coincident));
        assert_eq!(t.align, MateAlign::Aligned);
        assert!(t.session, "previewed in a transaction");
        // previewed: the block's top flush with the plate's
        let block = &assembly(&s).components[1];
        let top = block.placement.point(DVec3::new(0.0, 0.0, 20.0)).z;
        assert!((top - 10.0).abs() < 1e-5, "{top}");
        assert!(
            crate::assembly_edit::preview_status(assembly(&s), s.mate_tool().unwrap()).is_none(),
            "a mate that holds says nothing"
        );
        run(&mut s, "mate.align", Value::Null);
        assert_eq!(s.mate_tool().unwrap().align, MateAlign::AntiAligned);
        // a right-click in the view is OK, as Enter (decision 2), and
        // opens no menu
        let (w, h) = (1600.0, 900.0);
        let spot = (0..16)
            .flat_map(|i| (0..9).map(move |j| (i as f64 * 100.0 + 50.0, j as f64 * 100.0 + 50.0)))
            .find(|&(x, y)| s.model_pick(x, y, w, h).is_some());
        let (x, y) = spot.expect("a component under the pointer");
        s.view_right_click(x, y, w, h, (0.0, 0.0));
        settle(&mut s);
        assert!(s.menu.is_none());
        let a = assembly(&s);
        assert_eq!(a.mates.len(), 1);
        assert_eq!(a.mates[0].align, MateAlign::AntiAligned);
        assert_eq!(s.active().unwrap().state.undo[0], "Coincident");
        // the tool waits for the next pair
        let t = s.mate_tool().unwrap();
        assert!(t.picks.is_empty() && !t.session);
        // OK with nothing picked: done mating
        s.view_right_click(x, y, w, h, (0.0, 0.0));
        assert!(s.mate_tool().is_none());
        assert_eq!(assembly(&s).mates.len(), 1);
    }

    /// The assembly's planes and a component's, picked
    /// from their tree rows, mate as faces do: a plane picked before Mate
    /// goes in, the tree lists the assembly's at the top and a component's
    /// under it, and P draws them all.
    #[test]
    fn planes_mate_from_the_tree_the_assembly_s_own_too() {
        use cad_core::assembly::Datum;
        let (mut s, _) = assembled("datums");
        let own = assembly(&s).name.to_string();
        let rows = crate::assembly_panels::rows(&s);
        assert_eq!(rows[0].label, "Front Plane", "the assembly's own first");
        assert!(
            !rows.iter().any(|r| r.label == "X Axis"),
            "under the origin, closed"
        );
        run(&mut s, "tree.toggle", json!({ "object": "Block" }));
        let rows = crate::assembly_panels::rows(&s);
        let block_at = rows.iter().position(|r| r.label == "Block<1>").unwrap();
        assert_eq!(rows[block_at + 1].label, "Front Plane");
        assert_eq!(rows[block_at + 1].depth, 1);
        // picked before Mate: the tool starts with it
        run(
            &mut s,
            "assembly.pick_datum",
            json!({ "component": own, "datum": "front_plane" }),
        );
        assert_eq!(
            s.active().unwrap().assembly.as_ref().unwrap().datum_picks,
            vec![MateRef::datum(own.as_str(), Datum::FrontPlane)]
        );
        run(&mut s, "assembly.mate", Value::Null);
        assert_eq!(s.mate_tool().unwrap().picks.len(), 1);
        run(
            &mut s,
            "assembly.pick_datum",
            json!({ "component": "Block", "datum": "front_plane" }),
        );
        let t = s.mate_tool().unwrap();
        assert_eq!(t.kind, Some(MateKind::Coincident));
        assert!(t.session);
        assert!(
            crate::assembly_datums::placed(s.active().unwrap(), 1.0).len() >= 2,
            "both drawn while picked"
        );
        run(&mut s, "mate.accept", Value::Null);
        let a = assembly(&s);
        assert_eq!(a.mates.len(), 1);
        assert_eq!(a.mates[0].first.datum, Some(Datum::FrontPlane));
        let block = &a.components[1];
        assert!(
            block.placement.translation().y.abs() < 1e-5,
            "on the assembly's Front Plane"
        );
        let rows = crate::assembly_panels::rows(&s);
        assert!(
            rows.iter()
                .any(|r| r.label.starts_with("Coincident1 (Assembly1,Block<1>)")),
            "{:?}",
            rows.iter().map(|r| &r.label).collect::<Vec<_>>()
        );
        // P: every component's planes and the assembly's, beside the
        // assembly's own axes, always shown
        run(&mut s, "mate.cancel", Value::Null);
        run(&mut s, "assembly.toggle_planes", Value::Null);
        assert_eq!(
            crate::assembly_datums::placed(s.active().unwrap(), 1.0).len(),
            12
        );
    }

    /// A component opened lists the mates that take it first under it, in a
    /// folder of its own closed until opened, "Mates in Assembly1";
    /// with none, no folder; every mate stays in the Mates folder.
    #[test]
    fn a_component_lists_its_mates_under_it() {
        use crate::assembly_panels::{RowKind, rows};
        let (mut s, _) = assembled("its-mates");
        run(&mut s, "tree.toggle", json!({ "object": "Block" }));
        let at = |rows: &[crate::assembly_panels::Row]| {
            rows.iter().position(|r| r.label == "Block<1>").unwrap()
        };
        let r = rows(&s);
        assert_eq!(r[at(&r) + 1].label, "Front Plane", "no mates, no folder");

        run(&mut s, "assembly.mate", Value::Null);
        pick(&mut s, "Plate", "Face6");
        pick(&mut s, "Block", "Face6");
        run(&mut s, "mate.accept", Value::Null);
        let r = rows(&s);
        let folder = &r[at(&r) + 1];
        assert_eq!(folder.label, "Mates in Assembly1");
        assert_eq!(folder.kind, RowKind::Folder);
        assert_eq!(
            (folder.depth, folder.closed, folder.note.as_deref()),
            (1, true, Some("1"))
        );
        assert_eq!(
            r[at(&r) + 2].label,
            "Front Plane",
            "closed: nothing in it shows"
        );

        let key = folder.object.clone().unwrap();
        run(&mut s, "tree.toggle", json!({ "object": key.as_str() }));
        let r = rows(&s);
        let mate = &r[at(&r) + 2];
        assert_eq!((mate.kind.clone(), mate.depth), (RowKind::Mate, 2));
        assert_eq!(mate.object, Some(assembly(&s).mates[0].name.clone()));
        assert_eq!(
            r.iter().filter(|x| x.object == mate.object).count(),
            2,
            "and in the Mates folder"
        );
        // the Plate, closed, shows none of it
        let plate = r.iter().find(|x| x.label == "Plate<1>").unwrap();
        assert!(plate.closed);
    }

    /// Rotate Component on the
    /// floating block puts the rings on it; 90 typed and Enter turn it a
    /// quarter about its own Z through its middle (one undo step); Esc
    /// ends the tool.
    #[test]
    fn rotate_component_takes_a_typed_angle() {
        let (mut s, _) = assembled("rotate-typed");
        run(&mut s, "selection.set", json!({ "object": "Block" }));
        run(&mut s, "assembly.rotate_component", Value::Null);
        let d = s.active().unwrap();
        let (g, c) = component_gizmo(d).expect("the rings on the block");
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].as_str(), "Block");
        assert_eq!(g.rings, [true; 3]);
        let before = assembly(&s).components[1].placement;
        for ch in "90".chars() {
            assert!(s.transform_key("", Some(ch)));
        }
        assert!(s.transform_key("enter", None));
        settle(&mut s);
        let after = assembly(&s).components[1].placement;
        let x = after.vector(DVec3::X);
        assert!((x - before.vector(DVec3::Y)).length() < 1e-6, "{x}");
        assert!(
            (after.point(DVec3::ZERO) - before.point(DVec3::ZERO)).length() > 1.0,
            "turned about its middle, not its origin"
        );
        assert_eq!(s.active().unwrap().state.undo[0], "Rotate Component");
        assert!(s.transform_key("escape", None));
        assert!(component_gizmo(s.active().unwrap()).is_none());
    }

    #[test]
    fn a_distance_typed_and_closing_drops_what_was_previewed() {
        let (mut s, _) = assembled("distance");
        run(&mut s, "assembly.mate", Value::Null);
        pick(&mut s, "Plate", "Face6");
        pick(&mut s, "Block", "Face6");
        run(&mut s, "mate.kind", json!({ "kind": "distance" }));
        assert_eq!(s.mate_tool().unwrap().value, 10.0, "how far apart they are");
        for c in "25".chars() {
            s.mate_key("", Some(c));
        }
        s.mate_key("tab", None);
        settle(&mut s);
        let block = &assembly(&s).components[1];
        let top = block.placement.point(DVec3::new(0.0, 0.0, 20.0)).z;
        assert!((top - 35.0).abs() < 1e-5, "{top}");
        // Close: nothing kept, the block back where it was
        run(&mut s, "mate.cancel", Value::Null);
        assert!(assembly(&s).mates.is_empty());
        let block = &assembly(&s).components[1];
        assert!(block.placement.translation().z.abs() < 1e-9);
    }

    /// A number typed over two picks makes them a
    /// Distance, and Enter keeps it with that number, the solve its first digit
    /// started still out.
    #[test]
    fn a_number_and_enter_keep_a_distance_with_it() {
        let (mut s, _) = assembled("typed-ok");
        run(&mut s, "assembly.mate", Value::Null);
        pick(&mut s, "Plate", "Face6");
        pick(&mut s, "Block", "Face6");
        for c in "25".chars() {
            assert!(s.mate_key("", Some(c)));
        }
        assert!(s.mate_key("enter", None));
        settle(&mut s);
        let mates = &assembly(&s).mates;
        assert_eq!(mates.len(), 1, "kept");
        assert_eq!(
            (mates[0].kind, mates[0].value),
            (MateKind::Distance, Some(25.0))
        );
        let block = &assembly(&s).components[1];
        let top = block.placement.point(DVec3::new(0.0, 0.0, 20.0)).z;
        assert!((top - 35.0).abs() < 1e-5, "{top}");
        assert!(
            s.mate_tool().is_some_and(|t| t.picks.is_empty()),
            "on to the next"
        );
    }

    #[test]
    fn the_mate_panel_says_when_the_previewed_mate_over_defines() {
        // Before OK, not only after in the tree
        let (mut s, _) = assembled("over");
        run(&mut s, "assembly.mate", Value::Null);
        pick(&mut s, "Plate", "Face6");
        pick(&mut s, "Block", "Face6");
        run(&mut s, "mate.accept", Value::Null);
        pick(&mut s, "Plate", "Face6");
        pick(&mut s, "Block", "Face6");
        run(&mut s, "mate.kind", json!({ "kind": "distance" }));
        for c in "5".chars() {
            s.mate_key("", Some(c));
        }
        s.mate_key("enter", None);
        settle(&mut s);
        let said = crate::assembly_edit::preview_status(assembly(&s), s.mate_tool().unwrap());
        let (text, error) = said.expect("the panel says so");
        assert!(error && text.contains("Over-defines"), "{text}");
        run(&mut s, "mate.cancel", Value::Null);
    }

    /// ⌘A selects every component shown, which H, Isolate
    /// and X (or Delete) then take; a hidden one is not taken. In the Mate
    /// tool it is refused, the tool's picks its own.
    #[test]
    fn cmd_a_selects_every_component_shown() {
        let (mut s, _) = assembled("select-all");
        let selected = |s: &AppState| -> Vec<String> {
            s.active()
                .unwrap()
                .selection
                .items
                .iter()
                .map(|i| i.object.to_string())
                .collect()
        };
        assert_eq!(s.key_command("cmd-a").as_deref(), Some("selection.all"));
        run(&mut s, "selection.all", Value::Null);
        assert_eq!(selected(&s), ["Plate", "Block"]);
        run(&mut s, "assembly.isolate", Value::Null);
        run(&mut s, "assembly.exit_isolate", Value::Null);
        run(&mut s, "selection.set", json!({ "object": "Block" }));
        run(&mut s, "assembly.hide", Value::Null);
        run(&mut s, "selection.all", Value::Null);
        assert_eq!(selected(&s), ["Plate"], "the hidden one stays out");
        assert_eq!(s.key_command("backspace").as_deref(), Some("edit.delete"));
        run(&mut s, "edit.delete", Value::Null);
        assert_eq!(assembly(&s).components.len(), 1);
        assert_eq!(assembly(&s).components[0].name.as_str(), "Block");
        run(&mut s, "edit.undo", Value::Null);
        run(&mut s, "assembly.mate", Value::Null);
        let all = s.commands.get("selection.all").unwrap().id;
        assert_eq!(
            s.execute(all, Value::Null),
            Err(crate::app_state::FINISH_FIRST.into())
        );
        run(&mut s, "mate.cancel", Value::Null);
    }

    #[test]
    fn fix_float_hide_isolate_delete() {
        let (mut s, _) = assembled("fix");
        run(&mut s, "selection.set", json!({ "object": "Block" }));
        run(&mut s, "assembly.fix", Value::Null);
        assert!(assembly(&s).components[1].fixed);
        assert_eq!(assembly(&s).definition, Definition::Fully);
        run(&mut s, "assembly.float", Value::Null);
        assert!(!assembly(&s).components[1].fixed);
        run(&mut s, "assembly.hide", Value::Null);
        assert!(!assembly(&s).components[1].visible);
        run(&mut s, "selection.set", json!({ "object": "Block" }));
        run(&mut s, "assembly.hide", Value::Null);
        assert!(
            assembly(&s).components[1].visible,
            "H on a hidden one shows it"
        );
        run(&mut s, "assembly.isolate", Value::Null);
        let d = s.active().unwrap();
        let v = d.assembly.as_ref().unwrap();
        assert!(v.shows(assembly(&s), &"Block".into()));
        assert!(!v.shows(assembly(&s), &"Plate".into()));
        // one inserted while isolated is selected and shows with them
        run(&mut s, "assembly.insert", json!({ "part": 0 }));
        let a = assembly(&s);
        let new = a.components.last().unwrap().name.clone();
        let d = s.active().unwrap();
        assert!(d.assembly.as_ref().unwrap().shows(a, &new));
        assert_eq!(d.selection.items[0].object, new);
        run(&mut s, "edit.undo", Value::Null);
        run(&mut s, "assembly.exit_isolate", Value::Null);
        run(&mut s, "selection.set", json!({ "object": "Block" }));
        run(&mut s, "edit.delete", Value::Null);
        assert_eq!(assembly(&s).components.len(), 1);
        run(&mut s, "edit.undo", Value::Null);
        assert_eq!(assembly(&s).components.len(), 2);
    }

    #[test]
    fn components_and_mates_rename_in_their_rows_and_light_on_hover() {
        let (mut s, _) = assembled("rename");
        run(&mut s, "assembly.mate", Value::Null);
        pick(&mut s, "Plate", "Face6");
        pick(&mut s, "Block", "Face6");
        run(&mut s, "mate.accept", Value::Null);
        run(&mut s, "mate.cancel", Value::Null);
        let type_in = |s: &mut AppState, text: &str| {
            for ch in text.chars() {
                assert!(s.text_input_chord(&ch.to_string(), Some(ch), &ch.to_string()));
            }
            assert!(s.text_input_chord("enter", None, "enter"));
            settle(s);
        };
        // F2 on the selected component: its name, not its instance
        run(&mut s, "selection.set", json!({ "object": "Block" }));
        run(&mut s, "assembly.rename", Value::Null);
        let typing = s.active().unwrap().pane.typing.as_ref().unwrap();
        assert_eq!(typing.selected_text(), Some("Block"));
        type_in(&mut s, "Base");
        let a = assembly(&s);
        assert_eq!(a.components[1].display_name(), "Base<1>");
        // a mate from its menu's Rename
        let mate = a.mates[0].name.clone();
        let menu = crate::menus::assembly_row(s.active().unwrap(), &mate);
        assert!(crate::menus::labels(&menu).contains(&"Rename".to_owned()));
        run(
            &mut s,
            "assembly.rename",
            json!({ "object": mate.as_str() }),
        );
        type_in(&mut s, "Flush");
        let a = assembly(&s);
        assert_eq!(a.mates[0].label, "Flush");
        let rows = crate::assembly_panels::rows(&s);
        assert!(
            rows.iter().any(|r| r.label == "Flush (Plate<1>,Base<1>)"),
            "{rows:?}"
        );
        // a row pointed at lights what it is in the view
        assert!(s.set_hover(Some("Block".into())));
        let d = s.active_mut().unwrap();
        sync_scene(d);
        let lit = |d: &OpenDocument, n: &str| {
            d.scene
                .objects
                .iter()
                .find(|o| o.name.as_str() == n)
                .map(|o| o.highlight)
        };
        use cad_render::scene::Highlight;
        assert_eq!(lit(d, "Block"), Some(Highlight::Preselected));
        assert_eq!(lit(d, "Plate"), Some(Highlight::None));
        assert!(s.leave_hover(&"Block".into()));
    }

    #[test]
    fn a_missing_part_is_located_from_its_row() {
        // As a drawing's model's
        let (mut s, dir) = assembled("locate");
        run(&mut s, "assembly.insert", json!({ "part": 1 }));
        let asm = dir.join("Asm.vola");
        run(&mut s, "file.save", json!({ "path": asm }));
        while let Some(d) = s.documents.first() {
            let doc = d.id.0;
            run(&mut s, "file.close", json!({ "doc": doc }));
        }
        let moved = dir.join("Moved.vola");
        std::fs::rename(dir.join("Block.vola"), &moved).unwrap();
        run(&mut s, "file.open", json!({ "path": asm }));
        let missing = |s: &AppState| {
            assembly(s)
                .components
                .iter()
                .filter(|c| c.part.missing)
                .count()
        };
        assert_eq!(missing(&s), 2, "both blocks");
        let rows = crate::assembly_panels::rows(&s);
        assert!(rows.iter().any(|r| r.missing && !r.error));
        let menu = crate::menus::assembly_row(s.active().unwrap(), &"Block".into());
        assert!(
            crate::menus::labels(&menu).contains(&"Locate…".to_owned()),
            "{:?}",
            crate::menus::labels(&menu)
        );
        run(
            &mut s,
            "assembly.locate_part",
            json!({ "component": "Block", "path": moved }),
        );
        assert_eq!(missing(&s), 0, "every component of the part found");
        let spec = s.commands.get("assembly.locate_part").unwrap().id;
        let err = s
            .execute(spec, json!({ "component": "Block" }))
            .unwrap_err();
        assert!(err.contains("not missing"), "{err}");
    }

    #[test]
    fn a_drag_moves_a_floating_component_within_its_mates() {
        let (mut s, _) = assembled("drag");
        run(&mut s, "assembly.mate", Value::Null);
        pick(&mut s, "Plate", "Face6");
        pick(&mut s, "Block", "Face6");
        run(&mut s, "mate.accept", Value::Null);
        run(&mut s, "mate.cancel", Value::Null);
        let before = assembly(&s).components[1].placement;
        // straight onto its own placement, then 30 along x and 40 up
        let d = s.active().unwrap();
        let start = before.translation();
        let camera = d.camera;
        let (w, h) = (1200.0, 800.0);
        let (x, y) = camera
            .project(start + DVec3::new(20.0, 15.0, 20.0), w, h)
            .unwrap();
        assert_eq!(s.assembly_press(x, y, w, h), Some("Block".into()));
        assert!(s.assembly_drag_begin("Block".into(), x, y, w, h));
        // the mates' entities come once; then the drag is solved here
        settle(&mut s);
        assert!(
            s.active_assembly()
                .and_then(|d| d.assembly.as_ref())
                .and_then(|v| v.drag.as_ref())
                .is_some_and(|g| g.local.is_some()),
            "solved in the app"
        );
        let (x2, y2) = camera
            .project(start + DVec3::new(50.0, 15.0, 60.0), w, h)
            .unwrap();
        s.assembly_drag_to(x2, y2, w, h);
        // shown at once, no reply waited for (it followed
        // in slow motion, a kernel round trip a move); what was grabbed is
        // under the pointer, on its ray, the block still on the plate
        let point = s
            .active_assembly()
            .and_then(|d| d.assembly.as_ref())
            .and_then(|v| v.drag.as_ref())
            .unwrap()
            .point;
        let (o, dir) = camera.ray(x2, y2, w, h);
        let held = assembly(&s).components[1].placement.point(point) - o;
        let off = held - dir * held.dot(dir);
        assert!(off.length() < 1e-3, "under the pointer: {off:?}");
        let shown = assembly(&s).components[1].placement;
        assert_eq!(
            s.active_assembly()
                .unwrap()
                .scene
                .objects
                .iter()
                .find(|o| o.name.as_str() == "Block")
                .map(|o| o.transform),
            Some(shown.matrix().as_mat4().to_cols_array_2d()),
            "drawn there"
        );
        s.assembly_drag_end();
        settle(&mut s);
        let after = assembly(&s).components[1].placement;
        // the kernel lands it where it showed
        assert!(after.near(&shown, 1e-6), "{after:?} is not {shown:?}");
        let top = after.point(DVec3::new(0.0, 0.0, 20.0)).z;
        assert!((top - 10.0).abs() < 1e-5, "still flush: {top}");
        assert!(
            after.translation().distance(before.translation()) > 1.0,
            "it moved"
        );
        assert_eq!(s.active().unwrap().state.undo[0], "Move Component");
    }

    fn try_run(s: &mut AppState, id: &str, args: Value) -> Result<(), cad_words::Text> {
        let spec = s.commands.get(id).unwrap().id;
        let r = s.execute(spec, args);
        settle(s);
        r
    }

    /// As `run`, what the status bar says kept: no tick past its time.
    fn run_said(s: &mut AppState, id: &str, args: Value) {
        let spec = s.commands.get(id).unwrap().id;
        s.execute(spec, args)
            .unwrap_or_else(|e| panic!("{id}: {e}"));
        let deadline = Instant::now() + Duration::from_secs(5);
        while s.jobs_in_flight() > 0 && Instant::now() < deadline {
            s.tick(Instant::now());
            std::thread::sleep(Duration::from_millis(2));
        }
        s.tick(Instant::now());
    }

    fn status(s: &AppState) -> String {
        s.status_text().map(|(m, _)| m).unwrap_or_default()
    }

    /// The part saved beside the assembly, its index among the tabs: the one the
    /// next component takes.
    fn plate_tab(s: &AppState) -> usize {
        s.documents
            .iter()
            .position(|d| d.state.label == "Plate")
            .unwrap()
    }

    fn highlight_of(s: &AppState, name: &ObjectName) -> Option<cad_render::scene::Highlight> {
        let d = s.active().unwrap();
        d.scene
            .objects
            .iter()
            .find(|o| &o.name == name)
            .map(|o| o.highlight)
    }

    /// From the list a component goes in see-through, a pointer
    /// move in the view has it follow and only the app knows until OK, and OK
    /// makes one undo step of the making and the moving.
    #[test]
    fn a_component_goes_in_where_the_pointer_puts_it() {
        let (mut s, _dir) = assembled("place-it");
        let tab = plate_tab(&s);
        let undo = s.active().unwrap().state.undo.len();
        let had = assembly(&s).components.len();
        run(
            &mut s,
            "assembly.insert",
            json!({ "part": tab, "place": true }),
        );
        assert!(s.assembly_placing());
        let c = assembly(&s).components.last().unwrap().clone();
        assert_eq!(assembly(&s).components.len(), had + 1);
        assert_eq!(
            highlight_of(&s, &c.name),
            Some(cad_render::scene::Highlight::Preview)
        );
        assert!(
            s.active().unwrap().selection.items.is_empty(),
            "selected once it is put down"
        );

        s.assembly_place_to(300.0, 200.0, 1000.0, 800.0);
        let now = assembly(&s).components.last().unwrap().placement;
        assert_ne!(now, c.placement, "it follows the pointer");

        run(&mut s, "assembly.place_accept", Value::Null);
        assert!(!s.assembly_placing());
        let at = assembly(&s).components.last().unwrap().placement;
        assert!((at.translation() - now.translation()).length() < 1e-6);
        let d = s.active().unwrap();
        assert_eq!(d.selection.items[0].object, c.name, "selected now");
        assert_eq!(d.state.undo.len(), undo + 1, "one step: {:?}", d.state.undo);
        assert_eq!(
            highlight_of(&s, &c.name),
            Some(cad_render::scene::Highlight::None)
        );
    }

    /// Esc takes the one going in out, nothing to undo, the list
    /// staying for another; while it goes in other changes wait.
    #[test]
    #[ignore = "draft: a start finishes what is armed; this changes at its hardening"]
    fn esc_takes_out_the_component_going_in() {
        let (mut s, _dir) = assembled("place-esc");
        let doc = s.active().unwrap().id;
        let tab = plate_tab(&s);
        let undo = s.active().unwrap().state.undo.len();
        let had = assembly(&s).components.len();
        run(&mut s, "assembly.insert", Value::Null);
        assert!(inserting(&s));
        run(
            &mut s,
            "assembly.insert",
            json!({ "part": tab, "place": true }),
        );
        assert!(s.assembly_placing());
        assert!(s.mate_previewing(doc), "what would join its step waits");
        assert!(try_run(&mut s, "assembly.mate", Value::Null).is_err());

        run(&mut s, "selection.clear", Value::Null);
        assert!(!s.assembly_placing());
        assert!(inserting(&s), "the list stays for another");
        assert_eq!(assembly(&s).components.len(), had);
        assert_eq!(
            s.active().unwrap().state.undo.len(),
            undo,
            "nothing to undo"
        );

        run(&mut s, "selection.clear", Value::Null);
        assert!(!inserting(&s), "then Esc closes it");
    }

    fn component_named<'a>(s: &'a AppState, name: &str) -> &'a cad_core::assembly::Component {
        assembly(s)
            .component(&ObjectName::from(name))
            .unwrap_or_else(|| panic!("no {name}"))
    }

    /// ⌘C and ⌘V copy a component: another of its part,
    /// floating, numbered on, goes in see-through beside it and follows the
    /// pointer as Insert Components' does, the original staying put; OK makes
    /// one undo step of it, the copy selected; Undo takes it out.
    #[test]
    fn a_component_copies_and_pastes_where_the_pointer_puts_it() {
        let (mut s, _dir) = assembled("paste-one");
        let undo = s.active().unwrap().state.undo.len();
        let block = component_named(&s, "Block").clone();
        run(&mut s, "selection.set", json!({ "object": "Block" }));
        assert!(s.press("cmd-c"), "⌘C copies in an assembly");
        assert!(status(&s).starts_with("Block<1> copied"), "{}", status(&s));
        assert!(s.key_command("cmd-x").is_none(), "components are not cut");

        assert!(s.press("cmd-v"));
        settle(&mut s);
        assert!(s.assembly_placing());
        let a = assembly(&s);
        assert_eq!(a.components.len(), 3);
        let copy = a.components.last().unwrap().clone();
        assert!(copy.part.same(&block.part), "of the same part");
        assert_eq!(copy.instance, 2);
        assert!(!copy.fixed);
        assert_eq!(
            highlight_of(&s, &copy.name),
            Some(cad_render::scene::Highlight::Preview)
        );
        assert!(
            copy.placement.translation().x > block.placement.translation().x + 1.0,
            "it lands beside what it copies"
        );
        assert!(s.active().unwrap().selection.items.is_empty());

        s.assembly_place_to(300.0, 200.0, 1000.0, 800.0);
        let now = component_named(&s, copy.name.as_str()).placement;
        assert_ne!(now, copy.placement, "it follows the pointer");
        assert_eq!(component_named(&s, "Block").placement, block.placement);

        run(&mut s, "assembly.place_accept", Value::Null);
        assert!(!s.assembly_placing());
        let at = component_named(&s, copy.name.as_str()).placement;
        assert!((at.translation() - now.translation()).length() < 1e-6);
        let d = s.active().unwrap();
        assert_eq!(d.selection.items[0].object, copy.name, "selected now");
        assert_eq!(d.state.undo.len(), undo + 1, "one step: {:?}", d.state.undo);
        assert_eq!(d.state.undo[0], "Paste Block");
        assert!(s.part_changed(d));

        run(&mut s, "edit.undo", Value::Null);
        assert_eq!(assembly(&s).components.len(), 2);
        // pasted again: another copy, the clipboard as it was
        assert!(s.press("cmd-v"));
        settle(&mut s);
        assert_eq!(assembly(&s).components.len(), 3);
        run(&mut s, "selection.clear", Value::Null);
        assert_eq!(assembly(&s).components.len(), 2, "Esc leaves nothing");
        assert_eq!(s.active().unwrap().state.undo.len(), undo);
    }

    /// Duplicate of two components, one turned: their copies
    /// go in and follow the pointer together, each keeping its turn and where
    /// it sits from the other, and the clipboard is left as it was.
    #[test]
    fn duplicates_move_together_keeping_their_turns() {
        let (mut s, _) = assembled("duplicate-two");
        run(&mut s, "selection.set", json!({ "object": "Block" }));
        run(&mut s, "assembly.rotate_component", Value::Null);
        for ch in "90".chars() {
            assert!(s.transform_key("", Some(ch)));
        }
        assert!(s.transform_key("enter", None));
        settle(&mut s);
        assert!(s.transform_key("escape", None));
        let (plate, block) = (
            component_named(&s, "Plate").placement,
            component_named(&s, "Block").placement,
        );
        let undo = s.active().unwrap().state.undo.len();
        run(
            &mut s,
            "selection.set",
            json!({ "items": [{ "object": "Plate" }, { "object": "Block" }] }),
        );
        assert!(s.press("cmd-d"));
        settle(&mut s);
        assert!(s.assembly_placing());
        assert!(s.component_clip.is_none(), "nothing copied");
        let names: Vec<ObjectName> = assembly(&s).components[2..]
            .iter()
            .map(|c| c.name.clone())
            .collect();
        assert_eq!(names.len(), 2);
        s.assembly_place_to(700.0, 300.0, 1000.0, 800.0);
        run(&mut s, "assembly.place_accept", Value::Null);
        let (p2, b2) = (
            component_named(&s, names[0].as_str()).placement,
            component_named(&s, names[1].as_str()).placement,
        );
        assert!(
            (p2.translation() - plate.translation()).length() > 1.0,
            "they moved"
        );
        let apart =
            (b2.translation() - p2.translation()) - (block.translation() - plate.translation());
        assert!(apart.length() < 1e-6, "as far apart as before: {apart}");
        assert!(
            b2.rotation().angle_between(block.rotation()) < 1e-9,
            "its turn kept"
        );
        assert!(
            !component_named(&s, names[0].as_str()).fixed,
            "a copy of the fixed one floats"
        );
        let d = s.active().unwrap();
        assert_eq!(d.state.undo.len(), undo + 1);
        assert_eq!(d.state.undo[0], "Duplicate 2 Components");
        let picked: Vec<&ObjectName> = d.selection.items.iter().map(|i| &i.object).collect();
        assert_eq!(picked, [&names[0], &names[1]], "both selected");
    }

    /// What Copy and Paste refuse, and say why.
    #[test]
    fn copy_and_paste_say_what_they_need() {
        let (mut s, _) = assembled("paste-refused");
        let e = try_run(&mut s, "edit.paste", Value::Null).unwrap_err();
        assert!(e.starts_with("Nothing has been copied yet"), "{e}");
        run(&mut s, "selection.clear", Value::Null);
        // Copy with nothing selected does nothing and says nothing;
        // Duplicate says what it needs
        try_run(&mut s, "edit.copy", Value::Null).expect("Copy is silent");
        let e = try_run(&mut s, "edit.duplicate", Value::Null).unwrap_err();
        assert_eq!(e.to_string(), "Select something to duplicate");
        // copied, then gone: nothing to paste
        run(&mut s, "selection.set", json!({ "object": "Block" }));
        run(&mut s, "edit.copy", Value::Null);
        run(&mut s, "edit.delete", Value::Null);
        assert!(assembly(&s).component(&ObjectName::from("Block")).is_none());
        let e = try_run(&mut s, "edit.paste", Value::Null).unwrap_err();
        assert!(e.contains("no longer in the assembly"), "{e}");
        // brought back, it pastes again; while it goes in, another waits
        run(&mut s, "edit.undo", Value::Null);
        run(&mut s, "edit.paste", Value::Null);
        assert!(s.assembly_placing());
        let e = try_run(&mut s, "edit.paste", Value::Null).unwrap_err();
        assert_eq!(e, crate::app_state::FINISH_FIRST);
        run(&mut s, "assembly.place_cancel", Value::Null);
        assert_eq!(assembly(&s).components.len(), 2);
    }

    /// An edited mate's entity changes by a pick on its
    /// component, the kind kept, and the engine takes it as one step.
    #[test]
    fn an_edited_mates_entity_changes() {
        let (mut s, _dir) = assembled("edit-entity");
        run(&mut s, "assembly.mate", Value::Null);
        pick(&mut s, "Plate", "Face6");
        pick(&mut s, "Block", "Face5");
        run(&mut s, "mate.accept", Value::Null);
        run(&mut s, "mate.accept", Value::Null);
        let mate = assembly(&s).mates[0].clone();
        let undo = s.active().unwrap().state.undo.len();

        run(
            &mut s,
            "assembly.edit_mate",
            json!({ "mate": mate.name.to_string() }),
        );
        pick(&mut s, "Block", "Face6");
        let t = s.mate_tool().unwrap();
        assert_eq!(t.kind, Some(mate.kind), "the kind stays");
        assert!(t.session, "previewed with the new entity");
        run(&mut s, "mate.accept", Value::Null);
        let m = &assembly(&s).mates[0];
        assert_eq!(m.first, mate.first, "its other side stays");
        assert_eq!(m.second, MateRef::new("Block", "Face6"));
        assert_eq!(s.active().unwrap().state.undo.len(), undo + 1);
    }

    fn inserting(s: &AppState) -> bool {
        s.active()
            .and_then(|d| d.assembly.as_ref())
            .is_some_and(|v| v.inserting)
    }

    fn entities(s: &AppState) -> &BTreeMap<MateRef, Option<Entity>> {
        &s.active().unwrap().assembly.as_ref().unwrap().entities
    }

    /// ⌘Z in a Mate tool waiting for picks takes
    /// back the last mate kept; a previewed one's step
    /// waits. Insert Components ends a waiting tool, and its list stays
    /// open after an insert until Esc.
    #[test]
    fn undo_in_the_waiting_mate_tool_and_the_insert_list_stays() {
        use crate::app_state::FINISH_FIRST;
        let (mut s, _) = assembled("undo-mate");
        run(&mut s, "assembly.mate", Value::Null);
        pick(&mut s, "Plate", "Face6");
        pick(&mut s, "Block", "Face6");
        assert_eq!(
            try_run(&mut s, "edit.undo", Value::Null),
            Err(cad_words::Text::from(FINISH_FIRST)),
            "a previewed mate's step is open"
        );
        run(&mut s, "mate.accept", Value::Null);
        assert_eq!(assembly(&s).mates.len(), 1);
        run(&mut s, "edit.undo", Value::Null);
        assert!(assembly(&s).mates.is_empty(), "the last mate taken back");
        assert!(s.mate_tool().is_some(), "the tool goes on");
        run(&mut s, "edit.redo", Value::Null);
        assert_eq!(assembly(&s).mates.len(), 1);
        // a pick made, then Undo of the insert under it: the pick goes
        pick(&mut s, "Block", "Face6");
        assert_eq!(s.mate_tool().unwrap().picks.len(), 1);
        run(&mut s, "assembly.insert", Value::Null);
        assert!(s.mate_tool().is_none(), "a waiting tool gives way");
        assert!(inserting(&s));
        run(&mut s, "assembly.insert", json!({ "part": 0 }));
        assert_eq!(assembly(&s).components.len(), 3);
        assert!(inserting(&s), "the list stays for the next");
        run(&mut s, "selection.clear", Value::Null);
        assert!(!inserting(&s), "Esc closes it");
    }

    /// While a mate is previewed, what would change
    /// the assembly says FINISH_FIRST before anything is asked of the
    /// engine; nothing joins the preview's step.
    #[test]
    fn what_changes_the_assembly_waits_for_a_previewed_mate() {
        use crate::app_state::FINISH_FIRST;
        let (mut s, dir) = assembled("previewing");
        run(&mut s, "assembly.mate", Value::Null);
        pick(&mut s, "Plate", "Face6");
        pick(&mut s, "Block", "Face6");
        run(&mut s, "mate.accept", Value::Null);
        let kept = assembly(&s).mates[0].name.to_string();
        pick(&mut s, "Plate", "Face1");
        pick(&mut s, "Block", "Face1");
        assert!(s.mate_tool().unwrap().session, "previewed");
        // the kept mate selected in the tree meanwhile
        run(&mut s, "selection.set", json!({ "object": kept }));
        let undo = s.active().unwrap().state.undo.clone();
        for (id, args) in [
            ("assembly.suppress_mate", Value::Null),
            (
                "assembly.rename",
                json!({ "object": kept, "label": "Flush" }),
            ),
            ("edit.delete", Value::Null),
            ("assembly.fix", Value::Null),
            ("file.save", json!({ "path": dir.join("Asm.vola") })),
            ("assembly.insert", json!({ "part": 0 })),
            ("assembly.insert", Value::Null),
        ] {
            assert_eq!(
                try_run(&mut s, id, args),
                Err(cad_words::Text::from(FINISH_FIRST)),
                "{id}"
            );
        }
        assert_eq!(s.active().unwrap().state.undo, undo, "no step taken");
        run(&mut s, "mate.cancel", Value::Null);
        let a = assembly(&s);
        assert_eq!(a.mates.len(), 1);
        assert!(!a.mates[0].suppressed && a.mates[0].label == "Coincident1");
        // the tool closed: they run
        run(&mut s, "selection.set", json!({ "object": kept }));
        run(&mut s, "assembly.suppress_mate", Value::Null);
        assert!(assembly(&s).mates[0].suppressed);
    }

    /// A part changed in its tab drops what its elements
    /// were, so the Mate tool and a drag ask again and take the part as
    /// it is now.
    #[test]
    fn a_part_edit_asks_its_elements_again() {
        let (mut s, _) = assembled("part-edit");
        run(&mut s, "assembly.mate", Value::Null);
        pick(&mut s, "Plate", "Face6");
        let top = MateRef::new("Plate", "Face6");
        let real = entities(&s).get(&top).cloned().flatten().expect("asked");
        // as an older shape of the part had it
        let old = Entity::Plane {
            origin: DVec3::new(0.0, 0.0, 99.0),
            normal: DVec3::Z,
        };
        s.active_mut()
            .unwrap()
            .assembly
            .as_mut()
            .unwrap()
            .entities
            .insert(top.clone(), Some(old));
        let plate = s.documents[0].id;
        s.assemblies_part_changed(plate);
        settle(&mut s);
        assert_eq!(
            entities(&s).get(&top).cloned().flatten(),
            Some(real),
            "asked again for the tool's pick"
        );
        // a drag's mates too: nothing of the part's is kept
        run(&mut s, "mate.cancel", Value::Null);
        s.active_mut()
            .unwrap()
            .assembly
            .as_mut()
            .unwrap()
            .entities
            .insert(top.clone(), Some(old));
        s.assemblies_part_changed(plate);
        assert!(
            !entities(&s).contains_key(&top),
            "the old one gone before anything uses it"
        );
    }

    /// A mate edited after its part lost an entity
    /// shows it Lost and takes a pick in its place; OK waits for it, and
    /// keeps the mate with the new one.
    #[test]
    fn editing_a_mate_whose_entity_is_gone_picks_it_again() {
        let (mut s, _) = assembled("lost");
        run(&mut s, "assembly.mate", Value::Null);
        pick(&mut s, "Plate", "Face6");
        pick(&mut s, "Block", "Face6");
        run(&mut s, "mate.accept", Value::Null);
        run(&mut s, "mate.cancel", Value::Null);
        let m = assembly(&s).mates[0].clone();
        // the block's part no longer has the face (as a part edit leaves it)
        s.active_mut()
            .unwrap()
            .assembly
            .as_mut()
            .unwrap()
            .entities
            .insert(m.second.clone(), None);
        run(
            &mut s,
            "assembly.edit_mate",
            json!({ "mate": m.name.to_string() }),
        );
        let t = s.mate_tool().unwrap();
        assert_eq!(t.picks.len(), 2, "kept, not dropped");
        assert_eq!(t.lost, vec![1]);
        let spec = s.commands.get("mate.accept").unwrap().id;
        assert!(
            s.execute(spec, Value::Null)
                .unwrap_err()
                .contains("the missing one")
        );
        pick(&mut s, "Block", "Face5");
        let t = s.mate_tool().unwrap();
        assert!(t.lost.is_empty() && t.session, "built with the new one");
        assert_eq!(t.mate.as_ref(), Some(&m.name), "the same mate");
        run(&mut s, "mate.accept", Value::Null);
        let a = assembly(&s);
        assert_eq!(a.mates.len(), 1);
        assert_eq!(a.mates[0].second, MateRef::new("Block", "Face5"));
    }

    /// Two components selected whole before M lock.
    #[test]
    fn two_components_selected_lock() {
        let (mut s, _) = assembled("lock");
        run(&mut s, "selection.set", json!({ "object": "Plate" }));
        run(
            &mut s,
            "selection.set",
            json!({ "object": "Block", "extend": true }),
        );
        run(&mut s, "assembly.mate", Value::Null);
        let t = s.mate_tool().unwrap();
        assert_eq!(t.picks.len(), 2);
        assert_eq!(t.kind, Some(MateKind::Lock));
        run(&mut s, "mate.accept", Value::Null);
        assert_eq!(assembly(&s).mates[0].kind, MateKind::Lock);
    }

    /// A fixed component dragged stays, and the status
    /// bar says why.
    #[test]
    fn a_fixed_component_says_why_it_stays() {
        let (mut s, _) = assembled("fixed");
        assert_eq!(
            s.assembly_stays(&"Plate".into())
                .map(|w| w.english())
                .as_deref(),
            Some("Plate<1> is fixed. Use Float before you move it.")
        );
        assert!(!s.assembly_drag_begin("Plate".into(), 10.0, 10.0, 800.0, 600.0));
        assert_eq!(
            status(&s),
            "Plate<1> is fixed. Use Float before you move it.",
            "the status bar says why"
        );
        assert_eq!(s.assembly_stays(&"Block".into()), None);
        // a pattern's copy of it goes by its original: Float is not for it
        let a = s.active_mut().unwrap().state.assembly.as_mut().unwrap();
        a.components[0].pattern = Some(cad_core::assembly::PatternCopy {
            pattern: "Row".into(),
            seed: "Block".into(),
            index: 1,
        });
        assert_eq!(
            s.assembly_stays(&"Plate".into())
                .map(|w| w.english())
                .as_deref(),
            Some("Plate<1> is a pattern's copy. Move the original component instead.")
        );
    }

    /// Zoom to Selection and Normal To take a component
    /// where its placement puts it, whole or a face of it.
    #[test]
    fn zoom_and_normal_to_take_the_placement() {
        let (mut s, _) = assembled("placed");
        let d = s.active_mut().unwrap();
        sync_scene(d);
        let block = assembly(&s).components[1].placement;
        assert!(block.translation().length() > 1.0, "inserted beside");
        let d = s.active().unwrap();
        let whole = d.points_of(&cad_core::selection::SelectionItem {
            object: "Block".into(),
            element: None,
        });
        assert_eq!(whole.len(), 8, "its box");
        let lo = whole.iter().fold(DVec3::splat(f64::MAX), |a, p| a.min(*p));
        assert!(
            lo.distance(block.point(DVec3::ZERO)) < 1e-3,
            "{lo:?} is where the block is"
        );
        let face = cad_core::selection::SelectionItem {
            object: "Block".into(),
            element: Some(ElementName("Face6".into())),
        };
        let top = d.points_of(&face);
        assert!(!top.is_empty());
        let want = block.point(DVec3::new(0.0, 0.0, 20.0)).z;
        assert!(top.iter().all(|p| (p.z - want).abs() < 1e-3), "{top:?}");
        let d = s.active_mut().unwrap();
        d.selection.items = vec![face];
        let [o, _, _, n] = d.normal_frame().expect("a flat face");
        assert!((o.z - want).abs() < 1e-3 && n.z > 0.99, "{o:?} {n:?}");
        assert!(o.x > block.translation().x, "{o:?}");
    }

    /// Parts `Plate` and `Block` and an assembly `Sub` of them, saved, then an
    /// assembly `Top` with `Sub` in it: the active document.
    fn nested(name: &str) -> (AppState, std::path::PathBuf) {
        let (mut s, dir) = assembled(name);
        run(&mut s, "file.save", json!({ "path": dir.join("Sub.vola") }));
        let i = s.documents.len() - 1;
        run(&mut s, "file.new_assembly", Value::Null);
        run(&mut s, "assembly.insert", json!({ "part": i }));
        (s, dir)
    }

    /// A click on a row inside a sub-assembly selects that part alone: its row
    /// lit, not the component's, H hiding it and Esc letting it go. Any other pick
    /// lets it go too, and Shift adds another, H then hiding both in one step.
    #[test]
    fn a_part_inside_a_sub_assembly_is_selected_alone() {
        let (mut s, _) = nested("inner-pick");
        run(&mut s, "tree.toggle", json!({ "object": "Sub" }));
        let row_of = |s: &AppState, label: &str| {
            crate::assembly_panels::rows(s)
                .into_iter()
                .find(|r| r.label == label)
                .unwrap()
        };
        let plate = row_of(&s, "Plate<1>").inner.unwrap();
        let block = row_of(&s, "Block<1>").inner.unwrap();
        let args = |item: &cad_core::assembly::HiddenItem, extend: bool| json!({ "component": "Sub", "item": item, "extend": extend });

        run(&mut s, "assembly.pick_inner", args(&plate.item, false));
        assert!(row_of(&s, "Plate<1>").selected);
        assert!(!row_of(&s, "Block<1>").selected);
        assert!(!row_of(&s, "Sub<1>").selected, "not the whole component");
        assert!(selected_components(s.active().unwrap()).is_empty());

        run(&mut s, "assembly.hide", Value::Null);
        settle(&mut s);
        assert!(row_of(&s, "Plate<1>").hidden);
        assert!(!row_of(&s, "Block<1>").hidden);
        // H on what it hid shows it again
        run(&mut s, "assembly.hide", Value::Null);
        settle(&mut s);
        assert!(!row_of(&s, "Plate<1>").hidden);

        run(&mut s, "selection.clear", Value::Null);
        assert!(!row_of(&s, "Plate<1>").selected);

        run(&mut s, "assembly.pick_inner", args(&plate.item, false));
        run(&mut s, "selection.set", json!({ "object": "Sub" }));
        assert!(!row_of(&s, "Plate<1>").selected, "another pick lets it go");
        assert!(row_of(&s, "Sub<1>").selected);

        run(&mut s, "assembly.pick_inner", args(&plate.item, false));
        run(&mut s, "assembly.pick_inner", args(&block.item, true));
        assert!(!row_of(&s, "Sub<1>").selected, "a pick inside lets it go");
        assert!(row_of(&s, "Plate<1>").selected && row_of(&s, "Block<1>").selected);
        let steps = s.active().unwrap().state.undo.len();
        run(&mut s, "assembly.hide", Value::Null);
        settle(&mut s);
        assert!(row_of(&s, "Plate<1>").hidden && row_of(&s, "Block<1>").hidden);
        assert_eq!(s.active().unwrap().state.undo.len(), steps + 1, "one step");

        // its key opens what is selected
        run(&mut s, "assembly.pick_inner", args(&block.item, false));
        run(&mut s, "assembly.open_part", Value::Null);
        assert_eq!(s.active().unwrap().state.label, "Block");
    }

    /// A tool works on whole components: a click on a row inside one takes it.
    #[test]
    fn a_tool_takes_the_whole_component_from_a_row_inside() {
        let (mut s, _) = nested("inner-tool");
        run(&mut s, "tree.toggle", json!({ "object": "Sub" }));
        let plate = crate::assembly_panels::rows(&s)
            .into_iter()
            .find(|r| r.label == "Plate<1>")
            .and_then(|r| r.inner)
            .unwrap();
        run(&mut s, "assembly.mate", Value::Null);
        run(
            &mut s,
            "assembly.pick_inner",
            json!({ "component": "Sub", "item": plate.item }),
        );
        let v = s.active().unwrap().assembly.as_ref().unwrap();
        assert!(v.inner_picks.is_empty());
        let picks = &v.mate.as_ref().unwrap().picks;
        assert_eq!(picks[0].component.as_str(), "Sub");
        assert!(picks[0].whole());
    }

    /// Move and Rotate Component finish as their panel says: a
    /// right-click is OK, and the key Cancel names cancels, remapped too.
    #[test]
    fn move_component_finishes_as_its_panel_says() {
        let (mut s, _) = assembled("move-keys");
        run(&mut s, "selection.set", json!({ "object": "Block" }));
        run(&mut s, "assembly.move_component", Value::Null);
        assert!(s.assembly_transforming());
        run(&mut s, "selection.clear", Value::Null);
        assert!(!s.assembly_transforming());
        assert_eq!(
            selected_components(s.active().unwrap()),
            [ObjectName::from("Block")],
            "Cancel ends the tool, the selection staying"
        );

        run(&mut s, "assembly.move_component", Value::Null);
        s.right_click();
        settle(&mut s);
        assert!(!s.assembly_transforming());
    }

    /// An assembly goes in as one component, by its tab
    /// or its file, what is in it read from there.
    #[test]
    fn an_assembly_goes_into_another() {
        let (mut s, dir) = nested("sub");
        let c = &assembly(&s).components[0];
        assert_eq!(c.label, "Sub");
        let inner = c.sub.as_ref().expect("a sub-assembly");
        let labels: Vec<&str> = inner.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["Plate", "Block"]);
        run(
            &mut s,
            "assembly.insert",
            json!({ "path": dir.join("Sub.vola") }),
        );
        let c = &assembly(&s).components[1];
        assert_eq!(c.instance, 2, "the second use of it");
        assert!(c.sub.is_some());
    }

    /// The tree: one row closed; open, its planes and what is in it, read and
    /// opened from there.
    #[test]
    fn a_sub_assembly_opens_in_the_tree() {
        let (mut s, _) = nested("sub-tree");
        let rows = crate::assembly_panels::rows(&s);
        let row = rows.iter().find(|r| r.label == "Sub<1>").unwrap();
        assert_eq!(row.icon, "start-assembly");
        assert!(row.closed);
        assert!(!rows.iter().any(|r| r.label == "Plate<1>"));

        run(&mut s, "tree.toggle", json!({ "object": "Sub" }));
        let rows = crate::assembly_panels::rows(&s);
        let inner: Vec<_> = rows
            .iter()
            .filter(|r| r.kind == crate::assembly_panels::RowKind::Inner)
            .collect();
        let labels: Vec<&str> = inner.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Plate<1>", "Block<1>"]);
        assert!(inner.iter().all(|r| r.depth == 1 && r.icon == "part"));
        assert!(inner.iter().all(|r| r.toggle.is_none()), "nothing in them");
        let row = inner[0].inner.clone().unwrap();
        assert_eq!(row.top.as_str(), "Sub");

        // what it is opens: the part's own tab
        run(&mut s, "assembly.open_part", json!({ "inner": row.part }));
        assert_eq!(s.active().unwrap().state.label, "Plate");
    }

    /// What a component's menu offers of Make Flexible and Make Rigid.
    fn offered(s: &AppState, component: &str) -> Vec<&'static str> {
        let entries = crate::menus::assembly_row(s.active().unwrap(), &component.into());
        (entries.iter())
            .filter_map(|e| match e {
                crate::menus::MenuEntry::Item(i) => i.command.as_ref().map(|c| c.0),
                _ => None,
            })
            .filter(|id| ["assembly.make_flexible", "assembly.make_rigid"].contains(id))
            .collect()
    }

    fn marked(s: &AppState, label: &str) -> bool {
        let rows = crate::assembly_panels::rows(s);
        let row = rows.iter().find(|r| r.label == label);
        row.unwrap_or_else(|| panic!("no row {label}")).flexible
    }

    fn show(s: &mut AppState, label: &str) {
        let is = |d: &OpenDocument| d.state.label == label;
        let i = s.documents.iter().position(is).unwrap();
        s.show_part(i);
        settle(s);
    }

    /// Make Flexible is offered where something in a sub-assembly moves, and
    /// its row is marked once it is; Make Rigid then stays offered whatever
    /// moves in it, or nobody could go back.
    #[test]
    fn a_sub_assembly_is_made_flexible_and_rigid_from_its_menu() {
        let (mut s, dir) = nested("flexible-menu");
        run(
            &mut s,
            "assembly.insert",
            json!({ "path": dir.join("Plate.vola") }),
        );
        assert_eq!(offered(&s, "Sub"), ["assembly.make_flexible"]);
        assert!(offered(&s, "Plate").is_empty(), "a part");
        assert!(!marked(&s, "Sub<1>"));
        run(&mut s, "selection.set", json!({ "object": "Plate" }));
        assert_eq!(
            try_run(&mut s, "assembly.make_flexible", Value::Null),
            Err(words::SELECT_A_SUB_ASSEMBLY.into())
        );

        run(&mut s, "selection.set", json!({ "object": "Sub" }));
        run(&mut s, "assembly.make_flexible", Value::Null);
        assert_eq!(offered(&s, "Sub"), ["assembly.make_rigid"]);
        assert!(marked(&s, "Sub<1>"));
        assert_eq!(s.active().unwrap().state.undo[0], "Make Flexible");

        // nothing moves in it any more
        show(&mut s, "Sub");
        run(&mut s, "selection.set", json!({ "object": "Block" }));
        run(&mut s, "assembly.fix", Value::Null);
        run(&mut s, "file.save", Value::Null);
        show(&mut s, "Assembly2");
        assert_eq!(offered(&s, "Sub"), ["assembly.make_rigid"]);
        run(&mut s, "selection.set", json!({ "object": "Sub" }));
        run(&mut s, "assembly.make_rigid", Value::Null);
        assert!(!marked(&s, "Sub<1>"));
        assert!(offered(&s, "Sub").is_empty(), "{:?}", offered(&s, "Sub"));
    }

    /// Inside another, one is marked only where it moves in the assembly
    /// showing: each it is in being flexible too.
    #[test]
    fn a_flexible_one_inside_a_rigid_one_is_not_marked() {
        let (mut s, dir) = nested("flexible-nested");
        run(&mut s, "selection.set", json!({ "object": "Sub" }));
        run(&mut s, "assembly.make_flexible", Value::Null);
        run(&mut s, "file.save", json!({ "path": dir.join("Mid.vola") }));
        let i = s.documents.len() - 1;
        run(&mut s, "file.new_assembly", Value::Null);
        run(&mut s, "assembly.insert", json!({ "part": i }));
        run(&mut s, "tree.toggle", json!({ "object": "Mid" }));
        assert!(!marked(&s, "Mid<1>") && !marked(&s, "Sub<1>"));
        let d = s.active_mut().unwrap();
        let a = d.state.assembly.as_mut().unwrap();
        a.components[0].part.flexible = Some("Mid".into());
        assert!(marked(&s, "Mid<1>") && marked(&s, "Sub<1>"));
        let d = s.active_mut().unwrap();
        let a = d.state.assembly.as_mut().unwrap();
        a.components[0].sub.as_mut().unwrap()[0].part.flexible = None;
        assert!(marked(&s, "Mid<1>") && !marked(&s, "Sub<1>"));
    }

    /// A level deeper: its own chevron, each level's rows opened apart.
    #[test]
    fn levels_of_sub_assemblies_open_one_by_one() {
        let (mut s, dir) = nested("sub-levels");
        run(&mut s, "file.save", json!({ "path": dir.join("Top.vola") }));
        let i = s.documents.len() - 1;
        run(&mut s, "file.new_assembly", Value::Null);
        run(&mut s, "assembly.insert", json!({ "part": i }));
        run(&mut s, "tree.toggle", json!({ "object": "Top" }));
        let rows = crate::assembly_panels::rows(&s);
        let sub = rows.iter().find(|r| r.label == "Sub<1>").unwrap();
        assert_eq!(sub.icon, "start-assembly");
        assert!(sub.closed);
        let key = sub.toggle.clone().expect("it opens");
        assert!(!rows.iter().any(|r| r.label == "Plate<1>"));
        run(&mut s, "tree.toggle", json!({ "object": key.as_str() }));
        let rows = crate::assembly_panels::rows(&s);
        let plate = rows.iter().find(|r| r.label == "Plate<1>").unwrap();
        assert_eq!(plate.depth, 2);
    }

    /// An assembly never goes inside itself: refused directly and through what
    /// it uses, and neither is offered in the list.
    #[test]
    fn an_assembly_does_not_go_inside_itself() {
        let (mut s, dir) = nested("sub-loop");
        run(&mut s, "file.save", json!({ "path": dir.join("Top.vola") }));
        let top = s.documents.len() - 1;
        let named = |s: &AppState| -> Vec<String> {
            s.insertable_parts().into_iter().map(|p| p.1).collect()
        };
        assert_eq!(
            try_run(&mut s, "assembly.insert", json!({ "part": top })),
            Err(cad_words::Text::from(INSIDE_ITSELF))
        );
        let list = named(&s);
        assert!(!list.contains(&"Top".to_owned()), "{list:?}");
        assert!(list.contains(&"Sub".to_owned()), "{list:?}");
        // from the sub-assembly's tab: what uses it is not offered, nor itself,
        // and asked for all the same, it is refused
        let sub = s
            .documents
            .iter()
            .position(|d| d.state.label == "Sub")
            .unwrap();
        s.show_part(sub);
        let list = named(&s);
        assert!(!list.contains(&"Top".to_owned()), "{list:?}");
        assert!(!list.contains(&"Sub".to_owned()), "{list:?}");
        assert!(list.contains(&"Plate".to_owned()), "{list:?}");
        let top = s
            .documents
            .iter()
            .position(|d| d.state.label == "Top")
            .unwrap();
        run_said(&mut s, "assembly.insert", json!({ "part": top }));
        assert!(status(&s).contains(INSIDE_ITSELF.text()), "{}", status(&s));
        assert_eq!(assembly(&s).components.len(), 2);
    }

    /// What the list says of an assembly, to tell it from a part.
    #[test]
    fn the_insert_list_says_which_are_assemblies() {
        let (mut s, _) = assembled("sub-list");
        run(
            &mut s,
            "file.save_as",
            json!({ "path": scratch("sub-list-2").join("Sub.vola") }),
        );
        run(&mut s, "file.new_assembly", Value::Null);
        let list = s.insertable_parts();
        let of = |name: &str| list.iter().find(|p| p.1 == name).unwrap();
        assert!(!of("Plate").3);
        assert!(of("Sub").3 && of("Sub").2);
    }

    /// A part gone from inside: said on its row inside and in the toast, the
    /// row saying to open the assembly it is in.
    #[test]
    fn a_part_missing_inside_says_where_to_find_it() {
        let (mut s, dir) = nested("sub-missing");
        let top = dir.join("Top.vola");
        run(&mut s, "file.save", json!({ "path": top }));
        while let Some(d) = s.documents.first() {
            let doc = d.id.0;
            run(&mut s, "file.close", json!({ "doc": doc, "force": true }));
        }
        std::fs::remove_file(dir.join("Block.vola")).unwrap();
        run(&mut s, "file.open", json!({ "path": top }));
        let c = &assembly(&s).components[0];
        assert!(!c.part.missing, "the sub-assembly is there");
        let inner = c.sub.as_ref().unwrap();
        assert!(inner[1].part.missing, "{inner:?}");
        run(&mut s, "tree.toggle", json!({ "object": "Sub" }));
        let rows = crate::assembly_panels::rows(&s);
        let row = rows.iter().find(|r| r.label == "Block<1>").unwrap();
        assert!(row.missing);
        assert_eq!(row.note.as_deref(), Some("missing"));
        let inside = row.inner.clone().unwrap();
        // a double-click: its first click takes the sub-assembly
        run(
            &mut s,
            "selection.set",
            json!({ "object": inside.top.as_str() }),
        );
        assert_eq!(
            try_run(
                &mut s,
                "assembly.open_part",
                json!({ "inner": inside.part })
            ),
            Err(cad_words::Text::verbatim(
                "Block is missing. Open the assembly that contains it to locate it."
            ))
        );
    }

    /// Two assemblies using each other, as files made outside the app can: a
    /// change to one does not go round for ever. (The app never makes this: the
    /// tree here is set by hand, as the engine would list it.)
    #[test]
    fn a_loop_in_the_files_does_not_tell_itself_for_ever() {
        let (mut s, dir) = assembled("sub-told");
        run(&mut s, "file.save", json!({ "path": dir.join("A.vola") }));
        let a = s.active().unwrap().id;
        run(&mut s, "file.new_assembly", Value::Null);
        run(&mut s, "file.save", json!({ "path": dir.join("B.vola") }));
        let b = s.active().unwrap().id;
        settle(&mut s);
        let link = |s: &AppState, d: DocId| cad_core::assembly::PartLink {
            label: s.doc(d).unwrap().state.label.clone(),
            path: s.doc(d).unwrap().state.path.clone(),
            uid: s.doc(d).unwrap().state.uid.clone(),
            missing: false,
            inside: false,
            flexible: None,
            configuration: None,
            arguments: Default::default(),
        };
        let (to_a, to_b) = (link(&s, a), link(&s, b));
        let using = |part: cad_core::assembly::PartLink, inside| cad_core::assembly::Component {
            name: ObjectName::from(part.label.as_str()),
            label: part.label.clone(),
            instance: 1,
            sub: Some(vec![cad_core::assembly::InnerComponent {
                name: ObjectName::from("Back"),
                label: "Back".into(),
                instance: 1,
                part: inside,
                placement: Placement::default(),
                bodies: 0,
                sub: None,
                own_bodies: vec![],
                visible: true,
                hidden: vec![],
                suppressed: false,
                seed: None,
            }]),
            part,
            ..Default::default()
        };
        let (a_uses, b_uses) = (
            using(to_b.clone(), to_a.clone()),
            using(to_a.clone(), to_b.clone()),
        );
        for (doc, comp) in [(a, a_uses), (b, b_uses)] {
            let d = s.doc_mut(doc).unwrap();
            d.state.assembly.as_mut().unwrap().components = vec![comp];
        }
        s.assemblies_part_changed(a);
        assert!(
            !s.doc(b).unwrap().assembly.as_ref().unwrap().tell_users,
            "what A itself uses does not take A again"
        );
    }

    /// A part changed and not saved, inside a sub-assembly: on the list saving
    /// the assembly at the top asks about. So is the sub-assembly.
    #[test]
    fn saving_asks_about_what_changed_at_any_depth() {
        let (mut s, _) = nested("sub-save-list");
        let top = s.active().unwrap().id;
        let plate = s.documents[0].id;
        let sub = s
            .documents
            .iter()
            .find(|d| d.state.label == "Sub")
            .unwrap()
            .id;
        s.settle_saved_marks();
        assert!(s.changed_parts_of(top).is_empty());
        for d in [plate, sub] {
            s.doc_mut(d).unwrap().state.undo.push("An edit".into());
        }
        let changed = s.changed_parts_of(top);
        assert!(changed.contains(&plate), "{changed:?}");
        assert!(changed.contains(&sub), "{changed:?}");
    }

    /// A part inside hides from its own row's eye, in this
    /// use alone; the assembly changes (it keeps it), the other use does not.
    #[test]
    fn a_part_inside_hides_in_this_use_alone() {
        let (mut s, dir) = nested("sub-hide");
        run(
            &mut s,
            "assembly.insert",
            json!({ "path": dir.join("Sub.vola") }),
        );
        run(&mut s, "file.save", json!({ "path": dir.join("Top.vola") }));
        settle(&mut s);
        s.settle_saved_marks();
        assert!(!AppState::part_unsaved(s.active().unwrap()), "as saved");

        run(&mut s, "tree.toggle", json!({ "object": "Sub" }));
        let rows = crate::assembly_panels::rows(&s);
        let row = rows.iter().find(|r| r.label == "Block<1>").unwrap();
        assert!(!row.hidden);
        let inner = row.inner.clone().unwrap();
        let toggle = json!({ "component": inner.top.as_str(), "item": inner.item });
        run(&mut s, "assembly.toggle_inner", toggle.clone());
        settle(&mut s);

        let rows = crate::assembly_panels::rows(&s);
        let row = rows.iter().find(|r| r.label == "Block<1>").unwrap();
        assert!(row.hidden);
        assert!(row.inner.as_ref().unwrap().hidden_itself);
        assert!(
            !rows.iter().find(|r| r.label == "Plate<1>").unwrap().hidden,
            "its neighbour shows"
        );
        let a = assembly(&s);
        assert_eq!(a.components[0].hidden.len(), 1);
        assert!(a.components[1].hidden.is_empty(), "the other use shows it");
        assert!(
            AppState::part_unsaved(s.active().unwrap()),
            "the assembly keeps it: a change to save"
        );
        assert!(a.components[0].visible, "the component itself still shows");
        assert_eq!(
            s.active().unwrap().state.undo.first().map(String::as_str),
            Some("Hide"),
            "an undo step"
        );

        // undone and redone as any step
        run(&mut s, "edit.undo", Value::Null);
        settle(&mut s);
        assert!(assembly(&s).components[0].hidden.is_empty());
        run(&mut s, "edit.redo", Value::Null);
        settle(&mut s);
        assert_eq!(assembly(&s).components[0].hidden.len(), 1, "redone");

        // shown again by its eye: a step of its own
        run(&mut s, "assembly.toggle_inner", toggle);
        settle(&mut s);
        assert!(assembly(&s).components[0].hidden.is_empty());
        assert_eq!(
            s.active().unwrap().state.undo.first().map(String::as_str),
            Some("Show")
        );
    }

    /// A component's own eye and Hide are undo steps too, several at once one.
    #[test]
    fn hiding_a_component_is_an_undo_step() {
        let (mut s, _) = assembled("hide-undo");
        let steps = |s: &AppState| s.active().unwrap().state.undo.len();
        let before = steps(&s);
        run(
            &mut s,
            "assembly.toggle_visible",
            json!({ "component": "Block" }),
        );
        settle(&mut s);
        assert_eq!(steps(&s), before + 1);
        assert_eq!(
            s.active().unwrap().state.undo.first().map(String::as_str),
            Some("Hide")
        );
        assert!(!assembly(&s).component(&"Block".into()).unwrap().visible);
        run(&mut s, "edit.undo", Value::Null);
        settle(&mut s);
        assert!(assembly(&s).component(&"Block".into()).unwrap().visible);
        assert_eq!(steps(&s), before);
    }

    /// Hiding inside a sub-assembly marks the assembly doing it and nothing below:
    /// the sub-assembly open in its tab stays as saved, its file untouched.
    #[test]
    fn hiding_inside_marks_only_the_assembly_doing_it() {
        let (mut s, dir) = nested("hide-uppermost");
        let top = s.active().unwrap().id;
        let sub_file = dir.join("Sub.vola");
        let sub = s
            .documents
            .iter()
            .find(|d| d.state.label == "Sub")
            .unwrap()
            .id;
        run(&mut s, "file.save", json!({ "path": dir.join("Top.vola") }));
        settle(&mut s);
        s.settle_saved_marks();
        let file_was = std::fs::read(&sub_file).unwrap();
        run(
            &mut s,
            "assembly.toggle_inner",
            json!({ "component": "Sub", "item": { "path": ["Block"] } }),
        );
        settle(&mut s);
        assert!(
            AppState::part_unsaved(s.doc(top).unwrap()),
            "the top: changed"
        );
        assert!(
            !AppState::part_unsaved(s.doc(sub).unwrap()),
            "the sub-assembly: not"
        );
        assert!(
            s.changed_parts_of(top).is_empty(),
            "nothing below to ask about"
        );
        assert_eq!(std::fs::read(&sub_file).unwrap(), file_was);
    }

    /// A row inside something hidden shows dimmed and has nothing to bring back.
    #[test]
    fn a_row_inside_something_hidden_is_hidden_with_it() {
        let (mut s, dir) = nested("sub-hide-level");
        run(&mut s, "file.save", json!({ "path": dir.join("Top.vola") }));
        let i = s.documents.len() - 1;
        run(&mut s, "file.new_assembly", Value::Null);
        run(&mut s, "assembly.insert", json!({ "part": i }));
        settle(&mut s);
        run(&mut s, "tree.toggle", json!({ "object": "Top" }));
        let rows = crate::assembly_panels::rows(&s);
        let sub = rows.iter().find(|r| r.label == "Sub<1>").unwrap();
        let key = sub.toggle.clone().unwrap();
        let inner = sub.inner.clone().unwrap();
        run(&mut s, "tree.toggle", json!({ "object": key.as_str() }));
        run(
            &mut s,
            "assembly.toggle_inner",
            json!({ "component": inner.top.as_str(), "item": inner.item }),
        );
        settle(&mut s);
        let rows = crate::assembly_panels::rows(&s);
        let plate = rows.iter().find(|r| r.label == "Plate<1>").unwrap();
        assert!(plate.hidden, "inside what is hidden");
        assert!(!plate.inner.as_ref().unwrap().hidden_itself);
    }

    /// What is hidden in a sub-assembly as it goes in starts
    /// hidden; after that the two are apart.
    #[test]
    fn what_is_hidden_as_it_goes_in_starts_hidden() {
        let (mut s, dir) = assembled("sub-hide-in");
        run(&mut s, "file.save", json!({ "path": dir.join("Sub.vola") }));
        run(
            &mut s,
            "assembly.toggle_visible",
            json!({ "component": "Block" }),
        );
        settle(&mut s);
        run(&mut s, "file.save", json!({ "path": dir.join("Sub.vola") }));
        settle(&mut s);
        let i = s.documents.len() - 1;
        run(&mut s, "file.new_assembly", Value::Null);
        run(&mut s, "assembly.insert", json!({ "part": i }));
        settle(&mut s);
        let want = cad_core::assembly::HiddenItem {
            path: vec!["Block".into()],
            body: None,
        };
        assert_eq!(assembly(&s).components[0].hidden, vec![want.clone()]);
        // shown again in the sub-assembly's tab: no link
        let top = s.active().unwrap().id;
        let sub = s
            .documents
            .iter()
            .position(|d| d.state.assembly.is_some() && d.id != top)
            .unwrap();
        s.show_part(sub);
        run(
            &mut s,
            "assembly.toggle_visible",
            json!({ "component": "Block" }),
        );
        settle(&mut s);
        let t = s.doc(top).unwrap().state.assembly.as_ref().unwrap();
        assert_eq!(t.components[0].hidden, vec![want], "no link going forward");
    }

    fn engines_apart() -> AppState {
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        settle(&mut s);
        s
    }

    fn held_by(s: &AppState, asm: DocId, of: DocId) -> Vec<String> {
        let d = s.doc(of).unwrap();
        let client = s
            .worker
            .pool
            .as_ref()
            .unwrap()
            .client(crate::engines::engine_of(asm));
        let reply: cad_protocol::assembly::PartHeldResult = block(client.unwrap().call_typed(
            cad_protocol::assembly::PART_HELD,
            cad_protocol::assembly::PartHeldParams {
                doc: asm,
                path: d.state.path.clone(),
                uid: d.state.uid.clone(),
                configuration: None,
                of: None,
            },
        ))
        .unwrap();
        reply.versions
    }

    /// Each in an engine of its own: a sub-assembly stays
    /// in its own with its tab, and goes on going over as it changes, to what
    /// uses it, unsaved too; what uses it is not made unsaved by it.
    #[test]
    fn a_sub_assembly_stays_in_its_own_engine_and_goes_over() {
        let dir = scratch("sub-published");
        let mut s = engines_apart();
        let plate = s.documents[0].id;
        run(&mut s, "file.save", json!({"path": dir.join("Plate.vola")}));
        run(&mut s, "file.new_assembly", json!({}));
        let sub = s.active().unwrap().id;
        run(&mut s, "assembly.insert", json!({"part": 0}));
        run(&mut s, "file.save", json!({"path": dir.join("Sub.vola")}));
        run(&mut s, "file.new_assembly", json!({}));
        let top = s.active().unwrap().id;
        run(&mut s, "assembly.insert", json!({"part": 1}));
        assert_eq!(s.documents[1].id, sub, "the sub-assembly did not move");
        assert_eq!(s.documents[0].id, plate, "nor the part");
        settle(&mut s);
        let a = assembly(&s);
        assert_eq!(a.components[0].sub.as_ref().map(Vec::len), Some(1));
        assert_eq!(held_by(&s, top, sub).len(), 1, "its result went over");
        run(&mut s, "file.save", json!({"path": dir.join("Top.vola")}));
        settle(&mut s);

        // a second plate in the sub-assembly's tab, unsaved: what uses it follows
        let before = held_by(&s, top, sub);
        s.show_part(1);
        run(&mut s, "assembly.insert", json!({"part": 0}));
        settle(&mut s);
        let shown = |s: &AppState| {
            s.doc(top)
                .unwrap()
                .state
                .assembly
                .as_ref()
                .unwrap()
                .components[0]
                .sub
                .as_ref()
                .map(Vec::len)
        };
        assert_eq!(shown(&s), Some(2), "the plate it just took");
        assert_ne!(held_by(&s, top, sub), before, "a new version went over");
        assert!(
            !AppState::part_unsaved(s.doc(top).unwrap()),
            "nothing the user did to it"
        );

        // undone there, the same; a command that changes nothing sends nothing
        s.show_part(1);
        run(&mut s, "edit.undo", json!({}));
        settle(&mut s);
        assert_eq!(shown(&s), Some(1), "undone in its tab: gone here too");

        // its tab closed: back to its file
        run(&mut s, "file.close", json!({"doc": sub.0, "force": true}));
        settle(&mut s);
        let client = s
            .worker
            .pool
            .as_ref()
            .unwrap()
            .client(crate::engines::engine_of(top));
        let reply: cad_protocol::assembly::PartHeldResult = block(client.unwrap().call_typed(
            cad_protocol::assembly::PART_HELD,
            cad_protocol::assembly::PartHeldParams {
                doc: top,
                path: Some(dir.join("Sub.vola")),
                uid: None,
                configuration: None,
                of: None,
            },
        ))
        .unwrap();
        assert!(reply.versions.is_empty(), "back to its file");
        assert_eq!(
            s.doc(top)
                .unwrap()
                .state
                .assembly
                .as_ref()
                .unwrap()
                .components
                .len(),
            1,
            "the component stays"
        );
    }

    /// A part open in a tab, the sub-assembly using it closed: the assembly at
    /// the top takes the part's result itself, and takes it again as it changes.
    /// With the sub-assembly open it speaks for the part instead.
    #[test]
    fn a_part_inside_goes_to_the_assembly_at_the_top() {
        let dir = scratch("sub-part-over");
        let mut s = engines_apart();
        let plate = s.documents[0].id;
        run(&mut s, "file.save", json!({"path": dir.join("Plate.vola")}));
        run(&mut s, "file.new_assembly", json!({}));
        let sub = s.active().unwrap().id;
        run(&mut s, "assembly.insert", json!({"part": 0}));
        let sub_file = dir.join("Sub.vola");
        run(&mut s, "file.save", json!({"path": sub_file}));
        run(&mut s, "file.close", json!({"doc": sub.0, "force": true}));
        settle(&mut s);
        run(&mut s, "file.new_assembly", json!({}));
        let top = s.active().unwrap().id;
        run(&mut s, "assembly.insert", json!({"path": sub_file}));
        settle(&mut s);
        assert_eq!(
            held_by(&s, top, plate).len(),
            1,
            "the plate's result went over to the top, through the closed sub-assembly"
        );
        s.show_part(0);
        s.documents[0].state.undo.push("An edit".into());
        s.assemblies_part_changed(plate);
        settle(&mut s);
        assert_eq!(held_by(&s, top, plate).len(), 1);
        // the part's tab closed: the sub-assembly's file speaks again
        run(&mut s, "file.close", json!({"doc": plate.0, "force": true}));
        settle(&mut s);
        assert_eq!(
            s.doc(top)
                .unwrap()
                .state
                .assembly
                .as_ref()
                .unwrap()
                .components
                .len(),
            1
        );
    }

    /// An assembly exports as STEP only; the meshes say
    /// why they wait.
    #[test]
    fn an_assembly_exports_as_step_only() {
        let (mut s, dir) = assembled("export");
        run(&mut s, "file.export_assembly", Value::Null);
        let e = s.files.export.clone().unwrap();
        assert_eq!(e.format, cad_protocol::methods::part::ExportFormat::Step);
        assert_eq!(
            try_run(&mut s, "part.export_option", json!({ "format": "stl" })),
            Err(cad_words::Text::from(crate::export::ASSEMBLY_STEP_ONLY))
        );
        let out = dir.join("Asm.step");
        run_said(&mut s, "part.export_run", json!({ "path": out }));
        assert!(out.exists());
        assert!(status(&s).starts_with("Exported"), "{}", status(&s));
    }

    /// What is selected, as `object` or `object.element`.
    fn selected(s: &AppState) -> BTreeSet<String> {
        s.active()
            .unwrap()
            .selection
            .items
            .iter()
            .map(|i| match &i.element {
                Some(e) => format!("{}.{}", i.object, e),
                None => i.object.to_string(),
            })
            .collect()
    }

    /// A click on a component's element in the view, as the viewport sends
    /// it, with the gesture its keys make.
    fn view_click(s: &mut AppState, object: &str, element: &str, gesture: &str, shift: bool) {
        run(
            s,
            "selection.set",
            json!({
                "object": object,
                "element": element,
                "extend": shift,
                "gesture": gesture,
                "clicks": 1,
                "view": true,
            }),
        );
    }

    /// The selection filter and the selection grammar work in an assembly as
    /// in a part: its keys run;
    /// with Bodies alone a face stands for its component, a click selecting
    /// it whole and Shift taking it out again, the hover lighting it whole
    /// and the Mate tool taking it whole; ⌘ takes the component whole, or
    /// with Faces alone its faces; the selection changes to the component
    /// and back to its faces; a box with Edges alone takes edges.
    #[test]
    fn the_filter_and_the_gestures_work_in_an_assembly() {
        use cad_render::scene::Highlight;
        use cad_tools::{Filter, FilterKind};
        let (mut s, _) = assembled("filter");
        run(&mut s, "selection.clear", Value::Null);
        assert_eq!(s.key_command("4").as_deref(), Some("selection.bodies_only"));
        assert_eq!(
            s.key_command("alt-3").as_deref(),
            Some("selection.to_faces")
        );
        assert!(crate::part_panels::free_select_pane_shows(&s));
        run(&mut s, "selection.bodies_only", Value::Null);
        let d = s.active().unwrap();
        let face = ElementName("Face6".into());
        assert_eq!(
            d.face_stands_for_component(&"Block".into(), &face),
            Some("Block".into())
        );
        view_click(&mut s, "Block", "Face6", "one", false);
        assert_eq!(selected(&s), BTreeSet::from(["Block".to_owned()]));
        view_click(&mut s, "Block", "Face6", "one", true);
        assert!(selected(&s).is_empty(), "Shift takes it out");
        // the hover lights it whole while the pointer is on it
        assert!(s.set_hover_pick(Some(crate::app_state::ModelPick::Element(
            "Block".into(),
            face.clone()
        ))));
        let lit = |s: &mut AppState, n: &str| {
            let d = s.active_mut().unwrap();
            sync_scene(d);
            d.scene
                .objects
                .iter()
                .find(|o| o.name.as_str() == n)
                .map(|o| o.highlight)
        };
        assert_eq!(lit(&mut s, "Block"), Some(Highlight::Preselected));
        assert_eq!(lit(&mut s, "Plate"), Some(Highlight::None));
        s.set_hover_pick(None);
        assert_eq!(lit(&mut s, "Block"), Some(Highlight::None), "and not after");
        // the Mate tool takes it whole
        run(&mut s, "assembly.mate", Value::Null);
        view_click(&mut s, "Block", "Face6", "one", false);
        let picks = s.mate_tool().unwrap().picks.clone();
        assert_eq!(picks.len(), 1);
        assert_eq!(picks[0].component, ObjectName::from("Block"));
        assert!(picks[0].element.as_str().is_empty(), "{:?}", picks[0]);
        run(&mut s, "mate.cancel", Value::Null);
        // ⌘ with every kind: the component whole; with Faces alone its faces
        run(&mut s, "selection.every_kind", Value::Null);
        view_click(&mut s, "Plate", "Face6", "whole", false);
        assert_eq!(selected(&s), BTreeSet::from(["Plate".to_owned()]));
        run(&mut s, "selection.faces_only", Value::Null);
        view_click(&mut s, "Plate", "Face6", "whole", false);
        let faces = selected(&s);
        assert!(
            faces.len() > 1
                && faces.contains("Plate.Face6")
                && faces.iter().all(|f| f.starts_with("Plate.Face")),
            "{faces:?}"
        );
        // changed to the component, and back to its faces
        run(&mut s, "selection.to_bodies", Value::Null);
        assert_eq!(selected(&s), BTreeSet::from(["Plate".to_owned()]));
        run(&mut s, "selection.to_faces", Value::Null);
        assert_eq!(selected(&s), faces);
        // a box with Edges alone: edges, never a component
        run(&mut s, "selection.edges_only", Value::Null);
        assert_eq!(
            s.active().unwrap().filter_in_effect(),
            Filter::only(FilterKind::Edges)
        );
        sync_scene(s.active_mut().unwrap());
        let (w, h) = (1600.0, 900.0);
        let items = s.box_items((1.0, 1.0), (w - 1.0, h - 1.0), w, h);
        assert!(
            !items.is_empty()
                && items.iter().all(|i| i
                    .element
                    .as_ref()
                    .is_some_and(|e| e.as_str().starts_with("Edge"))),
            "{items:?}"
        );
    }
}

/// Why a part splits into nothing: none of its bodies is
/// its own part.
fn none_own(part: &str) -> cad_words::Text {
    words::none_of_part_s_bodies_is(part)
}
