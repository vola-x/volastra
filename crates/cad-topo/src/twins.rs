//! Twins: elements of one kind that came out of the naming with one id
//! (their history and neighbours alike). Each is told apart without OCCT's
//! order, in three steps, the first two lasting through edits:
//!
//! 1. **by their neighbours**: each twin's id mixed with its neighbours'
//!    (a face's edges, an edge's faces and vertices, a vertex's edges),
//!    again while that tells more apart (colour refinement);
//! 2. **by the side of their source faces** they lie on (the plane
//!    of a tool face, inside or outside a cylinder), which only changes
//!    when the topology does: cad-topo's "which side of the tool";
//! 3. **by where they are among their twins**: the side of the twins'
//!    centre each lies on, along the world's axes, again within a side
//!    while that tells more apart. This one moves with the geometry: the
//!    twins it names are marked ambiguous, so a reference to one is
//!    believed only where its geometry still agrees. Twins on one spot
//!    (coincident) are told apart last by their order, ambiguous too.

use crate::id::{ElementId, IdHasher};
use crate::named::{Element, In, NamedShape, below, k};
use cad_occt::{Kind, Topology};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Gives every twin an id of its own; returns (old, new) for each renamed.
/// `lists` are the vertices, edges and faces; `incoming` the history per
/// element in that order (empty for a shape with none).
pub(crate) fn settle(
    lists: &mut [Vec<Element>; 3],
    topology: &Topology,
    inputs: &[&NamedShape],
    incoming: &[Vec<Vec<In>>],
    feature: u64,
    op: &str,
) -> Vec<(ElementId, ElementId)> {
    let mut renamed = vec![];
    if groups(lists).is_empty() {
        return renamed;
    }
    // 1. by their neighbours, while that tells more apart
    for _ in 0..6 {
        let before: [Vec<ElementId>; 3] = [
            lists[0].iter().map(|e| e.id).collect(),
            lists[1].iter().map(|e| e.id).collect(),
            lists[2].iter().map(|e| e.id).collect(),
        ];
        let mut split_any = false;
        for (kind, members) in groups(lists) {
            let ids: Vec<ElementId> = members
                .iter()
                .map(|&i| {
                    let mut around = neighbours(topology, kind, i as u32 + 1)
                        .into_iter()
                        .map(|(nk, n)| before[k(nk)][n as usize - 1])
                        .collect::<Vec<_>>();
                    around.sort_unstable();
                    let mut h = IdHasher::new("twin.around");
                    h.id(before[k(kind)][i]).number(around.len() as u64);
                    for a in around {
                        h.id(a);
                    }
                    h.finish()
                })
                .collect();
            if distinct(&ids) > 1 {
                split_any = true;
                for (&i, id) in members.iter().zip(ids) {
                    renamed.push((lists[k(kind)][i].id, id));
                    lists[k(kind)][i].id = id;
                }
            }
        }
        if !split_any {
            break;
        }
    }
    // 2. by the side of their source faces
    for (kind, members) in groups(lists) {
        let ids: Vec<ElementId> = members
            .iter()
            .map(|&i| {
                let mut h = IdHasher::new("twin.side");
                h.id(lists[k(kind)][i].id);
                for (source, side) in sides(topology, inputs, incoming, kind, i as u32 + 1) {
                    h.id(source).number(side as u64);
                }
                h.finish()
            })
            .collect();
        if distinct(&ids) > 1 {
            for (&i, id) in members.iter().zip(ids) {
                renamed.push((lists[k(kind)][i].id, id));
                lists[k(kind)][i].id = id;
            }
        }
    }
    // 3. by where they are among their twins: ambiguous
    for (kind, members) in groups(lists) {
        let old = lists[k(kind)][members[0]].id;
        let mut paths: BTreeMap<usize, Vec<u64>> = members.iter().map(|&i| (i, vec![])).collect();
        place(topology, kind, &members, &mut paths, 0);
        for &i in &members {
            let mut h = IdHasher::new("twin.place");
            h.number(feature).text(op).id(old);
            for step in &paths[&i] {
                h.number(*step);
            }
            let id = h.finish();
            renamed.push((old, id));
            let e = &mut lists[k(kind)][i];
            e.id = id;
            e.ambiguous = true;
        }
    }
    renamed
}

fn distinct(ids: &[ElementId]) -> usize {
    ids.iter().collect::<BTreeSet<_>>().len()
}

/// Each kind's groups of elements sharing an id, in a lasting order (by
/// id).
fn groups(lists: &[Vec<Element>; 3]) -> Vec<(Kind, Vec<usize>)> {
    let mut out = vec![];
    for kind in [Kind::Face, Kind::Edge, Kind::Vertex] {
        let mut by: BTreeMap<ElementId, Vec<usize>> = BTreeMap::new();
        for (i, e) in lists[k(kind)].iter().enumerate() {
            by.entry(e.id).or_default().push(i);
        }
        out.extend(by.into_values().filter(|m| m.len() > 1).map(|m| (kind, m)));
    }
    out
}

/// An element's neighbours of every kind beside it.
fn neighbours(topology: &Topology, kind: Kind, j: u32) -> Vec<(Kind, u32)> {
    match kind {
        Kind::Face => topology
            .edges_of_face(j)
            .iter()
            .map(|&e| (Kind::Edge, e))
            .collect(),
        Kind::Edge => {
            let mut v: Vec<(Kind, u32)> = topology
                .faces_of_edge(j)
                .iter()
                .map(|&f| (Kind::Face, f))
                .collect();
            v.extend(below(topology, Kind::Edge, j));
            v
        }
        Kind::Vertex => topology
            .edges_of_vertex(j)
            .iter()
            .map(|&e| (Kind::Edge, e))
            .collect(),
    }
}

fn centre(topology: &Topology, kind: Kind, j: u32) -> [f64; 3] {
    let i = j as usize - 1;
    match kind {
        Kind::Face => topology.faces[i].centre,
        Kind::Edge => topology.edges[i].middle,
        Kind::Vertex => topology.vertices[i],
    }
}

fn size_of(topology: &Topology, kind: Kind, j: u32) -> f64 {
    let i = j as usize - 1;
    let (lo, hi) = match kind {
        Kind::Face => (topology.faces[i].low, topology.faces[i].high),
        Kind::Edge => (topology.edges[i].low, topology.edges[i].high),
        Kind::Vertex => return 1.0,
    };
    let d = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1.0)
}

/// Which side of each of its source faces an element lies on: the faces
/// its history came from, and its boundary's and the faces' it bounds
/// (a planar one: in front or behind; a cylinder: in or out). Sorted.
fn sides(
    topology: &Topology,
    inputs: &[&NamedShape],
    incoming: &[Vec<Vec<In>>],
    kind: Kind,
    j: u32,
) -> Vec<(ElementId, i8)> {
    if incoming.len() != 3 {
        return vec![];
    }
    let mut around: Vec<(Kind, u32)> = vec![(kind, j)];
    around.extend(below(topology, kind, j));
    around.extend(neighbours(topology, kind, j));
    let mut keys: BTreeSet<(u8, u32, ElementId)> = BTreeSet::new();
    for (ak, a) in around {
        for i in &incoming[k(ak)][a as usize - 1] {
            if i.key.1 == Kind::Face {
                keys.insert((i.key.0, i.key.2, i.source.id));
            }
        }
    }
    let c = centre(topology, kind, j);
    let tol = 1e-6 * size_of(topology, kind, j);
    let mut out: Vec<(ElementId, i8)> = vec![];
    for (input, index, id) in keys {
        let Some(f) = inputs
            .get(input as usize)
            .and_then(|s| s.topology.faces.get(index as usize - 1))
        else {
            continue;
        };
        let value = match f.surface {
            0 => {
                let n = f.direction;
                n[0] * (c[0] - f.location[0])
                    + n[1] * (c[1] - f.location[1])
                    + n[2] * (c[2] - f.location[2])
            }
            1 => {
                let a = f.direction;
                let r = [
                    c[0] - f.location[0],
                    c[1] - f.location[1],
                    c[2] - f.location[2],
                ];
                let along = r[0] * a[0] + r[1] * a[1] + r[2] * a[2];
                let off = [
                    r[0] - along * a[0],
                    r[1] - along * a[1],
                    r[2] - along * a[2],
                ];
                (off[0] * off[0] + off[1] * off[1] + off[2] * off[2]).sqrt() - f.radius
            }
            _ => continue,
        };
        if value.abs() > tol {
            out.push((id, if value > 0.0 { 1 } else { -1 }));
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Where each twin is among them: the side of their centre it lies on,
/// axis by axis, again within each side while that tells more apart; last,
/// coincident twins by their order. Appends to each one's path.
fn place(
    topology: &Topology,
    kind: Kind,
    members: &[usize],
    paths: &mut BTreeMap<usize, Vec<u64>>,
    depth: usize,
) {
    if members.len() < 2 {
        return;
    }
    let pts: Vec<[f64; 3]> = members
        .iter()
        .map(|&i| centre(topology, kind, i as u32 + 1))
        .collect();
    let n = pts.len() as f64;
    let mut mid = [0.0; 3];
    for p in &pts {
        for a in 0..3 {
            mid[a] += p[a] / n;
        }
    }
    let size = members
        .iter()
        .map(|&i| size_of(topology, kind, i as u32 + 1))
        .fold(1.0f64, f64::max);
    let tol = 1e-6 * size;
    let mut parts: HashMap<u64, Vec<usize>> = HashMap::new();
    for (p, &i) in pts.iter().zip(members) {
        let mut code = 0u64;
        for a in 0..3 {
            let d = p[a] - mid[a];
            let s = if d > tol {
                2
            } else if d < -tol {
                0
            } else {
                1
            };
            code = code * 3 + s;
        }
        parts.entry(code).or_default().push(i);
    }
    if parts.len() == 1 || depth > 24 {
        // all on one spot: their order is all that is left
        for (rank, &i) in members.iter().enumerate() {
            paths
                .get_mut(&i)
                .expect("every twin has a path")
                .push(1000 + rank as u64);
        }
        return;
    }
    for (code, part) in parts {
        for &i in &part {
            paths.get_mut(&i).expect("every twin has a path").push(code);
        }
        place(topology, kind, &part, paths, depth + 1);
    }
}
