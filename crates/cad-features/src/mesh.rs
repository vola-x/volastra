//! Meshing for drawing: `Part.meshFaces`' triangles (the same BRepMesh
//! call, its angular deflection from the linear one as FreeCAD takes it),
//! each face's feature beside it, the edges and vertices as the kernel's
//! tessellate.py packs them. Everything a mesh takes runs on rayon's pool
//! (`cad_occt::tessellate`: BRepMesh's faces, the packing, the edges), and
//! a part's bodies are meshed in parallel, the slowest first (FreeCAD's
//! kernel meshes them in one compound and packs them one after another on
//! one thread).
//!
//! A mesh is made from a private copy of the shape and kept outside it
//! (the engine's `MeshStore`, by the body's result's version): nothing is
//! written into a shape another thread reads, and a mesh never depends on
//! what was meshed before: a face that is as one meshed lately was takes that
//! one's triangles (`cad_occt::forget_faces`), which are what it would be
//! given.
//!
//! A face on a B-spline surface of many knot spans, or many tolerances
//! across, is meshed by Velarium: OCCT's mesher spends 10 to 25 us a
//! triangle there (the generated aircraft's fuselage skin a second),
//! Velarium milliseconds. The crate is called directly
//! ([`velarium_face`]), where the kernel hands the face over as JSON
//! through its C library. An offset of such a surface (an Offset
//! Surface's, a Thicken's face) is Velarium's too in the engine's
//! drawing, from its basis (`MeshParams::offsets`, BRepMesh took a minute
//! on a wing skin's), never in [`as_kernel`], which draws as the kernel
//! does.

use cad_occt::{
    Cancel, FaceTriangles, MeshParams, OcctError, Polylines, Shape, SplineFace, SplineMesher,
    Tessellation, TrimPoint, tessellate_bodies, tessellate_each,
};
use cad_tools::{EdgeKind, FaceKind};
use cad_topo::NamedShape;

/// The engine's meshing for drawing at `deflection`: `Part.meshFaces`'
/// parameters with the engine's improvements (`MeshParams::freecad`), the
/// faces Velarium meshes meshed by it, and the edges turning no more from
/// chord to chord than the faces do.
pub fn drawing_params(deflection: f64) -> MeshParams {
    MeshParams {
        splines: Some(SplineMesher(velarium_face)),
        polylines: Polylines::Turning,
        ..MeshParams::freecad(deflection)
    }
}

/// [`drawing_params`] with FreeCAD's polylines and no repair: the older
/// engine's drawing to the bit (Velarium's faces as it meshes them, the
/// rest as `Part.meshFaces` in a compound of their own).
pub fn as_kernel(deflection: f64) -> MeshParams {
    MeshParams {
        splines: Some(SplineMesher(velarium_face)),
        ..MeshParams::as_freecad(deflection)
    }
}

/// `face` meshed by Velarium at `tolerance` as the kernel's
/// `velarium.mesh_face` asks it (the angle `min(0.1, tolerance * 5 +
/// 0.005)` worked as Python works it, two roundings), each triangle's
/// corners and normals as `Part.meshFaces` packs a face's; `None` where
/// Velarium refuses it (the kernel then meshes it with BRepMesh). Every
/// number is the one the kernel's library reads ([`as_python_json`]).
pub fn velarium_face(face: &SplineFace, tolerance: f64) -> Option<FaceTriangles> {
    use glam::{DVec2, DVec3};
    let j = as_python_json;
    let request = velarium::mesh::Face {
        surface: velarium::mesh::Patch {
            degree: face.degree,
            knots_u: face.knots_u.iter().map(|&k| j(k)).collect(),
            knots_v: face.knots_v.iter().map(|&k| j(k)).collect(),
            poles: face
                .poles
                .iter()
                .map(|p| DVec3::new(j(p[0]), j(p[1]), j(p[2])))
                .collect(),
            weights: face
                .weights
                .as_ref()
                .map(|w| w.iter().map(|&x| j(x)).collect()),
            offset: j(face.offset),
            // a fillet's torus or sphere, in its own parameters
            elementary: face.elementary.map(|t| velarium::mesh::Elementary {
                kind: t.kind,
                origin: DVec3::from_array(t.origin),
                x: DVec3::from_array(t.x),
                y: DVec3::from_array(t.y),
                z: DVec3::from_array(t.z),
                r1: t.r1,
                r2: t.r2,
            }),
        },
        loops: face
            .loops
            .iter()
            .map(|l| l.iter().map(|p| DVec2::new(j(p[0]), j(p[1]))).collect())
            .collect(),
        reversed: face.reversed,
        // the places shared with the faces beside it (the
        // engine's alone): as they are, to the bit, for they are matched
        // with those faces' corners
        points: (!face.points.is_empty()).then(|| {
            face.points
                .iter()
                .map(|l| l.iter().map(|&p| DVec3::from_array(p)).collect())
                .collect()
        }),
    };
    let tolerances = velarium::mesh::Tolerances {
        tolerance: j(tolerance),
        angle: j((tolerance * 5.0 + 0.005).min(0.1)),
    };
    let made = velarium::mesh::mesh(&request, &tolerances).ok()?;
    Some(FaceTriangles {
        positions: made.positions.into_iter().flatten().collect(),
        normals: made.normals.into_iter().flatten().collect(),
        trim: made
            .boundary
            .iter()
            .map(|c| TrimPoint {
                ring: c.ring as u32,
                a: c.a as u32,
                b: c.b as u32,
                point: c.point.to_array(),
            })
            .collect(),
    })
}

/// Powers of ten as serde_json's table has them (correctly rounded
/// literals, `1e0` to `1e308`).
static POW10: std::sync::LazyLock<[f64; 309]> = std::sync::LazyLock::new(|| {
    std::array::from_fn(|k| format!("1e{k}").parse().expect("a power of ten"))
});

/// A number as the kernel's Velarium library reads it:
/// Python writes it as `repr` does (`json.dumps`: its shortest digits,
/// positional from 1e-4 to 1e16 with `.0` after a whole number, else with
/// an exponent), and the library the app builds reads that with serde_json
/// without its `float_roundtrip` feature: the digits as one double, then
/// times or over a power of ten from its table (`f64_from_parts`), now and
/// then a last bit from the number written. The engine hands Velarium the
/// same numbers, so its faces are the kernel's to the bit.
fn as_python_json(x: f64) -> f64 {
    use std::fmt::Write as _;
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    // the shortest digits and the decimal exponent (`1.2345e-5`)
    let mut text = String::with_capacity(32);
    let _ = write!(text, "{:e}", x.abs());
    let Some((mantissa, exp)) = text.split_once('e') else {
        return x;
    };
    let Ok(exp) = exp.parse::<i32>() else {
        return x;
    };
    let digits: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).collect();
    let n = digits.len() as i32;
    let mut significand: u64 = 0;
    for d in &digits {
        significand = significand * 10 + u64::from(d - b'0');
    }
    let mut exponent = exp - (n - 1);
    // a whole number written positionally: its zeros to the point and the
    // `.0` after it are digits too
    if (-4..16).contains(&exp) && exp >= n - 1 {
        for _ in 0..(exp - (n - 1)) + 1 {
            significand *= 10;
        }
        exponent = -1;
    }
    let mut f = significand as f64;
    loop {
        match POW10.get(exponent.unsigned_abs() as usize) {
            Some(&pow) => {
                if exponent >= 0 {
                    f *= pow;
                } else {
                    f /= pow;
                }
                break;
            }
            None => {
                if f == 0.0 || exponent >= 0 {
                    break;
                }
                f /= 1e308;
                exponent += 308;
            }
        }
    }
    if x < 0.0 { -f } else { f }
}

/// One shape's mesh, laid out as `shape.tessellate`'s attachments.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BodyMesh {
    /// Every triangle's three corners in turn, face after face.
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    /// Corners each face has (three a triangle), in map order.
    pub face_corners: Vec<u32>,
    /// The feature that made each face.
    pub face_made_by: Vec<u64>,
    pub edge_positions: Vec<f32>,
    pub edge_points: Vec<u32>,
    /// The feature that made each edge.
    pub edge_made_by: Vec<u64>,
    /// Each face's shape and each edge's, as the view narrows a set by
    /// them: empty for a shape no
    /// body names, whose faces are only drawn.
    pub face_kinds: Vec<FaceKind>,
    pub edge_kinds: Vec<EdgeKind>,
    pub vertex_positions: Vec<f32>,
    pub bbox: Option<[[f64; 3]; 2]>,
}

impl BodyMesh {
    pub fn triangles(&self) -> usize {
        self.positions.len() / 9
    }
}

/// Meshes a shape no body names (a loose shape, a file's): as [`mesh`],
/// its faces made by no feature.
pub fn mesh_shape_for_drawing(
    shape: &Shape,
    deflection: f64,
    cancel: &Cancel,
) -> Result<BodyMesh, OcctError> {
    if shape.is_null() {
        return Ok(BodyMesh::default());
    }
    let t = tessellate_bodies(&[shape], &drawing_params(deflection), cancel)
        .pop()
        .expect("one shape, one mesh")?;
    Ok(of_tessellation(t))
}

fn of_tessellation(t: Tessellation) -> BodyMesh {
    BodyMesh {
        positions: t.positions,
        normals: t.normals,
        face_made_by: vec![0; t.face_corners.len()],
        face_corners: t.face_corners,
        edge_positions: t.edge_positions,
        edge_made_by: vec![0; t.edge_points.len()],
        edge_points: t.edge_points,
        face_kinds: vec![],
        edge_kinds: vec![],
        vertex_positions: t.vertex_positions,
        bbox: t.bbox,
    }
}

/// Meshes `shape` within `deflection` mm (a private copy of it: the shape
/// is never written into).
pub fn mesh(shape: &NamedShape, deflection: f64, cancel: &Cancel) -> Result<BodyMesh, OcctError> {
    let deflection = for_size(&shape.shape, deflection, PER_SIZE);
    let mut m = mesh_shape_for_drawing(&shape.shape, deflection, cancel)?;
    m.face_made_by = shape.faces.iter().map(|f| f.made_by).collect();
    m.edge_made_by = shape.edges.iter().map(|e| e.made_by).collect();
    hide_seams(&shape.shape, &shape.topology, &mut m);
    kinds(&shape.topology, &mut m);
    Ok(m)
}

/// How finely the view's meshes are made (`shape.tessellate`'s deflection
/// and fineness, Settings' Mesh quality): the deflection
/// asked, the most a facet turns (radians; none, FreeCAD's from the
/// deflection), and what a big body's deflection may grow to, its box's
/// diagonal over `per_size` (0: never coarser). A deflection alone is the
/// view's as it always was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fineness {
    pub deflection: f64,
    pub angle: Option<f64>,
    pub per_size: f64,
}

/// What a body's size makes coarser when nothing says otherwise.
pub const PER_SIZE: f64 = 5000.0;

impl From<f64> for Fineness {
    fn from(deflection: f64) -> Fineness {
        Fineness {
            deflection,
            angle: None,
            per_size: PER_SIZE,
        }
    }
}

impl Fineness {
    /// What a mesh made at it is kept by: the deflection's bits alone for
    /// the view's as it always was, else every number's.
    pub fn key(&self) -> String {
        let d = self.deflection.to_bits();
        if self.angle.is_none() && self.per_size == PER_SIZE {
            return format!("{d:x}");
        }
        let a = self.angle.map_or(0, f64::to_bits);
        format!("{d:x}a{a:x}s{:x}", self.per_size.to_bits())
    }
}

/// Meshes every shape (a part's bodies), each in its own pipeline: the
/// slowest bodies first, every body, face and edge spread over the pool,
/// no thread ever waiting behind another body's work
/// (`cad_occt::tessellate_each`). One that cannot be meshed takes no
/// other with it.
pub fn mesh_bodies(
    shapes: &[&NamedShape],
    fineness: impl Into<Fineness>,
    cancel: &Cancel,
) -> Vec<Result<BodyMesh, OcctError>> {
    let fineness = fineness.into();
    // each body's topology first, side by side: a body read back from a
    // file is described when first read (`cad_topo::Described`), and
    // its seams and kinds below read it one body after another
    {
        use rayon::prelude::*;
        shapes.par_iter().for_each(|s| {
            let _ = s.topology.solids;
        });
    }
    // each body at the deflection its size takes ([`for_size`]), every body
    // meshed in one spread whatever its deflection (one
    // deflection after another, each waited for its slowest body), then
    // what is read off each body's topology, side by side, in order
    use rayon::prelude::*;
    let params: Vec<MeshParams> = shapes
        .par_iter()
        .map(|s| {
            let mut params =
                drawing_params(for_size(&s.shape, fineness.deflection, fineness.per_size));
            if let Some(angle) = fineness.angle {
                params.angular = angle;
            }
            params
        })
        .collect();
    let each: Vec<(&Shape, &MeshParams)> = shapes
        .iter()
        .zip(&params)
        .map(|(s, p)| (&s.shape, p))
        .collect();
    let made = tessellate_each(&each, cancel);
    shapes
        .par_iter()
        .zip(made)
        .map(|(s, t)| {
            t.map(|t| {
                let mut m = of_tessellation(t);
                m.face_made_by = s.faces.iter().map(|f| f.made_by).collect();
                m.edge_made_by = s.edges.iter().map(|e| e.made_by).collect();
                hide_seams(&s.shape, &s.topology, &mut m);
                kinds(&s.topology, &mut m);
                m
            })
        })
        .collect()
}

/// Each face's kind and each edge's, from the shape's topology
/// (cad-core's `FaceInfo`, `EdgeInfo`).
fn kinds(topology: &cad_occt::Topology, m: &mut BodyMesh) {
    m.face_kinds = topology
        .faces
        .iter()
        .map(|f| face_kind(f.surface))
        .collect();
    m.edge_kinds = topology
        .edges
        .iter()
        .map(|e| edge_kind(e.curve, e.degenerated))
        .collect();
}

/// A face's kind by OCCT's surface type (`FaceInfo::surface`): flat, a
/// plane; round, a surface with an axis, as `resolve::element_line` reads
/// one (a cylinder, cone, sphere, torus or turned surface), so the view
/// offers as an axis what `axis_of` takes; anything else, other.
pub fn face_kind(surface: u8) -> FaceKind {
    match surface {
        0 => FaceKind::Flat,
        1..=4 | 7 => FaceKind::Round,
        _ => FaceKind::Other,
    }
}

/// An edge's kind by OCCT's curve type (`EdgeInfo::curve`): straight, a
/// line; circular, a circle or an arc of one, as `resolve::edge_line` reads
/// them; a degenerate edge (a cone's tip) or any other curve, other.
pub fn edge_kind(curve: u8, degenerated: bool) -> EdgeKind {
    match curve {
        _ if degenerated => EdgeKind::Other,
        0 => EdgeKind::Straight,
        1 => EdgeKind::Circular,
        _ => EdgeKind::Other,
    }
}

/// Draws no seam: the edge a closed face closes on (a revolve's or a
/// cylinder's line), which OCCT's faces need and a user should
/// never see. The edge keeps its number, with no points:
/// not drawn, not picked. A rim a seam crosses, which OCCT must make of
/// several edges, is drawn as one: all of it under the lowest
/// number, the others with no points, so it lights and picks whole.
fn hide_seams(shape: &Shape, topology: &cad_occt::Topology, m: &mut BodyMesh) {
    let Ok(mut seams) = cad_occt::sketch::seam_edges(shape) else {
        return;
    };
    // an edge between two faces of one plane has no crease to show: a sheet's flat is
    // split along its bends that way, and a line there would read as
    // a cut
    let creases: Vec<u32> = creaseless(topology, &m.face_made_by, &m.edge_made_by)
        .into_iter()
        .filter(|e| !seams.contains(e))
        .collect();
    seams.extend(creases);
    if seams.is_empty() {
        return;
    }
    let reads_as = cad_occt::sketch::seam_split_edges(shape).unwrap_or_default();
    for v in seam_vertices(topology, &seams, &reads_as) {
        // not a place anyone means to pick: no point
        let at = (v as usize - 1) * 3;
        if let Some(p) = m.vertex_positions.get_mut(at..at + 3) {
            p.fill(f32::NAN);
        }
    }
    let mut starts = Vec::with_capacity(m.edge_points.len());
    let mut at = 0usize;
    for &count in &m.edge_points {
        starts.push(at);
        at += count as usize;
    }
    let polyline = |positions: &[f32], i: usize, count: usize| -> Vec<[f32; 3]> {
        positions[starts[i] * 3..(starts[i] + count) * 3]
            .chunks_exact(3)
            .map(|p| [p[0], p[1], p[2]])
            .collect()
    };
    let counts = m.edge_points.clone();
    let mut positions = Vec::with_capacity(m.edge_positions.len());
    for (i, &count) in counts.iter().enumerate() {
        let number = i as u32 + 1;
        let leader = reads_as.get(i).copied().unwrap_or(number);
        if seams.contains(&number) || leader != number {
            m.edge_points[i] = 0;
            continue;
        }
        let parts: Vec<Vec<[f32; 3]>> = reads_as
            .iter()
            .enumerate()
            .filter(|(j, l)| **l == number && counts[*j] > 0)
            .map(|(j, _)| polyline(&m.edge_positions, j, counts[j] as usize))
            .collect();
        let whole = match parts.len() {
            0 | 1 => polyline(&m.edge_positions, i, count as usize),
            _ => end_to_end(parts),
        };
        m.edge_points[i] = whole.len() as u32;
        positions.extend(whole.iter().flatten());
    }
    m.edge_positions = positions;
}

/// The edges between two faces lying on one plane, facing the same way,
/// but an edge a later feature drew there (`edge_made_by` none of its two
/// faces' makers): a Split Surface's line on a flat face is what it made, to
/// be seen and picked, where a flat's seam is its bend's,
/// as the bend's face is.
fn creaseless(t: &cad_occt::Topology, face_made_by: &[u64], edge_made_by: &[u64]) -> Vec<u32> {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let maker = |list: &[u64], i: u32| list.get(i as usize - 1).copied().unwrap_or(0);
    (1..=t.edges.len() as u32)
        .filter(|&e| {
            let [a, b] = t.faces_of_edge(e) else {
                return false;
            };
            let drawn_on = maker(edge_made_by, e);
            if drawn_on != 0
                && drawn_on != maker(face_made_by, *a)
                && drawn_on != maker(face_made_by, *b)
            {
                return false;
            }
            let (fa, fb) = (&t.faces[*a as usize - 1], &t.faces[*b as usize - 1]);
            fa.surface == 0
                && fb.surface == 0
                && dot(fa.direction, fb.direction) > 1.0 - 1e-9
                && dot(
                    [
                        fb.location[0] - fa.location[0],
                        fb.location[1] - fa.location[1],
                        fb.location[2] - fa.location[2],
                    ],
                    fa.direction,
                )
                .abs()
                    < 1e-7
        })
        .collect()
}

/// The vertices there for a seam's sake and nothing else: only seams meet
/// there, or a seam ends on a closed edge, or on a rim it alone splits
/// ([`cad_occt::sketch::seam_split_edges`]). What nobody means to pick or
/// snap to.
pub fn seam_vertices(
    t: &cad_occt::Topology,
    seams: &[u32],
    reads_as: &[u32],
) -> std::collections::HashSet<u32> {
    let is_seam = |e: u32| seams.contains(&e);
    let mut out = std::collections::HashSet::new();
    for v in 1..=t.vertices.len() as u32 {
        let edges = t.edges_of_vertex(v);
        if edges.is_empty() {
            continue;
        }
        let kept: Vec<u32> = edges.iter().copied().filter(|&e| !is_seam(e)).collect();
        let lone_rim = match kept[..] {
            [] => true,
            [e] => {
                let info = &t.edges[e as usize - 1];
                info.first_vertex != 0 && info.first_vertex == info.last_vertex
            }
            [a, b] => {
                a != b
                    && reads_as.get(a as usize - 1).is_some()
                    && reads_as.get(a as usize - 1) == reads_as.get(b as usize - 1)
            }
            _ => false,
        };
        if lone_rim && kept.len() < edges.len() {
            out.insert(v);
        }
    }
    out
}

/// Edge `edge` (1-based) of `shape` as a body's mesh at `deflection` draws it
/// ([`for_size`], and [`hide_seams`]'s whole rim, `reads_as` being
/// [`cad_occt::sketch::seam_split_edges`]' of it), not meshing the body.
/// Where a pick is, for the app to know it by what the view shows; `None` where it has no points.
pub fn drawn_edge(
    shape: &Shape,
    edge: u32,
    reads_as: &[u32],
    deflection: f64,
) -> Option<Vec<[f64; 3]>> {
    let params = drawing_params(for_size(shape, deflection, PER_SIZE));
    let leader = reads_as.get(edge as usize - 1).copied().unwrap_or(edge);
    let parts: Vec<Vec<[f32; 3]>> = (1..=reads_as.len().max(edge as usize) as u32)
        .filter(|&e| e == edge || reads_as.get(e as usize - 1) == Some(&leader))
        .filter_map(|e| {
            let p = shape
                .edge_drawn(e, params.deflection, params.angular)
                .ok()?;
            let p: Vec<[f32; 3]> = p.chunks_exact(3).map(|p| [p[0], p[1], p[2]]).collect();
            (p.len() >= 2).then_some(p)
        })
        .collect();
    if parts.is_empty() {
        return None;
    }
    let whole = if parts.len() == 1 {
        parts.into_iter().next()?
    } else {
        end_to_end(parts)
    };
    Some(whole.iter().map(|p| p.map(f64::from)).collect())
}

/// `parts` as one polyline, each next the part with an end nearest either end
/// of what is joined so far, turned to meet it: no part need start where the
/// last stopped, and the first may point away from the rest.
fn end_to_end(mut parts: Vec<Vec<[f32; 3]>>) -> Vec<[f32; 3]> {
    let apart = |a: [f32; 3], b: [f32; 3]| -> f32 { (0..3).map(|k| (a[k] - b[k]).powi(2)).sum() };
    let mut whole = parts.swap_remove(0);
    while !parts.is_empty() {
        let (Some(&start), Some(&end)) = (whole.first(), whole.last()) else {
            whole = parts.swap_remove(0);
            continue;
        };
        // (which part, after the end or before the start, its first end nearer)
        let (mut best, mut after, mut first_near, mut nearest) = (0, true, true, f32::INFINITY);
        for (k, p) in parts.iter().enumerate() {
            let (Some(&first), Some(&last)) = (p.first(), p.last()) else {
                continue;
            };
            for (d, a, f) in [
                (apart(end, first), true, true),
                (apart(end, last), true, false),
                (apart(start, first), false, true),
                (apart(start, last), false, false),
            ] {
                if d < nearest {
                    (best, after, first_near, nearest) = (k, a, f, d);
                }
            }
        }
        let mut next = parts.swap_remove(best);
        if after {
            if !first_near {
                next.reverse();
            }
            whole.extend(next);
        } else {
            if first_near {
                next.reverse();
            }
            next.extend(whole);
            whole = next;
        }
    }
    whole
}

/// The deflection a shape meshes at for the view: `deflection` asked (0.05
/// mm), or its bounding box's diagonal over `per_size` (5000) where that
/// is coarser, by doublings: a body metres tall meshed at a twentieth of a
/// millimetre took seconds a feature (a revolve 9 m tall), for facets no
/// one sees at the zoom it is seen whole. 0: as asked (Settings' Mesh
/// quality).
fn for_size(shape: &Shape, deflection: f64, per_size: f64) -> f64 {
    if per_size <= 0.0 {
        return deflection;
    }
    let Ok(Some((lo, hi))) = cad_occt::rematch::bound_box(shape) else {
        return deflection;
    };
    let diagonal = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt();
    let mut d = deflection;
    while diagonal.is_finite() && d * 2.0 <= diagonal / per_size {
        d *= 2.0;
    }
    d
}
