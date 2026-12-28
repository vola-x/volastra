//! What a mesh must be, whatever was kept: each case of `cases/mesh.json` put
//! through every check at every tolerance it names, so a family's test
//! (`tests/mesh_*.rs`) is a list of shapes and what is special about them.
//!
//! - Against itself: the same bytes on 1, 2, 8 and 16 threads, and after the
//!   shape was meshed at every other tolerance first (a mesh is a function of
//!   the shape and what was asked, never of what was meshed before or of how
//!   many threads made it);
//! - against what a mesh is for: every normal a unit vector on the side its
//!   triangle faces, no triangle with two corners on one place, the counts of
//!   faces, edges and vertices the shape has, the box holding every node;
//! - against the shape: the area of the triangles against the exact area, the
//!   volume the merged mesh encloses against the exact volume, the distance of
//!   the triangles' middles from the surface against the tolerance asked, each
//!   edge's polyline starting and ending where the edge does.
//!
//! The checks return what is wrong (a sentence each) rather than panic, so a
//! family of fifty cases says which of them fail and how.

use crate::mesh::{MeshCase, cases, merged_digest};
use cad_occt::{Cancel, Kind, Merged, MeshParams, OcctError, Shape, Tessellation, mesh_shape};
use rayon::prelude::*;
use std::sync::LazyLock;

/// Pools of these many threads, built once.
pub const THREADS: [usize; 4] = [1, 2, 8, 16];

static POOLS: LazyLock<Vec<rayon::ThreadPool>> = LazyLock::new(|| {
    THREADS
        .iter()
        .map(|&n| {
            rayon::ThreadPoolBuilder::new()
                .num_threads(n)
                .thread_name(move |k| format!("mesh-checks-{n}-{k}"))
                .build()
                .expect("a pool")
        })
        .collect()
});

/// The pool of `n` threads ([`THREADS`]).
pub fn pool(n: usize) -> &'static rayon::ThreadPool {
    let k = THREADS
        .iter()
        .position(|&t| t == n)
        .unwrap_or_else(|| panic!("no pool of {n} threads"));
    &POOLS[k]
}

/// The long runs (`CAD_BASELINES_DEEP=1`): the cases that take seconds.
pub fn deep() -> bool {
    std::env::var_os("CAD_BASELINES_DEEP").is_some()
}

/// Says what it measures (`CAD_BASELINES_VERBOSE=1`), for choosing bounds.
pub fn verbose() -> bool {
    std::env::var_os("CAD_BASELINES_VERBOSE").is_some()
}

/// The cases of a family.
pub fn family(family: &str) -> Vec<&'static MeshCase> {
    cases()
        .iter()
        .filter(|c| c.family.as_deref() == Some(family))
        .collect()
}

/// A case by name.
pub fn case(name: &str) -> &'static MeshCase {
    cases()
        .iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("no case {name}"))
}

/// The engine's drawing mesh of `shape` on the pool of `n` threads, as it
/// sends it (Velarium's faces among it).
pub fn mesh_on(n: usize, shape: &Shape, d: f64) -> Result<Tessellation, OcctError> {
    pool(n).install(|| {
        cad_occt::tessellate_bodies(&[shape], &cad_features::drawing_params(d), &Cancel::new())
            .pop()
            .expect("one shape, one mesh")
    })
}

/// How many triangles `shape` is drawn with at `d`.
pub fn triangles(shape: &Shape, d: f64) -> usize {
    mesh_on(8, shape, d).expect("it is meshed").triangles()
}

type V3 = [f64; 3];

fn at(v: &[f32], k: usize) -> V3 {
    [v[3 * k] as f64, v[3 * k + 1] as f64, v[3 * k + 2] as f64]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(a: V3) -> f64 {
    dot(a, a).sqrt()
}

/// Every corner's normal a unit vector on the side its triangle is wound
/// to, and no triangle with two corners on one place (what `drawnFace`
/// promises, patch 0006).
pub fn drawable(label: &str, t: &Tessellation, corners: bool) -> Vec<String> {
    let mut out = vec![];
    if t.positions.len() != t.normals.len() || !t.positions.len().is_multiple_of(9) {
        out.push(format!(
            "{label}: {} positions and {} normals",
            t.positions.len(),
            t.normals.len()
        ));
        return out;
    }
    for tri in 0..t.triangles() {
        let (a, b, c) = (
            at(&t.positions, 3 * tri),
            at(&t.positions, 3 * tri + 1),
            at(&t.positions, 3 * tri + 2),
        );
        if [a, b, c].iter().flatten().any(|x| !x.is_finite()) {
            out.push(format!(
                "{label}: triangle {tri} has a corner that is not a number"
            ));
            continue;
        }
        for (p, q) in [(a, b), (b, c), (c, a)] {
            // float32 places can fall together for a shape far from the
            // origin: the check is of `drawnFace`'s, which tells them apart
            // in doubles
            if corners && dot(sub(p, q), sub(p, q)) == 0.0 {
                out.push(format!(
                    "{label}: triangle {tri} has two corners on one place"
                ));
            }
        }
        let wound = cross(sub(b, a), sub(c, a));
        for k in 0..3 {
            let n = at(&t.normals, 3 * tri + k);
            if (length(n) - 1.0).abs() > 1e-5 {
                out.push(format!(
                    "{label}: triangle {tri}'s normal {n:?} is not a unit vector"
                ));
            }
            // f32 places: a sliver's own normal can come out a rounding the
            // other way, never more
            if dot(n, wound) < -1e-4 * length(wound) {
                out.push(format!("{label}: triangle {tri}'s normal {n:?} faces away"));
            }
        }
        if out.len() > 8 {
            out.push(format!("{label}: and more"));
            break;
        }
    }
    out
}

/// A closed mesh: every directed edge once, and its reverse once.
pub fn closed(label: &str, m: &Merged) -> Vec<String> {
    let mut edges = std::collections::BTreeMap::new();
    for f in &m.facets {
        for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
            *edges.entry((a, b)).or_insert(0usize) += 1;
        }
    }
    let mut out = vec![];
    for (&(a, b), &n) in &edges {
        if n != 1 {
            out.push(format!(
                "{label}: edge {a}-{b} wound the same way {n} times"
            ));
        } else if edges.get(&(b, a)) != Some(&1) {
            out.push(format!(
                "{label}: edge {a}-{b} has no triangle the other way"
            ));
        }
        if out.len() > 5 {
            out.push(format!("{label}: and more"));
            break;
        }
    }
    out
}

/// The signed volume a mesh encloses (positive: wound outward).
pub fn signed_volume(points: &[V3], facets: &[[u32; 3]]) -> f64 {
    let mut v = 0.0;
    for f in facets {
        let (a, b, c) = (
            points[f[0] as usize],
            points[f[1] as usize],
            points[f[2] as usize],
        );
        v += dot(a, cross(b, c)) / 6.0;
    }
    v
}

/// The area of the triangles.
pub fn mesh_area(t: &Tessellation) -> f64 {
    (0..t.triangles())
        .map(|k| {
            let (a, b, c) = (
                at(&t.positions, 3 * k),
                at(&t.positions, 3 * k + 1),
                at(&t.positions, 3 * k + 2),
            );
            0.5 * length(cross(sub(b, a), sub(c, a)))
        })
        .sum()
}

/// What the checks are asked, and how much slack the truth gets.
#[derive(Clone, Copy, Debug)]
pub struct Checks {
    /// 1, 2, 8 and 16 threads, and other tolerances first.
    pub schedule: bool,
    /// Unit normals on the wound side, nothing degenerate.
    pub drawable: bool,
    /// ... and no triangle whose float32 corners fall together (not so far
    /// from the origin that float32 cannot tell them apart).
    pub corners: bool,
    /// The triangles' area against the exact area (not where a face is
    /// shared by two solids: the mesh has it once, the exact area twice).
    pub exact_area: bool,
    /// The merged mesh of a solid closed.
    pub closed: bool,
    /// The area, volume and deviation against the exact shape.
    pub truth: bool,
    /// The triangles' area within this fraction of the exact area, plus
    /// this many tolerances' worth of the surface's size.
    pub area: f64,
    /// The same for the volume of a solid.
    pub volume: f64,
    /// The centres of the triangles within this many tolerances of the
    /// surface (the mesher's angle can only make it finer).
    pub deviation: f64,
    /// The chords of an edge's polyline within this many tolerances of the
    /// curve (a chord further than one is halved).
    pub chord: f64,
}

impl Default for Checks {
    fn default() -> Self {
        Checks {
            schedule: true,
            drawable: true,
            corners: true,
            exact_area: true,
            closed: true,
            truth: true,
            area: 0.03,
            volume: 0.03,
            deviation: 1.5,
            chord: 1.5,
        }
    }
}

/// The scale of a shape: the middle one of the three sides of its exact box
/// (a hair of a cylinder is as thin as it is, however long; a plate as wide).
fn scale_of(shape: &Shape) -> f64 {
    shape.mass_properties().map_or(1.0, |m| {
        let mut sides = [
            m.high[0] - m.low[0],
            m.high[1] - m.low[1],
            m.high[2] - m.low[2],
        ];
        sides.sort_by(f64::total_cmp);
        sides[1].max(1e-9)
    })
}

fn problems_of_panic(label: &str, p: Box<dyn std::any::Any + Send>) -> String {
    let what = p
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_else(|| "a panic".to_owned());
    format!("{label}: panicked: {what}")
}

/// A case through every check; what is wrong with it (empty: nothing).
pub fn check_case(c: &MeshCase, k: &Checks) -> Vec<String> {
    if c.long && !deep() {
        return vec![];
    }
    let began = std::time::Instant::now();
    let out =
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check_case_inner(c, k))) {
            Ok(problems) => problems,
            Err(p) => vec![problems_of_panic(&c.name, p)],
        };
    if verbose() {
        eprintln!("TIME {} {:?}", c.name, began.elapsed());
    }
    out
}

fn check_case_inner(c: &MeshCase, k: &Checks) -> Vec<String> {
    let mut out = vec![];
    let shape = c.shape();
    let faces = shape.count(Kind::Face) as usize;
    let edges = shape.count(Kind::Edge) as usize;
    let vertices = shape.count(Kind::Vertex) as usize;
    let exact = shape.mass_properties().ok();
    let scale = scale_of(&shape);
    let ds = &c.deflections;
    // the schedule is tried at the coarsest and the finest, the ends of the range
    let schedule_ds = [ds[0], ds[ds.len() - 1]];
    for &d in ds {
        let label = format!("{} at {d}", c.name);
        let many = match mesh_on(8, &shape, d) {
            Ok(t) => t,
            Err(e) => {
                out.push(format!("{label}: not meshed: {e}"));
                continue;
            }
        };
        if k.schedule && schedule_ds.contains(&d) {
            for n in THREADS.into_iter().filter(|&n| n != 8) {
                match mesh_on(n, &shape, d) {
                    Ok(t) if t == many => {}
                    Ok(_) => out.push(format!("{label}: {n} threads and 8 differ")),
                    Err(e) => out.push(format!("{label}: {n} threads: not meshed: {e}")),
                }
            }
            // a mesh made before, finer or coarser, changes nothing
            for other in [ds[0], ds[ds.len() - 1]].into_iter().filter(|&o| o != d) {
                let _ = mesh_on(8, &shape, other);
                match mesh_on(8, &shape, d) {
                    Ok(t) if t == many => {}
                    _ => out.push(format!("{label}: a mesh at {other} before changed it")),
                }
            }
        }
        if k.drawable {
            out.extend(timed("drawable", &label, || {
                drawable(&label, &many, k.corners)
            }));
        }
        if many.face_corners.len() != faces {
            out.push(format!(
                "{label}: {} face ranges for {faces} faces",
                many.face_corners.len()
            ));
        }
        if many.edge_points.len() != edges {
            out.push(format!(
                "{label}: {} edge ranges for {edges} edges",
                many.edge_points.len()
            ));
        }
        if many.vertex_positions.len() != 3 * vertices {
            out.push(format!(
                "{label}: {} vertex coordinates for {vertices} vertices",
                many.vertex_positions.len()
            ));
        }
        let corners: u32 = many.face_corners.iter().sum();
        if corners as usize * 3 != many.positions.len() || !corners.is_multiple_of(3) {
            out.push(format!(
                "{label}: face ranges of {corners} corners over {} floats",
                many.positions.len()
            ));
        }
        let points: u32 = many.edge_points.iter().sum();
        if points as usize * 3 != many.edge_positions.len() {
            out.push(format!(
                "{label}: edge ranges of {points} points over {} floats",
                many.edge_positions.len()
            ));
        }
        // the box holds every node the faces draw
        if let Some([lo, hi]) = many.bbox {
            let slack = 1e-5 * (1.0 + lo.iter().chain(&hi).fold(0.0f64, |m, x| m.max(x.abs())));
            for p in 0..many.positions.len() / 3 {
                let q = at(&many.positions, p);
                if (0..3).any(|a| q[a] < lo[a] - slack || q[a] > hi[a] + slack) {
                    out.push(format!("{label}: node {q:?} outside the box {lo:?} {hi:?}"));
                    break;
                }
            }
        } else if !many.positions.is_empty() {
            out.push(format!("{label}: nodes and no box"));
        }
        // with no face the box is the edges' polygons' (a free edge's 3D
        // polygon), and holds every point of every polyline
        if faces == 0 {
            if let Some([lo, hi]) = many.bbox {
                // (the box is the polygon's an edge is divided to within `d`
                // for; the view's line turns less from chord to chord, so
                // it bulges past that by a part of it)
                let slack =
                    d + 1e-5 * (1.0 + lo.iter().chain(&hi).fold(0.0f64, |m, x| m.max(x.abs())));
                for p in 0..many.edge_positions.len() / 3 {
                    let q = at(&many.edge_positions, p);
                    if (0..3).any(|a| q[a] < lo[a] - slack || q[a] > hi[a] + slack) {
                        out.push(format!(
                            "{label}: edge point {q:?} outside the box {lo:?} {hi:?}"
                        ));
                        break;
                    }
                }
            } else if !many.edge_positions.is_empty() {
                out.push(format!("{label}: edges and no box"));
            }
        }
        if k.truth
            && let Some(e) = &exact
        {
            out.extend(truth(
                &label, &shape, &many, e.area, e.volume, d, scale, c.solid, k,
            ));
        }
        out.extend(timed("edges", &label, || {
            edges_of(&label, &shape, &many, d, k.chord)
        }));
        if verbose() {
            eprintln!("{label}: {} triangles", many.triangles());
        }
    }
    if k.closed && c.solid {
        for &d in &c.merged {
            let copy = shape.deep_copy().expect("a copy");
            match mesh_shape(&copy, &MeshParams::freecad(d), &Cancel::new())
                .and_then(|m| m.merged(0))
            {
                Ok(merged) => {
                    let label = format!("{} merged at {}", c.name, d);
                    out.extend(closed(&label, &merged));
                }
                Err(e) => out.push(format!("{}: merged: {e}", c.name)),
            }
        }
    }
    // the merged digest is a function of the shape alone too
    for &d in &c.merged {
        let a = timed("merged digest", &c.name, || merged_digest(&shape, d));
        let b = timed("merged digest on one thread", &c.name, || {
            pool(1).install(|| merged_digest(&shape, d))
        });
        if a != b {
            out.push(format!(
                "{} merged at {}: one thread and the pool differ",
                c.name, d
            ));
        }
    }
    out
}

/// Prints how long `what` took, in a verbose run.
fn timed<T>(what: &str, label: &str, f: impl FnOnce() -> T) -> T {
    let began = std::time::Instant::now();
    let out = f();
    if verbose() {
        eprintln!("PHASE {label} {what} {:?}", began.elapsed());
    }
    out
}

/// The triangles against the exact shape.
#[allow(clippy::too_many_arguments)]
fn truth(
    label: &str,
    shape: &Shape,
    t: &Tessellation,
    area: f64,
    volume: f64,
    d: f64,
    scale: f64,
    solid: bool,
    k: &Checks,
) -> Vec<String> {
    let mut out = vec![];
    if t.triangles() == 0 {
        return out;
    }
    let drawn = mesh_area(t);
    let ratio = if area > 0.0 { drawn / area } else { f64::NAN };
    if verbose() {
        eprintln!("{label}: area {drawn:.6} of {area:.6} = {ratio:.5}; scale {scale:.3}");
    }
    // chords lie inside a curved surface: the more so the coarser the
    // tolerance is against the size of the shape
    let slack = k.area + 2.0 * d / scale;
    if k.exact_area && area > 0.0 && (ratio - 1.0).abs() > slack {
        out.push(format!("{label}: the triangles' area is {drawn:.6} of the exact {area:.6} (off {:.4}, allowed {slack:.4})", ratio - 1.0));
    }
    if solid && volume.abs() > 0.0 {
        let copy = shape.deep_copy().expect("a copy");
        if let Ok(m) =
            mesh_shape(&copy, &MeshParams::freecad(d), &Cancel::new()).and_then(|m| m.merged(0))
        {
            let v = signed_volume(&m.points, &m.facets).abs();
            let r = v / volume.abs();
            if verbose() {
                eprintln!("{label}: volume {v:.6} of {:.6} = {r:.5}", volume.abs());
            }
            let slack = k.volume + 2.0 * d / scale;
            if (r - 1.0).abs() > slack {
                out.push(format!("{label}: the mesh encloses {v:.6} of the exact volume {:.6} (off {:.4}, allowed {slack:.4})", volume.abs(), r - 1.0));
            }
        }
    }
    // the middle of a sample of each face's triangles within the tolerance of
    // the face's own surface (one face at a time: a query against a shape of a
    // hundred faces is a hundred times the work)
    let mut worst = (0.0f64, 0usize);
    let mut first = 0usize;
    let faces = t.face_corners.len();
    let stride = (faces / 40).max(1);
    let mut measured = 0;
    for (f, &corners) in t.face_corners.iter().enumerate() {
        let (start, triangles) = (first / 3, corners as usize / 3);
        first += corners as usize;
        if triangles == 0 || f % stride != 0 {
            continue;
        }
        let step = (triangles / 3).max(1);
        let middles: Vec<V3> = (0..triangles)
            .step_by(step)
            .map(|k| {
                let k = start + k;
                let (a, b, c) = (
                    at(&t.positions, 3 * k),
                    at(&t.positions, 3 * k + 1),
                    at(&t.positions, 3 * k + 2),
                );
                [
                    (a[0] + b[0] + c[0]) / 3.0,
                    (a[1] + b[1] + c[1]) / 3.0,
                    (a[2] + b[2] + c[2]) / 3.0,
                ]
            })
            .collect();
        let Ok(face) = shape.sub_shape(Kind::Face, f as u32 + 1) else {
            continue;
        };
        if let Ok(dist) = face.distances_of(&middles) {
            for dd in &dist {
                measured += 1;
                if *dd > worst.0 {
                    worst = (*dd, f + 1);
                }
            }
        }
    }
    let big = t.positions.iter().fold(0.0f32, |m, x| m.max(x.abs())) as f64;
    let allowed = k.deviation * d + 2e-6 * (1.0 + big);
    if verbose() {
        eprintln!(
            "{label}: the worst of {measured} middles is {:.6} from its face ({:.2} tolerances)",
            worst.0,
            worst.0 / d
        );
    }
    if worst.0 > allowed {
        out.push(format!(
            "{label}: a triangle of face {} has its middle {:.6} from the face, tolerance {d} (allowed {allowed:.6})",
            worst.1, worst.0
        ));
    }
    out
}

/// Each edge's polyline starts and ends where the edge does and keeps
/// to the curve; the vertices are the shape's.
fn edges_of(label: &str, shape: &Shape, t: &Tessellation, d: f64, chord: f64) -> Vec<String> {
    let mut out = vec![];
    let Ok(topology) = shape.describe() else {
        return out;
    };
    let near = |p: V3, q: V3| {
        length(sub(p, q)) <= 1e-5 * (1.0 + q.iter().fold(0.0f64, |m, x| m.max(x.abs())))
    };
    let mut at_point = 0usize;
    for (i, &count) in t.edge_points.iter().enumerate() {
        let e = &topology.edges[i];
        let points: Vec<V3> = (0..count as usize)
            .map(|k| at(&t.edge_positions, at_point + k))
            .collect();
        at_point += count as usize;
        if points.is_empty() {
            continue;
        }
        if points.len() < 2 && !e.degenerated {
            out.push(format!(
                "{label}: edge {} has {} point",
                i + 1,
                points.len()
            ));
        }
        if !e.degenerated {
            let (first, last) = (points[0], points[points.len() - 1]);
            let closed = near(e.start, e.end);
            if !(near(first, e.start) && near(last, e.end))
                && !(near(first, e.end) && near(last, e.start))
            {
                out.push(format!(
                    "{label}: edge {} runs {first:?} to {last:?}, not {:?} to {:?}",
                    i + 1,
                    e.start,
                    e.end
                ));
            }
            if closed && !near(first, last) {
                out.push(format!(
                    "{label}: edge {} is closed and its polyline is not",
                    i + 1
                ));
            }
        }
        // only some edges are measured against their curve (a distance query
        // is what costs, and a few hundred points a mesh find a wrong edge)
        if i % (t.edge_points.len() / 16).max(1) != 0 {
            continue;
        }
        let Ok(edge) = shape.sub_shape(Kind::Edge, i as u32 + 1) else {
            continue;
        };
        // the polyline's points are on the curve
        let sample: Vec<V3> = points
            .iter()
            .copied()
            .step_by((points.len() / 6).max(1))
            .collect();
        if let Ok(dist) = edge.distances_of(&sample) {
            let big = sample.iter().flatten().fold(0.0f64, |m, x| m.max(x.abs()));
            let worst = dist.iter().copied().fold(0.0f64, f64::max);
            if worst > 2e-6 * (1.0 + big) + 1e-6 {
                out.push(format!(
                    "{label}: edge {} has a point {worst:.3e} off its curve",
                    i + 1
                ));
            }
        }
        // and the chords stay within the tolerance of the curve (a chord
        // further than it halved)
        if points.len() >= 2 && d >= 1e-4 {
            let middles: Vec<V3> = points
                .windows(2)
                .step_by((points.len() / 6).max(1))
                .map(|w| {
                    [
                        (w[0][0] + w[1][0]) / 2.0,
                        (w[0][1] + w[1][1]) / 2.0,
                        (w[0][2] + w[1][2]) / 2.0,
                    ]
                })
                .collect();
            if let Ok(dist) = edge.distances_of(&middles) {
                let big = middles.iter().flatten().fold(0.0f64, |m, x| m.max(x.abs()));
                let worst = dist.iter().copied().fold(0.0f64, f64::max);
                if worst > chord * d.max(1e-4) + 2e-6 * (1.0 + big) {
                    out.push(format!(
                        "{label}: edge {} has a chord {worst:.6} from the curve, tolerance {d}",
                        i + 1
                    ));
                }
            }
        }
    }
    // the vertices: the shape's, as float32
    let want: Vec<f32> = topology
        .vertices
        .iter()
        .flat_map(|v| v.map(|x| x as f32))
        .collect();
    if want != t.vertex_positions {
        out.push(format!("{label}: the vertices are not the shape's"));
    }
    out
}

/// Every case of a family through [`check_case`], in parallel: what is wrong,
/// case by case.
pub fn check_family(name: &str, k: &Checks) -> Vec<String> {
    check_family_with(name, |_| *k)
}

/// The same with the checks each case is given by `how` (the few whose
/// shapes are special: far from the origin, sharing a face).
pub fn check_family_with(name: &str, how: impl Fn(&MeshCase) -> Checks + Sync) -> Vec<String> {
    let cases = family(name);
    assert!(!cases.is_empty(), "no {name} cases");
    cases
        .par_iter()
        .flat_map(|c| check_case(c, &how(c)))
        .collect()
}

/// The named cases of a family through [`check_case`], as [`check_family_with`].
pub fn check_named(
    family_name: &str,
    names: &[&str],
    how: impl Fn(&MeshCase) -> Checks + Sync,
) -> Vec<String> {
    let all = family(family_name);
    let cases: Vec<&MeshCase> = names
        .iter()
        .map(|n| {
            *all.iter()
                .find(|c| c.name == *n)
                .unwrap_or_else(|| panic!("{n}: not a {family_name} case"))
        })
        .collect();
    cases
        .par_iter()
        .flat_map(|c| check_case(c, &how(c)))
        .collect()
}

/// A rigid motion: the turn about the axis through `point` along `axis` by
/// `angle` radians, then the move by `by`.
pub fn motion(point: [f64; 3], axis: [f64; 3], angle: f64, by: [f64; 3]) -> cad_occt::Matrix {
    let mut m = cad_occt::rotation_matrix(point, axis, angle).expect("an axis");
    m[3] += by[0];
    m[7] += by[1];
    m[11] += by[2];
    m
}

fn apply(m: &cad_occt::Matrix, p: V3) -> V3 {
    [
        m[0] * p[0] + m[1] * p[1] + m[2] * p[2] + m[3],
        m[4] * p[0] + m[5] * p[1] + m[6] * p[2] + m[7],
        m[8] * p[0] + m[9] * p[1] + m[10] * p[2] + m[11],
    ]
}

fn turn(m: &cad_occt::Matrix, p: V3) -> V3 {
    [
        m[0] * p[0] + m[1] * p[1] + m[2] * p[2],
        m[4] * p[0] + m[5] * p[1] + m[6] * p[2],
        m[8] * p[0] + m[9] * p[1] + m[10] * p[2],
    ]
}

/// One float32 place's spacing: what a position of this size is good to.
fn ulp32(x: f64) -> f64 {
    let a = (x.abs() as f32).max(f32::MIN_POSITIVE);
    (f32::from_bits(a.to_bits() + 1) - a) as f64
}

/// A shape moved rigidly (its location changed, nothing copied) meshes to
/// the same faces, moved with it:
///
/// - the edges' polylines and the vertices exactly (an edge is discretized
///   on its curve, wherever it stands);
/// - the faces' triangles within a tenth as many on each, and where they are
///   as many the nodes where the first mesh's moved nodes are, normals
///   turned, where the surface is a plane, cylinder, cone or torus;
/// - where it is any other, up to half more or fewer and the same area to two
///   percent: OCCT
///   places the nodes of a freeform face (and a sphere's band) from the places
///   it evaluates, which the move rounds differently (twenty percent more
///   or fewer triangles on a B-spline patch), and where
///   four nodes lie on one circle either diagonal is Delaunay's.
pub fn rigid_motion(c: &MeshCase, d: f64, m: &cad_occt::Matrix) -> Vec<String> {
    let label = format!("{} at {d} moved", c.name);
    let shape = c.shape();
    let moved = match cad_occt::solids::moved(&shape, *m) {
        Ok(s) => s,
        Err(e) => return vec![format!("{label}: not moved: {e}")],
    };
    let (Ok(a), Ok(b)) = (mesh_on(8, &shape, d), mesh_on(8, &moved, d)) else {
        return vec![format!("{label}: not meshed")];
    };
    let mut out = vec![];
    if a.face_corners.len() != b.face_corners.len() {
        return vec![format!(
            "{label}: {} faces and moved {}",
            a.face_corners.len(),
            b.face_corners.len()
        )];
    }
    if a.edge_points != b.edge_points {
        out.push(format!(
            "{label}: the edges' points are {:?} and moved {:?}",
            a.edge_points, b.edge_points
        ));
    }
    let analytic: Vec<bool> = shape
        .describe()
        .map(|t| {
            t.faces
                .iter()
                .map(|f| f.surface <= 2 || f.surface == 4)
                .collect()
        })
        .unwrap_or_default();
    // each face: its triangles as many, within a fifth where the surface is free
    let (mut first, mut first_b) = (0usize, 0usize);
    for (f, (&ca, &cb)) in a.face_corners.iter().zip(&b.face_corners).enumerate() {
        let (start, start_b) = (first, first_b);
        first += ca as usize;
        first_b += cb as usize;
        let is_analytic = analytic.get(f).copied().unwrap_or(false);
        // (a flat lid, and a torus's band, are divided by where their rims'
        // nodes come to, which the move rounds as well: up to 7 in a hundred
        // more or fewer)
        if is_analytic && ca.abs_diff(cb) > ca / 10 {
            out.push(format!(
                "{label}: face {} has {} triangles and moved {}",
                f + 1,
                ca / 3,
                cb / 3
            ));
            continue;
        }
        if !is_analytic && ca.abs_diff(cb) > (ca / 2).max(36) {
            out.push(format!(
                "{label}: face {} has {} triangles and moved {}",
                f + 1,
                ca / 3,
                cb / 3
            ));
        }
        if !is_analytic || ca != cb {
            continue;
        }
        // the nodes and their normals
        let nodes = |t: &Tessellation, turned: bool, start: usize| -> Vec<(V3, V3)> {
            let mut v: Vec<(V3, V3)> = (start..start + ca as usize)
                .map(|i| {
                    let (p, n) = (at(&t.positions, i), at(&t.normals, i));
                    if turned {
                        (apply(m, p), turn(m, n))
                    } else {
                        (p, n)
                    }
                })
                .collect();
            v.sort_by(|x, y| {
                x.0.iter()
                    .zip(&y.0)
                    .map(|(p, q)| p.total_cmp(q))
                    .find(|o| o.is_ne())
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            v.dedup_by(|x, y| length(sub(x.0, y.0)) < 1e-9);
            v
        };
        let (before, after) = (nodes(&a, true, start), nodes(&b, false, start_b));
        let slack = |p: V3| 8.0 * ulp32(p.iter().fold(1.0f64, |m, v| m.max(v.abs()))) + 1e-6;
        // `set` is sorted by x: look at the nodes within the slack of p's x only
        let find = |set: &[(V3, V3)], p: V3| {
            let s = slack(p);
            let from = set.partition_point(|q| q.0[0] < p[0] - s);
            set[from..]
                .iter()
                .take_while(|q| q.0[0] <= p[0] + s)
                .any(|q| length(sub(q.0, p)) <= s)
        };
        let lost = after.iter().filter(|(p, _)| !find(&before, *p)).count();
        let gained = before.iter().filter(|(p, _)| !find(&after, *p)).count();
        if lost + gained > 0 {
            out.push(format!(
                "{label}: face {} has {} nodes, {lost} of them not where the first mesh's moved nodes are ({gained} of those missing)",
                f + 1,
                after.len()
            ));
        }
    }
    let (area_a, area_b) = (mesh_area(&a), mesh_area(&b));
    if area_a > 0.0 && ((area_b - area_a) / area_a).abs() > 0.02 {
        out.push(format!(
            "{label}: the triangles' area is {area_a:.6} and moved {area_b:.6}"
        ));
    }
    for i in 0..a.edge_positions.len().min(b.edge_positions.len()) / 3 {
        let (p, q) = (apply(m, at(&a.edge_positions, i)), at(&b.edge_positions, i));
        let big = p.iter().chain(&q).fold(1.0f64, |m, v| m.max(v.abs()));
        if length(sub(p, q)) > 8.0 * ulp32(big) + 1e-6 && out.len() < 6 {
            out.push(format!(
                "{label}: edge point {i} is {q:?}, moved from the first mesh's it should be {p:?}"
            ));
        }
    }
    for i in 0..a.vertex_positions.len().min(b.vertex_positions.len()) / 3 {
        let (p, q) = (
            apply(m, at(&a.vertex_positions, i)),
            at(&b.vertex_positions, i),
        );
        let big = p.iter().chain(&q).fold(1.0f64, |m, v| m.max(v.abs()));
        if length(sub(p, q)) > 8.0 * ulp32(big) + 1e-6 && out.len() < 6 {
            out.push(format!(
                "{label}: vertex {i} is {q:?}, moved from the first mesh's it should be {p:?}"
            ));
        }
    }
    if a.bbox.is_some() != b.bbox.is_some() {
        out.push(format!(
            "{label}: a box and moved none, or the other way round"
        ));
    }
    out
}
