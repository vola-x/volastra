//! Move/Copy's preview, drawn by the app: the bodies it
//! moves, from the meshes the view already has, placed by the transform
//! its values say (`feature_move::placement`), a copy each for Copy × n;
//! at once as values are typed or dragged, with nothing asked of the
//! kernel, which builds once, on OK. The bodies moved are hidden where
//! they were (a copy leaves them, and is see-through, tinted as what the
//! tool makes, as a pattern's copies are).
//! Each body's mesh is cut out of the part's once, all the bodies picked
//! at a time in one pass, and kept while the part's mesh is the same;
//! then only their transforms change, and only when the values do
//! (every body cut again from the whole part on each
//! pick took a second a pick on a big part, and every frame walked every
//! moved body). Faces and edges moved on their body are
//! the engine's to preview, the faces round them following: only their
//! boxes are worked out here, once each, for the gizmo's place and pivot.
//! GPUI-free; the viewport calls `sync` every frame.

use crate::app_state::OpenDocument;
use crate::feature_edit::FeatureTool;
use crate::feature_ops::{Op, OpKind};
use cad_core::ids::{ElementName, ObjectName};
use cad_protocol::attachments::TessellatedShape;
use cad_protocol::methods::feature::ElementRef;
use cad_render::MeshData;
use cad_theme::{Rgba, Theme};
use glam::{DAffine3, DMat4, DVec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// The scene objects it draws are named so.
const PREFIX: &str = "cad-move:";

/// Whether scene object `name` is one it draws: a body shown moved.
pub fn is_preview(name: &ObjectName) -> bool {
    name.as_str().starts_with(PREFIX)
}

/// At most this many bodies drawn moved (bodies × copies): a pattern of
/// hundreds is the kernel's to build, not the view's to preview.
pub const MAX_SHOWN: usize = 400;

/// What it drew last, and the meshes it draws from.
#[derive(Clone, Debug, Default)]
pub struct MovePreview {
    /// The part's mesh the bodies were cut from: held, so it is that
    /// mesh while it is held, whatever comes after it.
    source: Option<Arc<TessellatedShape>>,
    /// Each body cut out of it so far, and the number its GPU copy goes
    /// by (`RenderObject::shared`): one picked again is not cut or
    /// uploaded again.
    cut: HashMap<ObjectName, (MeshData, u64)>,
    /// The part and the bodies drawn now.
    key: Option<(ObjectName, Vec<ObjectName>)>,
    /// The middle of the bodies as they were (the gizmo's place).
    pub middle: Option<DVec3>,
    /// Each body's box as it was, from its mesh: what Rotate's pivot is
    /// worked out from.
    boxes: HashMap<ObjectName, (DVec3, DVec3)>,
    /// Each face's or edge's box moved on its body, from the mesh as it was
    /// when it was picked: kept while the engine's
    /// preview shows it moved.
    face_boxes: HashMap<ElementRef, (DVec3, DVec3)>,
    /// The scene's objects it shows now.
    shown: Vec<ObjectName>,
    /// The transforms drawn last, one per step.
    pub steps: Vec<DAffine3>,
    /// How what it shows was drawn last: the copies' tint and whether
    /// they copy, and, moved, the body lit apart and the one under the
    /// pointer; with `steps`, all an unchanged frame needs to know.
    drawn: Option<Drawn>,
}

/// How what it shows was drawn (`MovePreview::drawn`).
#[derive(Clone, Debug, PartialEq)]
struct Drawn {
    tint: Option<Rgba>,
    copy: bool,
    chosen: Option<ObjectName>,
    hovered: Option<ObjectName>,
}

/// What to draw: the part, the bodies, each step's transform (none while
/// it moves nothing, or what it goes by is not known yet) and whether it
/// copies.
struct Wanted {
    part: ObjectName,
    /// Each body by the name the tool holds it by and the name the mesh
    /// gives it ([`in_mesh`]).
    bodies: Vec<(ObjectName, ObjectName)>,
    /// Faces and edges moved on their body.
    faces: Vec<ElementRef>,
    steps: Option<Vec<DAffine3>>,
    copy: bool,
    /// Measured on the part before the feature (`pick_shape`), not on what
    /// the view shows: an edit the engine previews, a Move Face's or a
    /// Scale's, shows them where the feature put them.
    before: bool,
}

fn wanted(d: &OpenDocument) -> Option<Wanted> {
    let t = d.feature_tool.as_ref()?;
    let b = t.op.as_ref().and_then(Op::bodies)?;
    let scale = b.kind == OpKind::Scale;
    if !(scale || b.kind == OpKind::MoveBodies) || !b.picked() || t.waiting() {
        return None;
    }
    // faces and edges moved on their body: the engine's preview, their
    // boxes only measured; an edit's on the part before
    // it, whatever the view shows (`sync`)
    if b.on_faces {
        return Some(Wanted {
            part: t.body.clone(),
            bodies: vec![],
            faces: b.faces.clone(),
            steps: None,
            copy: false,
            before: t.editing.is_some(),
        });
    }
    // Scale's preview is the engine's: its bodies only measured, for its
    // gizmo's pivot, an edit's on the part before it
    if scale {
        return Some(Wanted {
            part: t.body.clone(),
            bodies: in_mesh(t, &b.bodies),
            faces: vec![],
            steps: None,
            copy: false,
            before: t.editing.is_some(),
        });
    }
    // an edit shows the part before it first (`EditBefore`): until then
    // the view still has the bodies where the feature put them
    if t.editing.is_some() && !d.tool_shown {
        return None;
    }
    let m = &b.moving;
    let n = if m.copy { m.count.max(1) } else { 1 };
    let steps = (!crate::feature_move::moves_nothing(t, m))
        .then(|| {
            (1..=n)
                .map(|k| crate::feature_move::placement(m, t.value, k))
                .collect::<Option<Vec<_>>>()
        })
        .flatten();
    Some(Wanted {
        part: t.body.clone(),
        bodies: in_mesh(t, &b.bodies),
        faces: vec![],
        steps,
        copy: m.copy,
        before: false,
    })
}

/// Each of `bodies` (as the tool's box holds them) with the name the mesh
/// of the part before the feature gives it, which the engine says beside it
/// in an edit (`PlacedRef::body`): a body an earlier feature changed is
/// that feature's there, not its own lasting id, and was neither cut out
/// nor measured, so an edited Move/Copy showed no gizmo.
/// The same name where the engine says none (a tool being made, whose
/// clicks name bodies as the mesh does).
fn in_mesh(t: &FeatureTool, bodies: &[ObjectName]) -> Vec<(ObjectName, ObjectName)> {
    bodies
        .iter()
        .map(|b| {
            let shown = t
                .placed
                .iter()
                .find(|r| &r.element.object == b && r.element.element.as_str().is_empty())
                .and_then(|r| r.body.clone())
                .unwrap_or_else(|| b.clone());
            (b.clone(), shown)
        })
        .collect()
}

/// The box round `element` (a face or an edge) of `shape`, as its mesh
/// has it.
fn element_box(shape: &TessellatedShape, element: &ElementName) -> Option<(DVec3, DVec3)> {
    let r = &shape.result;
    let at = |p: &[f32; 3]| DVec3::from(p.map(f64::from));
    let points: Vec<DVec3> = if let Some(f) = r.faces.iter().find(|f| &f.element == element) {
        let (a, n) = (f.start as usize, f.count as usize);
        shape
            .indices
            .get(a..a + n)?
            .iter()
            .filter_map(|i| shape.positions.get(*i as usize).map(at))
            .collect()
    } else {
        let e = r.edges.iter().find(|e| &e.element == element)?;
        let (a, n) = (e.start as usize, e.count as usize);
        shape.edge_positions.get(a..a + n)?.iter().map(at).collect()
    };
    let first = *points.first()?;
    Some(
        points
            .iter()
            .fold((first, first), |(lo, hi), q| (lo.min(*q), hi.max(*q))),
    )
}

/// The bodies hidden where they were while they show moved, by the names
/// the part's mesh gives them (what the scene hides).
pub fn hidden(d: &OpenDocument) -> Vec<ObjectName> {
    moved(d).into_iter().map(|(_, shown)| shown).collect()
}

/// [`hidden`]'s bodies by the names the tool holds them by (what it lights).
pub fn moved_picks(d: &OpenDocument) -> Vec<ObjectName> {
    moved(d).into_iter().map(|(tool, _)| tool).collect()
}

/// The bodies showing moved, not copied: each by the tool's name and the
/// mesh's.
fn moved(d: &OpenDocument) -> Vec<(ObjectName, ObjectName)> {
    match wanted(d) {
        Some(w) if !w.copy && w.steps.is_some() && d.scene.source(&w.part).is_some() => w.bodies,
        _ => vec![],
    }
}

/// The name of a body's `k`th step (from 1) in the scene.
fn step_name(body: &ObjectName, k: usize) -> ObjectName {
    ObjectName::from(format!("{PREFIX}{body}#{k}").as_str())
}

/// The body a scene object draws moved, if it is one of a Move's (not a
/// copy's): what a click on it, or the pointer over it, is. The tool's pick, lit and taken out where the
/// view shows it, never where it was, where it is hidden.
pub fn body_shown(d: &OpenDocument, object: &ObjectName) -> Option<ObjectName> {
    let body = object.as_str().strip_prefix(PREFIX)?;
    let (body, _) = body.rsplit_once('#')?;
    let body = ObjectName::from(body);
    moved(d).iter().any(|(b, _)| *b == body).then_some(body)
}

/// Brings the scene's moved bodies in line with the tool, every frame;
/// whether what shows moved.
pub fn sync(d: &mut OpenDocument, theme: &Theme) -> bool {
    let Some(w) = wanted(d) else {
        clear(d);
        return false;
    };
    // an edit the engine previews: its picks measured on the part before
    // it, once that comes
    let source = match w.before {
        true => d.pick_shape.clone(),
        false => d.scene.source_shared(&w.part),
    };
    let Some(source) = source else {
        clear(d);
        return false;
    };
    let p = &mut d.move_preview;
    // a new mesh of the part: every body cut from it again. Each keeps its
    // box where the new mesh leaves it out: a Scale's preview in place shows
    // the bodies it scales apart from the part
    if !p.source.as_ref().is_some_and(|s| Arc::ptr_eq(s, &source)) {
        p.cut.clear();
        p.source = Some(source.clone());
        p.key = None;
        for name in std::mem::take(&mut p.shown) {
            d.scene.remove(&name);
        }
    }
    let p = &mut d.move_preview;
    // the bodies picked and not cut yet, all in one pass
    let missing: HashSet<&ObjectName> = w
        .bodies
        .iter()
        .map(|(_, shown)| shown)
        .filter(|b| !p.cut.contains_key(*b))
        .collect();
    if !missing.is_empty() {
        // new meshes, never mistaken for an earlier tool's on the GPU
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let mut found = HashSet::new();
        for (name, mut mesh) in MeshData::bodies_where(&source, &|b| missing.contains(b)) {
            mesh.vertices.clear();
            mesh.one_group(&name);
            if !mesh.indices.is_empty() {
                p.boxes.insert(
                    name.clone(),
                    (
                        DVec3::from(mesh.bbox[0].map(f64::from)),
                        DVec3::from(mesh.bbox[1].map(f64::from)),
                    ),
                );
            }
            let generation = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            found.insert(name.clone());
            p.cut.insert(name, (mesh, generation));
        }
        // one the mesh has nothing of: nothing to draw, not cut again
        for b in missing.into_iter().filter(|b| !found.contains(*b)) {
            p.cut.insert(b.clone(), (MeshData::default(), 0));
        }
    }
    // each face or edge picked and not measured yet, as the mesh has it
    // now: kept as it was while the preview shows it moved. An edit's on
    // the part before it (`pick_shape`, as its picks are named), once that
    // comes: the view shows them where the feature put them
    let unmeasured: Vec<ElementRef> = w
        .faces
        .iter()
        .filter(|r| !p.face_boxes.contains_key(*r))
        .cloned()
        .collect();
    let mut measured = false;
    for r in unmeasured {
        let found = if w.before {
            element_box(&source, &r.element)
        } else {
            let points = d.element_points(&r.object, std::slice::from_ref(&r.element));
            points.first().map(|first| {
                points
                    .iter()
                    .fold((*first, *first), |(lo, hi), q| (lo.min(*q), hi.max(*q)))
            })
        };
        if let Some(found) = found {
            d.move_preview.face_boxes.insert(r, found);
            measured = true;
        }
    }
    let p = &mut d.move_preview;
    // faces picked: the key names them too
    let key = (
        w.part.clone(),
        w.bodies
            .iter()
            .map(|(_, shown)| shown.clone())
            .chain(
                w.faces
                    .iter()
                    .map(|r| ObjectName::from(format!("{}#{}", r.object, r.element).as_str())),
            )
            .collect::<Vec<_>>(),
    );
    let picked_anew = p.key.as_ref() != Some(&key);
    if picked_anew || measured {
        let mut lo = DVec3::splat(f64::MAX);
        let mut hi = DVec3::splat(f64::MIN);
        let boxes = w
            .bodies
            .iter()
            .filter_map(|(_, shown)| p.boxes.get(shown))
            .chain(w.faces.iter().filter_map(|r| p.face_boxes.get(r)));
        for (l, h) in boxes {
            lo = lo.min(*l);
            hi = hi.max(*h);
        }
        // none boxed (none in the view yet): the middle as it was
        if lo.x <= hi.x {
            p.middle = Some((lo + hi) * 0.5);
        }
        p.key = Some(key);
    }
    // the axes and the pivot its values go by, as the view has the part
    // now, then where they put the bodies
    refresh_frame(d);
    let Some(steps) = wanted(d).and_then(|w| w.steps) else {
        // nothing moves yet: the bodies show where they are
        for name in std::mem::take(&mut d.move_preview.shown) {
            d.scene.remove(&name);
        }
        let moved = !d.move_preview.steps.is_empty();
        d.move_preview.steps.clear();
        d.move_preview.drawn = None;
        return moved;
    };
    let created = theme.cad.face_created;
    let tint = w
        .copy
        .then(|| theme.cad.face.mix(created.with_alpha(1.0), created.a));
    // moved, not copied: the tool's picks are what shows moved, lit as a
    // tool lights its picks (`tool_lit`), the entry selected in its box
    // more strongly, the one under the pointer lit whole, and taking the
    // clicks they would where they were
    let chosen = d
        .feature_tool
        .as_ref()
        .and_then(|t| t.contract.as_ref())
        .and_then(|on| on.selected.as_ref())
        .map(|(_, at)| at.object.clone())
        .filter(|_| !w.copy);
    let pointed = d.feature_tool.as_ref().and_then(|t| {
        let picks = t.contract.as_ref()?;
        let picks = picks.pointed_picks(&crate::tool_bind::options_of(t));
        Some(picks.first()?.at.object.clone())
    });
    let hovered = pointed
        .or_else(|| {
            let (o, _) = d.hover_element.as_ref()?;
            body_shown(d, o)
        })
        .filter(|_| !w.copy);
    let drawn = Drawn {
        tint,
        copy: w.copy,
        chosen,
        hovered,
    };
    let selected = theme.cad.face_selected;
    let lit = |strength: f32| {
        theme
            .cad
            .face
            .mix(selected.with_alpha(1.0), selected.a * strength)
    };
    let p = &d.move_preview;
    // nothing changed since the last frame (the scene still has what it
    // drew): nothing to do
    let still = |o: &&cad_render::RenderObject| o.name.as_str().starts_with(PREFIX);
    if !picked_anew
        && p.steps == steps
        && p.drawn.as_ref() == Some(&drawn)
        && d.scene.objects.iter().filter(still).count() == p.shown.len()
    {
        return false;
    }
    let mut names = Vec::new();
    // the scene's objects by name, found once, not searched for each
    let mut at: HashMap<ObjectName, usize> = d
        .scene
        .objects
        .iter()
        .enumerate()
        .filter(|(_, o)| o.name.as_str().starts_with(PREFIX))
        .map(|(i, o)| (o.name.clone(), i))
        .collect();
    'all: for (body, shown) in &w.bodies {
        let Some((mesh, generation)) = d.move_preview.cut.get(shown) else {
            continue;
        };
        if mesh.indices.is_empty() {
            continue;
        }
        for (k, step) in steps.iter().enumerate() {
            if names.len() >= MAX_SHOWN {
                break 'all;
            }
            let name = step_name(body, k + 1);
            let i = match at.get(&name) {
                Some(&i) => i,
                None => {
                    let o = d.scene.upsert_mesh(&name, mesh.clone());
                    // one copy on the GPU for every step of a body
                    o.shared = Some((format!("{PREFIX}{body}"), *generation));
                    let i = d.scene.objects.len() - 1;
                    at.insert(name.clone(), i);
                    i
                }
            };
            let o = &mut d.scene.objects[i];
            o.transform = DMat4::from(*step).as_mat4().to_cols_array_2d();
            o.color = if w.copy {
                tint
            } else if drawn.chosen.as_ref() == Some(body) {
                Some(lit(1.0))
            } else {
                Some(lit(0.45))
            };
            // a copy is see-through, as what any tool adds: drawn over
            // the body it copies where the two meet, the two would
            // fight for the same pixels; moved, the one under the
            // pointer lit whole
            o.highlight = if w.copy {
                cad_render::scene::Highlight::Preview
            } else if drawn.hovered.as_ref() == Some(body) {
                cad_render::scene::Highlight::Preselected
            } else {
                cad_render::scene::Highlight::None
            };
            // moved, it picks as itself, one face (`body_shown`); a copy
            // picks as nothing
            let id = if w.copy {
                0
            } else {
                cad_render::PickId::element(o.slot, cad_core::ids::ElementKind::Face, 1).encode()
            };
            if o.mesh.pick_ids.first() != Some(&id) {
                let mesh = std::sync::Arc::make_mut(&mut o.mesh);
                mesh.pick_ids.fill(id);
                mesh.edges.pick_ids.fill(id);
            }
            o.visible = true;
            names.push(name);
        }
    }
    let keep: HashSet<&ObjectName> = names.iter().collect();
    for gone in d.move_preview.shown.iter().filter(|n| !keep.contains(n)) {
        d.scene.remove(gone);
    }
    let p = &mut d.move_preview;
    p.shown = names;
    p.drawn = Some(drawn);
    let moved = p.steps != steps;
    p.steps = steps;
    moved
}

/// A Move/Copy's or a Scale's axes (Orientation) and its pivot among its
/// bodies, worked out from the planes, the engine's places and the bodies'
/// boxes (Scale's for its gizmo).
fn refresh_frame(d: &mut OpenDocument) {
    use crate::feature_bodyops::ScaleAbout;
    use crate::feature_move::BodyPivot;
    let world = cad_render::gizmo::Gizmo::WORLD;
    let Some(b) = d
        .feature_tool
        .as_ref()
        .and_then(|t| t.op.as_ref())
        .and_then(Op::bodies)
        .filter(|b| matches!(b.kind, OpKind::MoveBodies | OpKind::Scale))
    else {
        return;
    };
    // faces and edges moved on their body: theirs
    let mut boxes: Vec<(DVec3, DVec3)> = if b.on_faces {
        b.faces
            .iter()
            .filter_map(|r| d.move_preview.face_boxes.get(r).copied())
            .collect()
    } else {
        let t = d.feature_tool.as_ref().expect("its op is the tool's");
        in_mesh(t, &b.bodies)
            .iter()
            .filter_map(|(_, shown)| d.move_preview.boxes.get(shown).copied())
            .collect()
    };
    // the Curves' curves carried with the bodies are
    // among what it turns about, first, so the active one stays a body
    if b.kind == OpKind::MoveBodies
        && !b.on_faces
        && let Some(c) = d.carried.as_ref().and_then(|c| c.bounds)
    {
        boxes.insert(0, c);
    }
    let (axes, pivot_at) = if b.kind == OpKind::Scale {
        let s = &b.scaling;
        let line = s
            .line
            .filter(|_| s.about == ScaleAbout::Line)
            .and_then(|[a, b]| Some((a, (b - a).try_normalize()?)));
        let axes = match line {
            Some((_, d)) if !s.uniform => crate::feature_bodyops::axes_along(d),
            _ if s.on_plane && !s.uniform => frame_axes(d, s.frame.as_ref(), None),
            _ => world,
        };
        let among = |p: BodyPivot| crate::feature_move::pivot_among(p, &boxes);
        let pivot_at = match s.about {
            ScaleAbout::Bbox => among(BodyPivot::Bbox),
            ScaleAbout::Median => among(BodyPivot::Median),
            ScaleAbout::Active => among(BodyPivot::Active),
            ScaleAbout::Origin => Some(DVec3::ZERO),
            ScaleAbout::Point => s.point.as_ref().and_then(|p| d.point_of(p)),
            ScaleAbout::Line => line.map(|(a, _)| a),
            // each about its own: the gizmo at their middle
            ScaleAbout::Centroid => d.move_preview.middle,
        };
        (axes, pivot_at)
    } else {
        let m = &b.moving;
        let axes = if m.on_plane {
            frame_axes(d, m.frame.as_ref(), Some(m))
        } else {
            world
        };
        (axes, crate::feature_move::pivot_among(m.pivot, &boxes))
    };
    if let Some(Op::Bodies(b)) = d.feature_tool.as_mut().and_then(|t| t.op.as_mut()) {
        if b.kind == OpKind::Scale {
            b.scaling.axes = axes;
            b.scaling.pivot_at = pivot_at;
        } else {
            b.moving.axes = axes;
            b.moving.pivot_at = pivot_at;
        }
    }
}

/// The X, Y and normal of the plane `frame` a Move/Copy's or a Scale's
/// axes go along: a plane's own, a flat face's from its normal as the
/// engine placed it for a Move/Copy (`m`); none, the Top Plane's.
fn frame_axes(
    d: &OpenDocument,
    frame: Option<&cad_protocol::methods::feature::ElementRef>,
    m: Option<&crate::feature_move::Moving>,
) -> [DVec3; 3] {
    let world = cad_render::gizmo::Gizmo::WORLD;
    let Some(r) = frame else {
        return world;
    };
    if r.element.as_str().is_empty()
        && let Some([_, x, y, n]) = d.plane_frame(&r.object)
    {
        return [x, y, n];
    }
    m.and_then(|m| crate::feature_move::line_of(m, r))
        .map(|(_, n)| crate::transform_frame::plane_axes(n))
        .unwrap_or(world)
}

/// Nothing moved shows: the tool went, or has nothing to move yet.
fn clear(d: &mut OpenDocument) {
    let p = &mut d.move_preview;
    for name in std::mem::take(&mut p.shown) {
        d.scene.remove(&name);
    }
    if d.feature_tool.is_none() {
        *p = MovePreview::default();
    } else {
        p.steps.clear();
        p.drawn = None;
    }
}

/// Where its gizmo goes from: the bodies' middle as they were.
pub fn middle(d: &OpenDocument) -> Option<DVec3> {
    d.move_preview.middle
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LaunchOptions;
    use crate::app_state::AppState;
    use crate::feature_edit::{FeatureTool, Target};
    use crate::feature_ops::Op;
    use cad_core::ids::ElementName;
    use cad_protocol::attachments::TessellatedShape;
    use cad_protocol::methods::shape::{BodyElements, EdgeRange, FaceRange, TessellateResult};
    use cad_render::scene::Highlight;

    /// A part of two bodies, a triangle each: A at x 0..1, B at x 4..5.
    fn two_bodies() -> TessellatedShape {
        let face = |n: u32, body: &str| FaceRange {
            element: ElementName(format!("Face{n}")),
            start: (n - 1) * 3,
            count: 3,
            made_by: None,
            opens: None,
            body: Some(body.into()),
            kind: None,
        };
        let edge = |n: u32| EdgeRange {
            element: ElementName(format!("Edge{n}")),
            start: (n - 1) * 2,
            count: 2,
            made_by: None,
            kind: None,
        };
        TessellatedShape {
            positions: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [4.0, 0.0, 0.0],
                [5.0, 0.0, 0.0],
                [4.0, 1.0, 2.0],
            ]
            .into(),
            normals: vec![[0.0, 0.0, 1.0]; 6].into(),
            indices: vec![0, 1, 2, 3, 4, 5],
            edge_positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [4.0, 0.0, 0.0], [5.0, 0.0, 0.0]],
            vertex_positions: vec![[0.0; 3], [4.0, 0.0, 0.0]],
            result: TessellateResult {
                faces: vec![face(1, "A"), face(2, "B")],
                edges: vec![edge(1), edge(2)],
                vertex_count: 2,
                bbox: [[0.0; 3], [5.0, 1.0, 2.0]],
                shape_hash: None,
                bodies: ["A", "B"]
                    .map(|b| BodyElements {
                        body: Some(b.into()),
                        faces: 1,
                        edges: 1,
                        vertices: 1,
                    })
                    .to_vec(),
                attachments: vec![],
                pieces: vec![],
            },
        }
    }

    fn shown(d: &OpenDocument) -> Vec<&cad_render::RenderObject> {
        d.scene
            .objects
            .iter()
            .filter(|o| o.name.as_str().starts_with(PREFIX))
            .collect()
    }

    /// Move/Copy's preview: B cut out of the part and drawn
    /// where the values put it, hidden where it was; copies see-through,
    /// each a step further, B left where it is; all gone with the tool.
    #[test]
    fn the_bodies_show_where_the_values_put_them() {
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        let theme = s.theme.clone();
        let d = s.active_mut().unwrap();
        let part = d.state.part.as_ref().unwrap().name.clone();
        d.scene.upsert(&part, &two_bodies());
        let mut t = FeatureTool::start_op(
            OpKind::MoveBodies,
            part.clone(),
            Target::Op,
            0.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        if let Some(Op::Bodies(b)) = t.op.as_mut() {
            b.bodies = vec!["B".into()];
        }
        d.feature_tool = Some(t);
        // nothing typed: B where it is, the gizmo at its middle
        assert!(!sync(d, &theme));
        assert!(shown(d).is_empty() && hidden(d).is_empty());
        assert_eq!(middle(d), Some(DVec3::new(4.5, 0.5, 1.0)));
        // ΔX 10: B drawn 10 along, hidden where it was, lit as the tool's
        // pick and picking as itself where it shows
        d.feature_tool.as_mut().unwrap().value = 10.0;
        assert!(sync(d, &theme));
        assert_eq!(hidden(d), vec![ObjectName::from("B")]);
        let o = shown(d)[0];
        let m = glam::Mat4::from_cols_array_2d(&o.transform);
        assert_eq!(
            m.transform_point3(glam::Vec3::ZERO),
            glam::Vec3::new(10.0, 0.0, 0.0)
        );
        assert_eq!(o.mesh.indices.len(), 3);
        let itself =
            cad_render::PickId::element(o.slot, cad_core::ids::ElementKind::Face, 1).encode();
        assert!(o.mesh.pick_ids.iter().all(|id| *id == itself));
        assert!(o.color.is_some(), "lit as the tool's pick");
        assert_eq!(o.highlight, Highlight::None);
        assert_eq!(body_shown(d, &o.name), Some(ObjectName::from("B")));
        assert!(!sync(d, &theme), "nothing changed");
        // two copies: see-through, a step apart; B stays
        if let Some(Op::Bodies(b)) = d.feature_tool.as_mut().unwrap().op.as_mut() {
            b.moving.copy = true;
            b.moving.count = 2;
        }
        assert!(sync(d, &theme));
        let copies = shown(d);
        assert_eq!(copies.len(), 2);
        assert!(copies.iter().all(|o| o.highlight == Highlight::Preview));
        // a copy is what the tool makes: it picks as nothing
        assert!(
            copies
                .iter()
                .all(|o| o.mesh.pick_ids.iter().all(|id| *id == 0)
                    && body_shown(d, &o.name).is_none())
        );
        let second = glam::Mat4::from_cols_array_2d(&copies[1].transform);
        assert_eq!(second.transform_point3(glam::Vec3::ZERO).x, 20.0);
        assert!(hidden(d).is_empty());
        // Rotate 90 about Z through B's box's middle (Pivot Bbox): that point stays, one 1 along X goes 1 along Y
        if let Some(Op::Bodies(b)) = d.feature_tool.as_mut().unwrap().op.as_mut() {
            b.moving.copy = false;
            b.moving.how = crate::tool_words::BodyMove::Rotate;
        }
        d.feature_tool.as_mut().unwrap().value = 90.0;
        assert!(sync(d, &theme));
        let o = shown(d)[0];
        let m = glam::Mat4::from_cols_array_2d(&o.transform);
        let at = |p: [f32; 3]| m.transform_point3(glam::Vec3::from(p));
        assert!((at([4.5, 0.5, 1.0]) - glam::Vec3::new(4.5, 0.5, 1.0)).length() < 1e-5);
        assert!((at([5.5, 0.5, 1.0]) - glam::Vec3::new(4.5, 1.5, 1.0)).length() < 1e-5);
        // the tool gone, so is all of it
        d.feature_tool = None;
        sync(d, &theme);
        assert!(shown(d).is_empty() && middle(d).is_none());
    }
}
