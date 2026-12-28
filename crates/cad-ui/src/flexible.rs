//! Sub-assemblies used flexibly (`cad_core::assembly::flexible`), in the app:
//! what is taken hold of inside one, and how one shows while its insides are
//! not where its mesh has them. GPUI-free.
//!
//! The mesh of a flexible use is of its insides where they are
//! (`assembly_edit::mesh_key`), so once they move it is another, which the
//! engine makes when they stand. Until that is here the last one draws, what
//! moved since left out of it and drawn beside it from the same mesh, each
//! where it is now: a step of a drag changes only where those are put.

use crate::app_state::OpenDocument;
use crate::assembly_edit::{AssemblyView, InnerPick, mesh_key};
use cad_core::assembly::{self as asm, Assembly, Component, InnerComponent, Placement};
use cad_core::ids::ObjectName;
use cad_protocol::attachments::TessellatedShape;
use cad_render::scene::{RenderObject, Scene};
use glam::DVec3;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// What the scene calls a part drawn beside the mesh it is out of.
pub const PREFIX: &str = "~inside:";

/// The mesh a flexible use was last drawn from, and where that has its insides.
#[derive(Clone, Debug)]
pub struct Drawn {
    key: String,
    inner: Vec<InnerComponent>,
}

/// Bodies of a mesh, by their order in it, and how they lie from where it has
/// them.
pub type Apart = Vec<(Range<usize>, Placement)>;

/// Which mesh `c` draws, `own` being the one of its insides as they are, and
/// what of that lies elsewhere now. None: nothing to draw it from yet.
pub fn drawn_from(v: &mut AssemblyView, c: &Component, own: String) -> Option<(String, Apart)> {
    let inner = match c.sub.as_deref() {
        Some(inner) if c.part.flexible.is_some() => inner,
        _ => return Some((own, vec![])),
    };
    if v.meshes.contains_key(&own) {
        if v.inside_drawn.get(&c.name).is_none_or(|d| d.key != own) {
            let now = Drawn {
                key: own.clone(),
                inner: inner.to_vec(),
            };
            v.inside_drawn.insert(c.name.clone(), now);
        }
        return Some((own, vec![]));
    }
    let was = v.inside_drawn.get(&c.name)?;
    if !v.meshes.contains_key(&was.key) || !asm::same_but_places(&was.inner, inner) {
        return None;
    }
    Some((was.key.clone(), asm::moved_inside(&was.inner, inner)))
}

/// The names of the bodies `apart` says, in `shape`.
pub fn names(shape: &TessellatedShape, apart: &Apart) -> Vec<ObjectName> {
    apart
        .iter()
        .flat_map(|(r, _)| shape.result.bodies.get(r.clone()).unwrap_or_default())
        .filter_map(|b| b.body.clone())
        .collect()
}

fn drawn_as(c: &Component, bodies: &Range<usize>) -> ObjectName {
    ObjectName(format!("{PREFIX}{}/{}", c.name, bodies.start))
}

/// What of `c` is drawn apart from the rest of it now: what the scene calls
/// each, the bodies in it, and where it is in the assembly.
pub fn apart_now(
    v: &AssemblyView,
    c: &Component,
) -> Vec<(ObjectName, BTreeSet<ObjectName>, Placement)> {
    let of = || {
        let was = v.inside_drawn.get(&c.name)?;
        let inner = c.sub.as_deref()?;
        let shape = v.meshes.get(&was.key).filter(|_| !v.apart.is_empty())?;
        let moved = asm::moved_inside(&was.inner, inner).into_iter();
        Some(
            moved
                .map(|(bodies, by)| {
                    let name = drawn_as(c, &bodies);
                    let names = names(shape, &vec![(bodies, by)]).into_iter().collect();
                    (name, names, c.placement.then(&by))
                })
                .filter(|(name, ..)| v.apart.contains_key(name))
                .collect(),
        )
    };
    of().unwrap_or_default()
}

/// Draws what is `apart` of `c`, whose object has just been set as it draws,
/// `hides` being what does not show of it, and `out` how far an exploded view
/// has it from where it is. What the scene calls each is added to `drawn`.
pub fn draw_apart(
    scene: &mut Scene,
    v: &mut AssemblyView,
    c: &Component,
    (key, generation): (&str, u64),
    apart: &Apart,
    (hides, looks): (&[ObjectName], Option<&crate::assembly_edit::Looks>),
    out: DVec3,
    drawn: &mut BTreeSet<ObjectName>,
) {
    let Some(mesh) = v.meshes.get(key).cloned() else {
        return;
    };
    let Some(whole) = scene.objects.iter().find(|o| o.name == c.name) else {
        return;
    };
    let (visible, see_through, faint_edges, highlight, face_looks) = (
        whole.visible,
        whole.see_through,
        whole.faint_edges,
        whole.highlight,
        whole.face_looks.clone(),
    );
    for (bodies, by) in apart {
        let name = drawn_as(c, bodies);
        let of = hides.iter().map(|h| h.as_str()).collect::<Vec<_>>();
        let shared = format!("{key}~{}..{}#{}", bodies.start, bodies.end, of.join(","));
        let made_of = (shared, generation);
        if v.apart.get(&name) != Some(&made_of) {
            let others = (mesh.result.bodies.iter().enumerate())
                .filter(|(k, _)| !bodies.contains(k))
                .filter_map(|(_, b)| b.body.clone())
                .chain(hides.iter().cloned())
                .collect();
            scene.upsert_shared_hiding(&name, &mesh, others);
            v.apart.insert(name.clone(), made_of.clone());
        }
        if let Some(o) = scene.get_mut(&name) {
            let at = glam::DMat4::from_translation(out) * c.placement.then(by).matrix();
            o.transform = at.as_mat4().to_cols_array_2d();
            o.visible = visible;
            o.see_through = see_through;
            o.faint_edges = faint_edges;
            o.highlight = highlight;
            o.shared = Some(made_of);
            o.face_looks = face_looks.clone();
            o.group_looks = looks_of(o, looks);
        }
        drawn.insert(name);
    }
}

fn looks_of(
    o: &RenderObject,
    looks: Option<&crate::assembly_edit::Looks>,
) -> Vec<Option<cad_render::looks::LookParams>> {
    let Some(looks) = looks else {
        return vec![];
    };
    (o.mesh.group_bodies.iter())
        .map(|g| g.as_ref().and_then(|g| looks.get(g).copied().flatten()))
        .collect()
}

/// The meshes asked for on `v` of flexible uses whose insides are drawn apart,
/// those not asked for yet; none while something is being moved.
pub fn to_ask(a: &Assembly, v: &mut AssemblyView) -> bool {
    if v.apart.is_empty() {
        v.insides_asked.clear();
        return false;
    }
    if v.drag.is_some() || v.grab.is_some() || v.meshes_coming {
        return false;
    }
    let wanted: BTreeSet<String> = (a.components.iter())
        .filter(|c| c.part.flexible.is_some() && !c.part.missing)
        .map(mesh_key)
        .filter(|k| !v.meshes.contains_key(k))
        .collect();
    let new = !wanted.is_subset(&v.insides_asked);
    v.insides_asked = wanted;
    new
}

/// What moves inside each flexible use as the assembly has it now: the elements
/// of one where that changed are asked for again, being in the frame of what
/// they are on.
pub fn notice_movers(a: &Assembly, v: &mut AssemblyView) {
    let flexible = |c: &&Component| c.part.flexible.is_some();
    if v.movers.is_empty() && !a.components.iter().any(|c| flexible(&c)) {
        return;
    }
    let now: BTreeMap<ObjectName, Vec<Vec<ObjectName>>> = (a.components.iter())
        .filter(flexible)
        .filter_map(|c| {
            let joints = a.parts.get(&c.part.key())?.joints.as_ref()?;
            Some((c.name.clone(), joints.paths()))
        })
        .collect();
    if now == v.movers {
        return;
    }
    let same = |c: &ObjectName| now.get(c) == v.movers.get(c);
    v.entities.retain(|r, _| same(&r.component));
    v.entities_asked.retain(|r| same(&r.component));
    v.entities_within.retain(|r, _| same(&r.component));
    v.movers = now;
}

/// Which of what is inside a flexible use a drag of `element`, one of its mesh,
/// takes hold of, by its path there; empty: the use itself.
pub fn taken(
    d: &OpenDocument,
    component: &ObjectName,
    element: &cad_core::ids::ElementName,
) -> Vec<ObjectName> {
    let is = |a: &Assembly| {
        a.component(component)
            .is_some_and(|c| c.part.flexible.is_some())
    };
    if !d.state.assembly.as_ref().is_some_and(is) {
        return vec![];
    }
    crate::assembly_state::inner_under(d, component, element)
        .map(|(pick, _)| loose(d, &pick))
        .unwrap_or_default()
}

/// [`taken`], of something picked inside a component.
pub fn loose(d: &OpenDocument, pick: &InnerPick) -> Vec<ObjectName> {
    let of = || {
        let a = d.state.assembly.as_ref()?;
        let k = (a.components.iter()).position(|c| c.name == pick.component)?;
        a.components[k].part.flexible.as_ref()?;
        Some(a.bodies().held_by(k, &pick.item.path).to_vec())
    };
    of().unwrap_or_default()
}

/// What of an assembly those using it are told changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    /// Each component's label, mesh, place, and whether it is out of it.
    components: Vec<(String, String, Placement, bool, bool)>,
    mates: Vec<asm::Mate>,
}

impl Told {
    pub fn of(a: &Assembly) -> Told {
        Told {
            components: (a.components.iter())
                .map(|c| {
                    let key = mesh_key(c);
                    (c.label.clone(), key, c.placement, c.fixed, c.out())
                })
                .collect(),
            // what it is at follows from where its components are
            mates: (a.mates.iter())
                .map(|m| asm::Mate {
                    value: None,
                    status: Default::default(),
                    ..m.clone()
                })
                .collect(),
        }
    }
}

/// What inside a flexible use Move and Rotate Component have hold of, and where
/// it is in the assembly.
pub fn handled(d: &OpenDocument) -> Option<(ObjectName, Vec<ObjectName>, Placement)> {
    let v = d.assembly.as_ref()?;
    let (component, within) = v.transform.as_ref()?.inside.clone()?;
    // let go as something else is selected
    let [pick] = v.inner_picks.as_slice() else {
        return None;
    };
    if pick.component != component || !d.selection.items.is_empty() {
        return None;
    }
    let at = d
        .state
        .assembly
        .as_ref()?
        .place_within(&component, &within)?;
    Some((component, within, at))
}

/// The box round what is `within` a component as its mesh has it, in its own
/// frame's axes there: the corners' ends, and where it is in the component in
/// that mesh.
pub fn box_within(
    v: &AssemblyView,
    c: &Component,
    within: &[ObjectName],
) -> Option<([DVec3; 2], Placement)> {
    let drawn = v.inside_drawn.get(&c.name)?;
    let boxes = crate::exploded::boxes_by_key(v, &drawn.key)?;
    let shape = v.meshes.get(&drawn.key)?;
    let item = asm::HiddenItem {
        path: within.to_vec(),
        body: None,
    };
    let range = asm::item_bodies(c, &item)?;
    let around = (shape.result.bodies.get(range)?.iter())
        .filter_map(|b| boxes.get(b.body.as_ref()?).copied())
        .reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])])?;
    Some((around, asm::place_in(&drawn.inner, within)?))
}

/// The middle of what is `within` a component, in its own frame.
pub fn middle_within(d: &OpenDocument, component: &ObjectName, within: &[ObjectName]) -> DVec3 {
    let of = || {
        let c = d.state.assembly.as_ref()?.component(component)?;
        let ([lo, hi], at) = box_within(d.assembly.as_ref()?, c, within)?;
        Some(at.inverse().point((lo + hi) / 2.0))
    };
    of().unwrap_or(DVec3::ZERO)
}

/// Where the riders of `a`'s flexible uses are after a step of a drag, written
/// to each use's insides, a pattern's copies of one as it is.
pub fn put_insides(a: &mut Assembly, bodies: &asm::Bodies, placements: &[Placement]) {
    if bodies.riders.is_empty() {
        return;
    }
    let mut changed: BTreeSet<usize> = BTreeSet::new();
    for (k, path, at) in bodies.seats(placements) {
        if let Some(inner) = a.components.get_mut(k).and_then(|c| c.sub.as_deref_mut()) {
            asm::put_inner(inner, path, at);
            changed.insert(k);
        }
    }
    for k in changed {
        let (seed, sub) = (a.components[k].name.clone(), a.components[k].sub.clone());
        for c in &mut a.components {
            if c.pattern.as_ref().is_some_and(|x| x.seed == seed) {
                c.sub = sub.clone();
            }
        }
    }
}
