//! Builders the naming tests share: a sketch of tagged curves, and each
//! operation the features make (extrude, boolean, refine, fillet, chamfer,
//! revolve, mirror), named through `cad_topo::name` exactly as
//! `cad-features` names them, so a test here reads like a feature
//! script without the model. Not a test file itself.

#![allow(dead_code)]

use cad_occt::{
    Boolean, Cancel, Curve3, Kind, boolean, chamfer, fillet_radii, make_faces, mirror_matrix,
    prism, refine, revolve, rotation_matrix, sketch_wires, transform, translation,
};
use cad_topo::{ElementId, NamedShape, Reference, Verdict, name, name_sketch, resolve};

pub const SKETCH: u64 = 1;
pub const EXTRUDE: u64 = 2;
pub const FEATURE: u64 = 3;

/// A curve with its lasting tag, as a sketch keeps it.
#[derive(Clone)]
pub struct Tagged(pub u64, pub Curve3);

pub fn line(tag: u64, a: [f64; 2], b: [f64; 2]) -> Tagged {
    Tagged(
        tag,
        Curve3 {
            kind: 0,
            start: [a[0], a[1], 0.0],
            end: [b[0], b[1], 0.0],
            ..Default::default()
        },
    )
}

pub fn circle(tag: u64, c: [f64; 2], r: f64) -> Tagged {
    Tagged(
        tag,
        Curve3 {
            kind: 1,
            centre: [c[0], c[1], 0.0],
            normal: [0.0, 0.0, 1.0],
            x_axis: [1.0, 0.0, 0.0],
            radius: r,
            ..Default::default()
        },
    )
}

/// An arc about `c`, counter-clockwise from `a0` to `a1` radians.
pub fn arc(tag: u64, c: [f64; 2], r: f64, a0: f64, a1: f64) -> Tagged {
    Tagged(
        tag,
        Curve3 {
            kind: 2,
            centre: [c[0], c[1], 0.0],
            normal: [0.0, 0.0, 1.0],
            x_axis: [1.0, 0.0, 0.0],
            radius: r,
            first: a0,
            last: a1,
            ..Default::default()
        },
    )
}

/// A closed polygon's lines, tags `first..`, one per side, point to point.
pub fn polygon(first: u64, pts: &[[f64; 2]]) -> Vec<Tagged> {
    (0..pts.len())
        .map(|i| line(first + i as u64, pts[i], pts[(i + 1) % pts.len()]))
        .collect()
}

/// A rectangle's lines, tags `first..first + 4`, counter-clockwise.
pub fn rectangle(first: u64, at: [f64; 2], w: f64, h: f64) -> Vec<Tagged> {
    let [x, y] = at;
    polygon(first, &[[x, y], [x + w, y], [x + w, y + h], [x, y + h]])
}

pub fn sketch(curves: &[Tagged]) -> NamedShape {
    sketch_as(SKETCH, curves)
}

pub fn sketch_as(id: u64, curves: &[Tagged]) -> NamedShape {
    let raw: Vec<Curve3> = curves.iter().map(|t| t.1.clone()).collect();
    let (wires, edge_curve) = sketch_wires(&raw).expect("the sketch's wires");
    let tags: Vec<u64> = edge_curve
        .iter()
        .map(|c| curves[c.expect("every edge knows its curve")].0)
        .collect();
    name_sketch(id, wires, &tags).expect("the sketch is named")
}

/// A profile's faces, named as `feature`'s ("profile").
pub fn faces(feature: u64, profile: &NamedShape) -> NamedShape {
    let made = make_faces(&profile.shape).expect("faces of the profile");
    name(feature, "profile", &[profile], made).expect("the faces are named")
}

/// A prism of a sketch along `v`: its faces, swept.
pub fn extrude_by(feature: u64, profile: &NamedShape, v: [f64; 3]) -> NamedShape {
    let f = faces(feature, profile);
    let solid = prism(&f.shape, v, &Cancel::new()).expect("the prism");
    name(feature, "extrude.prism", &[&f], solid).expect("the prism is named")
}

/// A prism straight up.
pub fn extrude(feature: u64, profile: &NamedShape, depth: f64) -> NamedShape {
    extrude_by(feature, profile, [0.0, 0.0, depth])
}

/// A prism of a sketch built from tagged curves at once, on the XY plane.
pub fn block_of(curves: &[Tagged], depth: f64) -> NamedShape {
    extrude(EXTRUDE, &sketch(curves), depth)
}

/// A block `w` x `d` x `h` at the origin whose curves are tagged `first..`.
pub fn block(first: u64, w: f64, d: f64, h: f64) -> NamedShape {
    block_of(&rectangle(first, [0.0, 0.0], w, d), h)
}

/// A prism of curves in a sketch at height `z` (a sketch on a plane above
/// the XY plane: the curves moved up).
pub fn lifted(curves: &[Tagged], z: f64) -> Vec<Tagged> {
    curves
        .iter()
        .map(|Tagged(t, c)| {
            let mut c = c.clone();
            c.start[2] += z;
            c.end[2] += z;
            c.centre[2] += z;
            Tagged(*t, c)
        })
        .collect()
}

fn boolean_named(
    op: Boolean,
    feature: u64,
    label: &str,
    a: &[&NamedShape],
    t: &[&NamedShape],
) -> NamedShape {
    let args: Vec<_> = a.iter().map(|s| &s.shape).collect();
    let tools: Vec<_> = t.iter().map(|s| &s.shape).collect();
    let made = boolean(op, &args, &tools, &Cancel::new()).expect("the boolean");
    let inputs: Vec<&NamedShape> = a.iter().chain(t).copied().collect();
    name(feature, label, &inputs, made).expect("the boolean is named")
}

pub fn fuse_raw(feature: u64, a: &NamedShape, b: &NamedShape) -> NamedShape {
    boolean_named(Boolean::Fuse, feature, "fuse", &[a], &[b])
}

pub fn cut_raw(feature: u64, a: &NamedShape, b: &NamedShape) -> NamedShape {
    boolean_named(Boolean::Cut, feature, "cut", &[a], &[b])
}

pub fn common_raw(feature: u64, a: &NamedShape, b: &NamedShape) -> NamedShape {
    boolean_named(Boolean::Common, feature, "common", &[a], &[b])
}

/// FreeCAD's refine of a boolean's result (OCCT's UnifySameDomain with its
/// history), named as the feature's `label`.
pub fn refined(feature: u64, label: &str, s: &NamedShape) -> NamedShape {
    let made = refine(&s.shape).expect("the refine");
    name(feature, label, &[s], made).expect("the refine is named")
}

/// A fuse, then its refine: what a feature's add does.
pub fn fuse(feature: u64, a: &NamedShape, b: &NamedShape) -> NamedShape {
    refined(feature, "fuse.refine", &fuse_raw(feature, a, b))
}

/// A cut, then its refine: what a feature's cut does.
pub fn cut(feature: u64, a: &NamedShape, b: &NamedShape) -> NamedShape {
    refined(feature, "cut.refine", &cut_raw(feature, a, b))
}

pub fn common(feature: u64, a: &NamedShape, b: &NamedShape) -> NamedShape {
    refined(feature, "common.refine", &common_raw(feature, a, b))
}

pub fn round(feature: u64, base: &NamedShape, edges: &[u32], r: f64) -> NamedShape {
    let radii = vec![r; edges.len()];
    let op = fillet_radii(&base.shape, edges, &radii, &radii, &Cancel::new()).expect("the fillet");
    name(feature, "fillet", &[base], op).expect("the fillet is named")
}

pub fn try_round(feature: u64, base: &NamedShape, edges: &[u32], r: f64) -> Option<NamedShape> {
    let radii = vec![r; edges.len()];
    let op = fillet_radii(&base.shape, edges, &radii, &radii, &Cancel::new()).ok()?;
    name(feature, "fillet", &[base], op).ok()
}

pub fn bevel(feature: u64, base: &NamedShape, edges: &[u32], d: f64) -> NamedShape {
    let n = edges.len();
    let op = chamfer(
        &base.shape,
        edges,
        &vec![0; n],
        &vec![d; n],
        &vec![d; n],
        false,
        &Cancel::new(),
    )
    .expect("the chamfer");
    name(feature, "chamfer", &[base], op).expect("the chamfer is named")
}

/// A sketch's faces turned `angle` radians about the axis through `point`
/// along `direction`.
pub fn revolved(
    feature: u64,
    profile: &NamedShape,
    point: [f64; 3],
    direction: [f64; 3],
    angle: f64,
) -> NamedShape {
    let f = faces(feature, profile);
    let op = revolve(&f.shape, point, direction, angle, &Cancel::new()).expect("the revolve");
    name(feature, "revolve", &[&f], op).expect("the revolve is named")
}

/// A shape's mirror image about the plane through `origin` square to
/// `normal` (a copy: every element an `Image` of its source).
pub fn mirrored(feature: u64, s: &NamedShape, origin: [f64; 3], normal: [f64; 3]) -> NamedShape {
    let m = mirror_matrix(origin, normal).expect("a plane");
    let op = transform(&s.shape, m, true).expect("the mirror");
    name(feature, "mirror.image", &[s], op).expect("the image is named")
}

pub fn moved(feature: u64, s: &NamedShape, by: [f64; 3]) -> NamedShape {
    let op = transform(&s.shape, translation(by), false).expect("the move");
    name(feature, "move", &[s], op).expect("the move is named")
}

pub fn turned(
    feature: u64,
    s: &NamedShape,
    point: [f64; 3],
    direction: [f64; 3],
    angle: f64,
) -> NamedShape {
    let m = rotation_matrix(point, direction, angle).expect("an axis");
    let op = transform(&s.shape, m, false).expect("the turn");
    name(feature, "turn", &[s], op).expect("the turn is named")
}

// ---- looking at a result

/// The elements of `kind` of `s` that hold `p` (1-based), by distance.
pub fn at(s: &NamedShape, kind: Kind, p: [f64; 3]) -> Vec<u32> {
    (1..=s.elements(kind).len() as u32)
        .filter(|&i| {
            let one = s.shape.sub_shape(kind, i).expect("an element");
            let size = match kind {
                Kind::Face => {
                    let f = &s.topology.faces[i as usize - 1];
                    dist(f.low, f.high)
                }
                Kind::Edge => {
                    let e = &s.topology.edges[i as usize - 1];
                    dist(e.low, e.high)
                }
                Kind::Vertex => 1.0,
            };
            one.distances_of(&[p]).expect("a distance")[0] < 1e-7 * size.max(1.0)
        })
        .collect()
}

pub fn one(s: &NamedShape, kind: Kind, p: [f64; 3]) -> u32 {
    let hits = at(s, kind, p);
    assert_eq!(hits.len(), 1, "one {kind:?} at {p:?}, found {hits:?}");
    hits[0]
}

pub fn face_at(s: &NamedShape, p: [f64; 3]) -> u32 {
    one(s, Kind::Face, p)
}

pub fn edge_at(s: &NamedShape, p: [f64; 3]) -> u32 {
    one(s, Kind::Edge, p)
}

pub fn vertex_at(s: &NamedShape, p: [f64; 3]) -> u32 {
    one(s, Kind::Vertex, p)
}

/// The straight edge of `s` between `a` and `b` (either way round).
pub fn edge_between(s: &NamedShape, a: [f64; 3], b: [f64; 3]) -> u32 {
    let hits: Vec<u32> = (1..=s.edges.len() as u32)
        .filter(|&i| {
            let e = &s.topology.edges[i as usize - 1];
            (e.curve == 0 || e.curve == 1)
                && ((near(e.start, a) && near(e.end, b)) || (near(e.start, b) && near(e.end, a)))
        })
        .collect();
    assert_eq!(
        hits.len(),
        1,
        "one edge from {a:?} to {b:?}, found {hits:?}"
    );
    hits[0]
}

pub fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    dist(a, b) < 1e-7
}

pub fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Every id of each kind is unique (the first thing any naming owes).
pub fn assert_unique(s: &NamedShape) {
    for kind in Kind::ALL {
        let mut ids: Vec<ElementId> = s.elements(kind).iter().map(|e| e.id).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n, "{kind:?} ids are unique");
    }
}

pub fn reference(s: &NamedShape, kind: Kind, i: u32) -> Reference {
    Reference::to(s, kind, i).expect("an element to refer to")
}

/// References to every element of `s`, kind by kind.
pub fn all_references(s: &NamedShape) -> Vec<Reference> {
    Kind::ALL
        .iter()
        .flat_map(|&k| (1..=s.elements(k).len() as u32).map(move |i| (k, i)))
        .map(|(k, i)| reference(s, k, i))
        .collect()
}

/// Which verdict each reference of `before` gets on `after`.
pub fn verdicts(before: &NamedShape, after: &NamedShape) -> Vec<(Kind, u32, Verdict)> {
    Kind::ALL
        .iter()
        .flat_map(|&k| (1..=before.elements(k).len() as u32).map(move |i| (k, i)))
        .map(|(k, i)| (k, i, resolve(&reference(before, k, i), after)))
        .collect()
}

pub fn volume(s: &NamedShape) -> f64 {
    s.shape.mass_properties().expect("mass").volume
}

pub fn area(s: &NamedShape) -> f64 {
    s.shape.mass_properties().expect("mass").area
}
