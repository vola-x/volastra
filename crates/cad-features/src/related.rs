//! What a selection gesture takes of a body (`shape.related`;
//! the grammar in `cad_tools::gesture`): an open edge's whole rim, the
//! loop of edges round a face, the faces joined smoothly, the edges or faces
//! alike, and a change of kind (the vertices, edges or faces of elements).
//! An edge's run is [`crate::edge_run`]'s. Every index is 1-based on one
//! body's shape, in map order, as its topology numbers it.
//!
//! None of these picks for the user where the shape leaves a choice: a loop
//! is one face's, the face beside the edge the user pointed at; a rim is the
//! open edges joined through open edges, never a solid's.

use cad_topo::{Kind, NamedShape};
use glam::DVec3;
use std::collections::HashSet;

/// How far two faces' normals may turn across an edge for them to meet
/// smoothly, degrees: the engine's for a solid's tangent edges.
const SMOOTH: f64 = crate::skinned::CORNER;

/// Lengths and radii this close are one size, mm.
const SAME: f64 = 1e-4;

/// Directions whose dot this close to one are parallel.
const PARALLEL: f64 = 1e-9;

/// Whether edge `e` is one a user sees and picks: no seam (a round face's
/// line where it closes), not degenerate (a sphere's pole).
fn shown_edge(shape: &NamedShape, e: u32) -> bool {
    let t = &shape.topology;
    t.edges
        .get((e as usize).wrapping_sub(1))
        .is_some_and(|i| !i.degenerated)
        && !t.is_seam(e)
}

/// Whether edge `e` is open: one face beside it, or none.
fn open(shape: &NamedShape, e: u32) -> bool {
    shown_edge(shape, e) && shape.topology.faces_of_edge(e).len() <= 1
}

/// The ends of edge `e` (none for a closed edge's missing one).
fn ends(shape: &NamedShape, e: u32) -> impl Iterator<Item = u32> {
    let info = shape
        .topology
        .edges
        .get((e as usize).wrapping_sub(1))
        .copied();
    info.into_iter()
        .flat_map(|i| [i.first_vertex, i.last_vertex])
        .filter(|v| *v != 0)
}

/// Every open edge joined to open edge `start` through open edges, whatever
/// corners they turn: a sheet's or a hole's whole rim, `start` first. None
/// for an edge that is not open (a solid's), so a gesture passes the level.
pub fn rim(shape: &NamedShape, start: u32) -> Vec<u32> {
    if !open(shape, start) {
        return vec![];
    }
    let mut out = vec![start];
    let mut seen = HashSet::from([start]);
    let mut k = 0;
    while k < out.len() {
        let e = out[k];
        for v in ends(shape, e).collect::<Vec<_>>() {
            for &o in shape.topology.edges_of_vertex(v) {
                if open(shape, o) && seen.insert(o) {
                    out.push(o);
                }
            }
        }
        k += 1;
    }
    out
}

/// The loop of edges round face `beside` that edge `edge` is in, `edge`
/// first: the face's edges joined end to end with it, its seams left out
/// (they join a round face's two rims but bound nothing). Where `beside` is
/// no face beside the edge, or none is given, the first face beside it. An
/// edge beside no face, itself.
pub fn face_loop(shape: &NamedShape, edge: u32, beside: Option<u32>) -> Vec<u32> {
    let t = &shape.topology;
    let faces = t.faces_of_edge(edge);
    let Some(face) = beside
        .filter(|f| faces.contains(f))
        .or_else(|| faces.first().copied())
    else {
        return vec![edge];
    };
    let of_face: HashSet<u32> = t
        .edges_of_face(face)
        .iter()
        .copied()
        .filter(|e| shown_edge(shape, *e))
        .collect();
    let mut out = vec![edge];
    let mut seen = HashSet::from([edge]);
    let mut k = 0;
    while k < out.len() {
        let e = out[k];
        for v in ends(shape, e).collect::<Vec<_>>() {
            for &o in t.edges_of_vertex(v) {
                if of_face.contains(&o) && seen.insert(o) {
                    out.push(o);
                }
            }
        }
        k += 1;
    }
    out
}

/// The faces joined to face `start` across edges where the two faces meet
/// smoothly (their normals within [`SMOOTH`] at the edge's middle), `start`
/// first: a fillet's run of faces with the blends either side, a face split
/// in two. Seams and edges of one face or of more than two are crossed by
/// nothing.
pub fn smooth_faces(shape: &NamedShape, start: u32) -> Vec<u32> {
    let t = &shape.topology;
    if start == 0 || start as usize > t.faces.len() {
        return vec![];
    }
    let elements = cad_occt::rematch::Elements::of(&shape.shape);
    let normal = |f: u32, at: [f64; 3]| -> Option<DVec3> {
        Some(DVec3::from_array(elements.normal_at(f, at)?).normalize_or_zero())
    };
    let smooth = |e: u32, f: u32, g: u32| -> bool {
        let Some(info) = t.edges.get(e as usize - 1) else {
            return false;
        };
        let (Some(a), Some(b)) = (normal(f, info.middle), normal(g, info.middle)) else {
            return false;
        };
        // a line's angle: a face's normal may point either way
        a.dot(b).abs().clamp(0.0, 1.0).acos().to_degrees() <= SMOOTH
    };
    let mut out = vec![start];
    let mut seen = HashSet::from([start]);
    let mut k = 0;
    while k < out.len() {
        let f = out[k];
        for &e in t.edges_of_face(f) {
            if !shown_edge(shape, e) {
                continue;
            }
            let [a, b] = t.faces_of_edge(e) else { continue };
            let g = if *a == f { *b } else { *a };
            if g != f && !seen.contains(&g) && smooth(e, f, g) {
                seen.insert(g);
                out.push(g);
            }
        }
        k += 1;
    }
    out
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= SAME.max(1e-9 * a.abs().max(b.abs()))
}

fn parallel(a: [f64; 3], b: [f64; 3]) -> bool {
    let (a, b) = (
        DVec3::from_array(a).normalize_or_zero(),
        DVec3::from_array(b).normalize_or_zero(),
    );
    a != DVec3::ZERO && (a.dot(b).abs() - 1.0).abs() <= PARALLEL.max(1e-12)
}

/// The edges of the body of the same kind and size as edge `start`, `start`
/// first: a circle or an arc of one by its radius (every rim of a hole of
/// that size), a line by its length and direction (a box's four edges one
/// way), an ellipse by its radius and length, anything else by its length.
pub fn alike_edges(shape: &NamedShape, start: u32) -> Vec<u32> {
    let t = &shape.topology;
    let Some(a) = t.edges.get((start as usize).wrapping_sub(1)).copied() else {
        return vec![];
    };
    let alike = |b: &cad_occt::EdgeInfo| {
        a.curve == b.curve
            && match a.curve {
                // a circle
                1 => same(a.radius, b.radius),
                // a line
                0 => same(a.length, b.length) && parallel(a.direction, b.direction),
                // an ellipse
                2 => same(a.radius, b.radius) && same(a.length, b.length),
                _ => same(a.length, b.length),
            }
    };
    let mut out = vec![start];
    for (i, b) in t.edges.iter().enumerate() {
        let e = i as u32 + 1;
        if e != start && shown_edge(shape, e) && alike(b) {
            out.push(e);
        }
    }
    out
}

/// The faces of the body of the same kind and size as face `start`, `start`
/// first: a flat face by its direction (every face parallel to it), a
/// cylinder, sphere or torus by its radius (every hole of that size), any
/// other by its kind and area.
pub fn alike_faces(shape: &NamedShape, start: u32) -> Vec<u32> {
    let t = &shape.topology;
    let Some(a) = t.faces.get((start as usize).wrapping_sub(1)).copied() else {
        return vec![];
    };
    let area = |f: u32| shape.shape.face_props(f).ok().map(|(area, _)| area);
    let first = if matches!(a.surface, 0 | 1 | 3 | 4) {
        None
    } else {
        area(start)
    };
    let mut out = vec![start];
    for (i, b) in t.faces.iter().enumerate() {
        let f = i as u32 + 1;
        if f == start || b.surface != a.surface {
            continue;
        }
        let alike = match a.surface {
            // a plane
            0 => parallel(a.direction, b.direction),
            // a cylinder, a sphere, a torus
            1 | 3 | 4 => same(a.radius, b.radius),
            _ => match (first, area(f)) {
                (Some(x), Some(y)) => (x - y).abs() <= SAME.max(1e-6 * x.abs()),
                _ => false,
            },
        };
        if alike {
            out.push(f);
        }
    }
    out
}

/// What of `kind` element `index` of `of` has: a face's or an edge's
/// vertices, a face's or a vertex's edges, an edge's or a vertex's faces;
/// an element of `kind` itself. In the order found, once each.
pub fn of_kind(shape: &NamedShape, of: Kind, index: u32, kind: Kind) -> Vec<u32> {
    let t = &shape.topology;
    let mut out: Vec<u32> = vec![];
    let mut seen = HashSet::new();
    let mut push = |n: u32| {
        if n != 0 && seen.insert(n) {
            out.push(n);
        }
    };
    let edges_of_face = |f: u32| -> Vec<u32> {
        t.edges_of_face(f)
            .iter()
            .copied()
            .filter(|e| shown_edge(shape, *e))
            .collect()
    };
    match (of, kind) {
        _ if of == kind => push(index),
        (Kind::Face, Kind::Edge) => edges_of_face(index).into_iter().for_each(&mut push),
        (Kind::Face, Kind::Vertex) => {
            for e in edges_of_face(index) {
                ends(shape, e).for_each(&mut push);
            }
        }
        (Kind::Edge, Kind::Vertex) => ends(shape, index).for_each(&mut push),
        (Kind::Edge, Kind::Face) => t.faces_of_edge(index).iter().copied().for_each(&mut push),
        (Kind::Vertex, Kind::Edge) => t
            .edges_of_vertex(index)
            .iter()
            .copied()
            .filter(|e| shown_edge(shape, *e))
            .for_each(&mut push),
        (Kind::Vertex, Kind::Face) => {
            for &e in t.edges_of_vertex(index) {
                t.faces_of_edge(e).iter().copied().for_each(&mut push);
            }
        }
        _ => {}
    }
    out
}
