//! The modelling operations of the bridge (`cpp/ops.cpp`): each OCCT's
//! call sequence as FreeCAD makes it, returning its history as an
//! [`Operation`] for naming; and the measures the engine and its harness
//! need (validity checked in parallel, distances, classification, points
//! sampled on a shape, OCCT's text BRep).

use crate::ops_ffi::ffi as sys;
use crate::{Cancel, Gone, Link, OcctError, Operation, Result, Shape, failed};

pub(crate) fn decode(m: sys::Made) -> Operation {
    let runs = |v: &cxx::UniquePtr<cxx::CxxVector<u32>>| -> Vec<u32> {
        v.as_ref().map_or_else(Vec::new, |v| v.as_slice().to_vec())
    };
    let links = runs(&m.links)
        .chunks_exact(6)
        .map(|r| Link {
            input: r[0] as u8,
            from_kind: r[1] as u8,
            from: r[2],
            relation: r[3] as u8,
            to_kind: r[4] as u8,
            to: r[5],
        })
        .collect();
    let deleted = runs(&m.deleted)
        .chunks_exact(3)
        .map(|r| Gone {
            input: r[0] as u8,
            kind: r[1] as u8,
            index: r[2],
        })
        .collect();
    Operation {
        shape: Shape::wrap(m.shape),
        links,
        deleted,
    }
}

/// [`decode`] of a boolean, what it weighed on its way told to its one
/// argument and to its result ([`Shape::roughly`]).
pub(crate) fn decode_weighed(m: sys::Made, arguments: &[&Shape]) -> Operation {
    let weighed = m.weighed.as_ref().map(|v| v.as_slice().to_vec());
    let out = decode(m);
    if let (Some([was, was_doubt, now, now_doubt]), [one]) = (weighed.as_deref(), arguments) {
        let _ = one.0.roughly.set([*was, *was_doubt]);
        let _ = out.shape.0.roughly.set([*now, *now_doubt]);
    }
    out
}

/// A failure, or the cancel that caused it.
pub(crate) fn stopped(cancel: &Cancel) -> impl Fn(cxx::Exception) -> OcctError + '_ {
    move |e| {
        if cancel.is_cancelled() {
            OcctError::Cancelled
        } else {
            failed(e)
        }
    }
}

/// A 3x4 matrix, row by row (`gp_Trsf::SetValues`).
pub type Matrix = [f64; 12];

pub const IDENTITY: Matrix = [
    1.0, 0.0, 0.0, 0.0, //
    0.0, 1.0, 0.0, 0.0, //
    0.0, 0.0, 1.0, 0.0,
];

/// A translation by `v`.
pub fn translation(v: [f64; 3]) -> Matrix {
    let mut m = IDENTITY;
    m[3] = v[0];
    m[7] = v[1];
    m[11] = v[2];
    m
}

fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (n.is_finite() && n > 1e-12).then(|| [v[0] / n, v[1] / n, v[2] / n])
}

/// The mirror about the plane through `origin` square to `normal`.
pub fn mirror_matrix(origin: [f64; 3], normal: [f64; 3]) -> Option<Matrix> {
    if !origin.iter().all(|x| x.is_finite()) {
        return None;
    }
    let n = unit(normal)?;
    let mut m = [0.0; 12];
    let d = n[0] * origin[0] + n[1] * origin[1] + n[2] * origin[2];
    for r in 0..3 {
        for c in 0..3 {
            m[4 * r + c] = if r == c { 1.0 } else { 0.0 } - 2.0 * n[r] * n[c];
        }
        m[4 * r + 3] = 2.0 * d * n[r];
    }
    Some(m)
}

/// The turn by `angle` radians about the axis through `point` along
/// `direction` (right-handed).
pub fn rotation_matrix(point: [f64; 3], direction: [f64; 3], angle: f64) -> Option<Matrix> {
    let [x, y, z] = unit(direction)?;
    let (s, c) = angle.sin_cos();
    let t = 1.0 - c;
    let r = [
        [t * x * x + c, t * x * y - s * z, t * x * z + s * y],
        [t * x * y + s * z, t * y * y + c, t * y * z - s * x],
        [t * x * z - s * y, t * y * z + s * x, t * z * z + c],
    ];
    let mut m = [0.0; 12];
    for i in 0..3 {
        for j in 0..3 {
            m[4 * i + j] = r[i][j];
        }
        // p - R p: the axis through `point` stays put
        m[4 * i + 3] = point[i] - (r[i][0] * point[0] + r[i][1] * point[1] + r[i][2] * point[2]);
    }
    Some(m)
}

/// `shape` moved by `matrix` (FreeCAD's makeElementTransform: the same
/// shape moved for a motion, a copy where it mirrors or scales). Each
/// element is its source's: `image` says it is a copy of it (a mirror's,
/// a pattern's: [`crate::Relation::Image`]), else the same element moved
/// ([`crate::Relation::Modified`]). Input 0 is `shape`.
pub fn transform(shape: &Shape, matrix: Matrix, image: bool) -> Result<Operation> {
    sys::transform_shape(shape.raw(), matrix, image)
        .map(decode)
        .map_err(failed)
}

/// `shape` scaled about `centre` by each axis's factor (Scale): alike every way, a similarity keeping its geometry's
/// kinds; else an affinity, its stretched surfaces made B-splines. A copy,
/// each element modified from its source's. Input 0 is `shape`. A factor
/// of none or less is refused.
pub fn scale(shape: &Shape, centre: [f64; 3], factors: [f64; 3]) -> Result<Operation> {
    scale_along(
        shape,
        centre,
        factors,
        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
    )
}

/// [`scale`] by X, Y and Z of `frame` (unit axes, square to each other)
/// apart: Scale's factors along an orientation's axes.
pub fn scale_along(
    shape: &Shape,
    centre: [f64; 3],
    factors: [f64; 3],
    frame: [[f64; 3]; 3],
) -> Result<Operation> {
    let mut rows = [0.0; 9];
    for (k, axis) in frame.iter().enumerate() {
        rows[3 * k..3 * k + 3].copy_from_slice(axis);
    }
    sys::scale_shape(shape.raw(), centre, factors, rows)
        .map(decode)
        .map_err(failed)
}

/// Which boolean.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Boolean {
    Fuse = 0,
    Cut = 1,
    Common = 2,
}

/// What the bridge says where a boolean's result is not what it is made of
/// (`sound.cpp`): a body or part of one lost, a solid left open, pieces that do
/// not make up what was cut. OCCT's checker passes such a result, so it is
/// refused instead.
const UNSOUND: &str = "cad-occt: the boolean lost part of it";

/// Whether a failure is a boolean refused for losing part of what it was made
/// of, rather than OCCT's failing outright.
pub fn unsound(e: &OcctError) -> bool {
    matches!(e, OcctError::Failed(raw) if raw.contains(UNSOUND))
}

/// The boolean of `arguments` with `tools` (BRepAlgoAPI, as FreeCAD's Part
/// booleans make it: in parallel, non-destructive, its fuzzy value from
/// the size of everything taking part). Inputs are the arguments in order,
/// then the tools. The result is not refined ([`refine`]) or checked
/// ([`Shape::is_valid_parallel`]): the feature does both, as FreeCAD's.
pub fn boolean(
    op: Boolean,
    arguments: &[&Shape],
    tools: &[&Shape],
    cancel: &Cancel,
) -> Result<Operation> {
    // each freeform face meshed once for every edge met with it, on every
    // thread and every try (OCCT's patch 0027): the same polyhedra, so the
    // same result; nothing changes the shapes meanwhile (non-destructive)
    let _kept = crate::surfaces::keep_polyhedra();
    let a = Shape::compound(arguments.iter().copied())?;
    let t = Shape::compound(tools.iter().copied())?;
    sys::boolean_op(op as u8, a.raw(), t.raw(), cancel.raw())
        .map(|m| decode_weighed(m, arguments))
        .map_err(stopped(cancel))
}

/// The fuse of shapes that cannot meet (their boxes apart): their
/// compound, every element the same, inputs numbered as [`boolean`]'s,
/// without intersecting them.
pub fn compound_of(arguments: &[&Shape], tools: &[&Shape]) -> Result<Operation> {
    let a = Shape::compound(arguments.iter().copied())?;
    let t = Shape::compound(tools.iter().copied())?;
    sys::compound_made(a.raw(), t.raw())
        .map(decode)
        .map_err(failed)
}

/// Faces on one surface and edges on one curve merged (FreeCAD's refine,
/// here OCCT's UnifySameDomain, with its history), and faces of one closed
/// surface that a boolean split at its seam made one (a groove cut by a
/// loft of closed profiles, a bore's wall opened across its seam: a seam
/// is no edge of a body); the shape as it was when refining
/// would open it. Input 0 is `shape`.
pub fn refine(shape: &Shape) -> Result<Operation> {
    sys::refine_shape(shape.raw()).map(decode).map_err(failed)
}

/// The two edges meeting at each of `points` made one edge, where nothing
/// else meets there, they lie between the same faces and one carries on
/// smoothly into the other (an edge and what Extend Surface grew of it);
/// every other vertex stays. The shape as it was where none are, or where
/// joining them would leave it worse. It writes to `shape`'s curves: give it
/// a copy. Input 0 is `shape`.
pub fn join_edges_at(shape: &Shape, points: &[[f64; 3]]) -> Result<Operation> {
    sys::join_edges_at(shape.raw(), points.as_flattened())
        .map(decode)
        .map_err(failed)
}

/// The refine with every face put on a right-handed surface first
/// (ShapeCustom's DirectModification): what merges a body's faces with
/// its mirror image's, whose cylinders are left-handed and which plain
/// [`refine`] leaves apart, and broken. Input 0 is
/// `shape`.
pub fn refine_direct(shape: &Shape) -> Result<Operation> {
    sys::refine_shape_direct(shape.raw())
        .map(decode)
        .map_err(failed)
}

/// A boolean's result OCCT's checker refuses only because an edge's curve
/// runs ahead of its curve on a face, the two lying together, with those
/// edges mended, on a copy. An error where that is not what
/// is wrong with it; the checker has the last word on what it gives. Input 0
/// is `shape`.
pub fn mend_paces(shape: &Shape) -> Result<Operation> {
    sys::mend_paces(shape.raw()).map(decode).map_err(failed)
}

/// Fillets `edges` (1-based, of `base`), each from `start` radius to `end`
/// (Part::Fillet's `Add(r1, r2, edge)`): an edge of a tangent chain rounds
/// the whole chain. Input 0 is `base`.
pub fn fillet_radii(
    base: &Shape,
    edges: &[u32],
    start: &[f64],
    end: &[f64],
    cancel: &Cancel,
) -> Result<Operation> {
    sys::fillet_edges(base.raw(), edges, start, end, cancel.raw())
        .map(decode)
        .map_err(stopped(cancel))
}

pub use sys::FilletReport;

/// What OCCT's fillet says of rounding `edges` of `base` with its own
/// settings, where it stopped and why (`cpp/ops.cpp`, `fillet_report`): what
/// tells one failure from another (the fillet matrix). It
/// builds once more and keeps nothing.
pub fn fillet_report(
    base: &Shape,
    edges: &[u32],
    start: &[f64],
    end: &[f64],
) -> Result<FilletReport> {
    sys::fillet_report(base.raw(), edges, start, end).map_err(failed)
}

/// Face `face` (1-based) in its surface's parameters, as text: its bounds,
/// the surface's periods, each wire's edges in order with their curves' ends
/// on it (for looking at a fillet's faces).
pub fn face_uv_dump(shape: &Shape, face: u32) -> Result<String> {
    sys::face_uv_dump(shape.raw(), face).map_err(failed)
}

/// The faces of `shape` (1-based) whose curves run further round a periodic
/// surface than it goes round (wider than its period): a face OCCT's checker
/// passes whose area, volume and mesh are wrong (`cpp/ops.cpp`).
pub fn wrapped_faces(shape: &Shape) -> Result<Vec<u32>> {
    sys::wrapped_faces(shape.raw()).map_err(failed)
}

/// OCCT's fillet alone (its own settings, nothing checked or mended), and the
/// repairs [`fillet_radii`] makes, one at a time on a result in place (1 the
/// turned pcurves, 2 the wrapped faces): for looking inside a fillet, never for building.
pub fn fillet_occt(base: &Shape, edges: &[u32], start: &[f64], end: &[f64]) -> Result<Shape> {
    sys::fillet_occt(base.raw(), edges, start, end)
        .map(Shape::wrap)
        .map_err(failed)
}

/// The faces (1-based) of what [`fillet_occt`] builds that OCCT says the
/// fillet made of the base's edges and vertices, built again: what to light
/// in a refused result, never for building.
pub fn fillet_occt_made(
    base: &Shape,
    edges: &[u32],
    start: &[f64],
    end: &[f64],
) -> Result<Vec<u32>> {
    sys::fillet_occt_made(base.raw(), edges, start, end).map_err(failed)
}

pub fn fillet_mend(base: &Shape, result: &Shape, which: u8) -> Result<bool> {
    sys::fillet_mend(base.raw(), result.raw(), which).map_err(failed)
}

/// Each edge of `result` that `base` lacks, looser than `limit`: (its index,
/// its tolerance, how far its curves really stray), for looking inside.
pub fn loose_edges(base: &Shape, result: &Shape, limit: f64) -> Result<Vec<(u32, f64, f64)>> {
    sys::loose_edges(base.raw(), result.raw(), limit)
        .map(|v| {
            v.chunks_exact(3)
                .map(|c| (c[0] as u32, c[1], c[2]))
                .collect()
        })
        .map_err(failed)
}

/// One try of OCCT's fillet with `params` (SetParams' six; empty, OCCT's
/// own) and cross-section `shape` (0 rational, 1 quasi-angular, 2
/// polynomial): [0 valid / 1 invalid / 2 not built, loosest new edge's
/// tolerance, farthest a new edge strays, wrapped faces, seconds, the widest
/// angle in degrees at which it meets what it rolls on, 1 where it stays
/// local (2 where it runs on past its edges' ends and is right to), the widest gap between the two faces of a new edge, valid as the
/// first after the turned pcurves are mended]. For finding which settings
/// build best and why a result is refused, never for building.
pub fn fillet_try(
    base: &Shape,
    edges: &[u32],
    start: &[f64],
    end: &[f64],
    params: &[f64],
    shape: u8,
) -> Result<Vec<f64>> {
    sys::fillet_try(base.raw(), edges, start, end, params, shape).map_err(failed)
}

impl FilletReport {
    /// The stage it stopped at, in a word.
    pub fn stage_word(&self) -> &'static str {
        match self.stage {
            0 => "built",
            1 => "contour",
            2 => "corner",
            3 => "assembly",
            4 => "broken",
            _ => "refused edge",
        }
    }

    /// Each contour OCCT made, its edges (1-based, of the base).
    pub fn contour_edges(&self) -> Vec<Vec<u32>> {
        let mut out = vec![];
        let mut at = 0;
        while at < self.contours.len() {
            let n = self.contours[at] as usize;
            let end = (at + 1 + n).min(self.contours.len());
            out.push(self.contours[at + 1..end].to_vec());
            at = end;
        }
        out
    }

    /// Each contour it could not walk and why: (contour, 1-based, a word).
    pub fn faults(&self) -> Vec<(u32, &'static str)> {
        self.faulty
            .chunks_exact(2)
            .map(|p| {
                let why = match p[1] {
                    1 => "error",
                    2 => "walking",
                    3 => "no start",
                    4 => "twisted",
                    _ => "ok",
                };
                (p[0], why)
            })
            .collect()
    }

    /// Each corner it could not close.
    pub fn corners(&self) -> Vec<[f64; 3]> {
        self.vertices
            .chunks_exact(3)
            .map(|p| [p[0], p[1], p[2]])
            .collect()
    }
}

/// Chamfers `edges` of `base`: `first` on face `faces[i]` (1-based; 0 the
/// edge's first face, as Part::Chamfer takes it) and `second` on the other,
/// or, with `angle`, `first` a distance and `second` an angle in radians.
/// Input 0 is `base`.
pub fn chamfer(
    base: &Shape,
    edges: &[u32],
    faces: &[u32],
    first: &[f64],
    second: &[f64],
    angle: bool,
    cancel: &Cancel,
) -> Result<Operation> {
    sys::chamfer_edges(base.raw(), edges, faces, first, second, angle, cancel.raw())
        .map(decode)
        .map_err(stopped(cancel))
}

/// `profile` turned `angle` radians about the axis through `point` along
/// `direction` (BRepPrimAPI_MakeRevol, as Part::Revolution), with its
/// copies at the start and end ([`crate::Relation::First`], `Last`). Input
/// 0 is `profile`.
pub fn revolve(
    profile: &Shape,
    point: [f64; 3],
    direction: [f64; 3],
    angle: f64,
    cancel: &Cancel,
) -> Result<Operation> {
    sys::revolve_shape(profile.raw(), point, direction, angle, cancel.raw())
        .map(decode)
        .map_err(stopped(cancel))
}

/// `shape` split by `tools` (OCCT's splitter, as `BOPTools.SplitAPI.slice`)
/// and the pieces holding one of `keep` kept (solids; faces for a shape of
/// none). Inputs: `shape`, then the tools.
pub fn split_keep(
    shape: &Shape,
    tools: &[&Shape],
    keep: &[[f64; 3]],
    cancel: &Cancel,
) -> Result<Operation> {
    let t = Shape::compound(tools.iter().copied())?;
    let points: Vec<f64> = keep.iter().flatten().copied().collect();
    sys::split_keep(shape.raw(), t.raw(), &points, cancel.raw())
        .map(decode)
        .map_err(stopped(cancel))
}

/// FreeCAD's makeOffset2D for thin walls: a planar face's wires offset by
/// `distance` (out positive) and made faces again; an open wire offset and,
/// with `fill`, closed to its offset into a face. Corners joined by
/// `intersection`, else arcs. Input 0 is `shape`.
pub fn offset_2d(
    shape: &Shape,
    distance: f64,
    intersection: bool,
    fill: bool,
) -> Result<Operation> {
    sys::offset_2d(shape.raw(), distance, intersection, fill)
        .map(decode)
        .map_err(failed)
}

/// Edges joined end to end into wires as FreeCAD's sketch joins its curves
/// (`SketchObject::buildShape`): `edges` in the sketch's order. Input 0 is
/// the compound of `edges`; each wire edge links (modified) to the edge it
/// was, by its order (1-based) among `edges`.
pub fn join_wires(edges: &[Shape]) -> Result<Operation> {
    let c = Shape::compound(edges.iter())?;
    sys::join_wires(c.raw()).map(decode).map_err(failed)
}

/// Where a point is with respect to a solid (`TopAbs_State`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    In,
    Out,
    On,
    Unknown,
}

impl Shape {
    /// OCCT's checker, in its parallel mode on a shape big enough to gain
    /// from it (FreeCAD checks every boolean's result serially, a third of
    /// a full rebuild; on a few faces the threads cost more than they
    /// save).
    pub fn is_valid_parallel(&self) -> Result<bool> {
        let parallel = self.count(crate::Kind::Face) > 64;
        sys::check_valid(self.raw(), parallel).map_err(failed)
    }

    /// Its volume (at unit density), alone.
    pub fn volume(&self) -> Result<f64> {
        self.weighed().map(|[volume, _]| volume)
    }

    /// Its volume and how far that may be off for what its faces leave open
    /// (`Weight::doubt` in props.cpp: next to nothing for a solid whole, what
    /// the gaps can come to for one sewn from faces a tolerance apart).
    /// Weighed once, then the same numbers for it and every clone of it (a
    /// weighing is the same to the bit each time); one that fails is asked
    /// again.
    pub fn weighed(&self) -> Result<[f64; 2]> {
        if let Some(v) = self.0.volume.get() {
            return Ok(*v);
        }
        let v = sys::shape_weighed(self.raw()).map_err(failed)?;
        Ok(*self.0.volume.get_or_init(|| v))
    }

    /// Whether it is surely more than nothing: a solid of 1 mm³ and more
    /// beyond all doubt. Told by what a boolean of it found on its way
    /// ([`Shape::roughly`]), else from what its faces were found to weigh
    /// before, most of them kept. False does not say that
    /// it is nothing.
    pub fn surely_something(&self) -> bool {
        self.roughly()
            .or_else(|| sys::shape_weighed_roughly(self.raw()).ok())
            .is_some_and(|[volume, doubt]| volume > 1.0 + 4.0 * doubt)
    }

    /// Its volume and how far that may be off, as a boolean of it found them
    /// on its way (`Sound`, about a point of the boolean's own); none where
    /// none did. For what is far from close alone: [`Shape::weighed`] comes to
    /// other last digits, and to others again within the doubts of the two.
    pub fn roughly(&self) -> Option<[f64; 2]> {
        self.0.roughly.get().copied()
    }

    /// The area its solids' faces do not close over, the worst of them, and
    /// that solid's area and volume: next to none of its area for a solid
    /// whole, whatever its faces' tolerances (`props.cpp`).
    pub fn closure(&self) -> Result<[f64; 3]> {
        sys::solid_closure(self.raw()).map_err(failed)
    }

    /// The least distance between two shapes (BRepExtrema).
    pub fn distance_to(&self, other: &Shape) -> Result<f64> {
        sys::shape_distance(self.raw(), other.raw()).map_err(failed)
    }

    /// Whether two shapes come within `tolerance` of each other: what
    /// `distance_to(other) < tolerance` answers, without classifying every
    /// vertex of a solid against the other first (their boundaries
    /// measured first, then only the vertices inside a solid's box asked
    /// whether they are inside it; `ops.cpp`).
    pub fn within(&self, other: &Shape, tolerance: f64) -> Result<bool> {
        sys::shapes_touch(self.raw(), other.raw(), tolerance).map_err(failed)
    }

    /// The shortest distance to another shape and the points it is
    /// between (this one's, the other's), as FreeCAD's `distToShape`
    /// gives its first solution (Measure, `shape.distance`).
    pub fn nearest_points(&self, other: &Shape) -> Result<(f64, [f64; 3], [f64; 3])> {
        let v = sys::nearest_points(self.raw(), other.raw()).map_err(failed)?;
        Ok((v[0], [v[1], v[2], v[3]], [v[4], v[5], v[6]]))
    }

    /// Each point's least distance to the shape.
    pub fn distances_of(&self, points: &[[f64; 3]]) -> Result<Vec<f64>> {
        let flat: Vec<f64> = points.iter().flatten().copied().collect();
        sys::point_distances(self.raw(), &flat)
            .map(|v| v.as_slice().to_vec())
            .map_err(failed)
    }

    /// Whether `point` is in, out of or on the solid.
    pub fn classify(&self, point: [f64; 3], tolerance: f64) -> Result<State> {
        sys::classify_point(self.raw(), point, tolerance)
            .map(|s| match s {
                0 => State::In,
                1 => State::Out,
                2 => State::On,
                _ => State::Unknown,
            })
            .map_err(failed)
    }

    /// Points on the shape: an `per_face` by `per_face` grid of each face's
    /// parameters kept where it is inside the face, and `per_edge` points
    /// along each edge.
    pub fn sample(&self, per_edge: u32, per_face: u32) -> Result<Vec<[f64; 3]>> {
        sys::sample_points(self.raw(), per_edge, per_face)
            .map(|v| {
                v.as_slice()
                    .chunks_exact(3)
                    .map(|p| [p[0], p[1], p[2]])
                    .collect()
            })
            .map_err(failed)
    }

    /// Edge `edge` (1-based) as a mesh at `deflection` and `angular` draws it
    /// ([`crate::Polylines::Turning`]), x, y, z of each point in turn, not
    /// meshing the shape.
    pub fn edge_drawn(&self, edge: u32, deflection: f64, angular: f64) -> Result<Vec<f32>> {
        crate::ffi::ffi::edge_drawn(self.raw(), edge, deflection, angular)
            .map(|v| v.as_slice().to_vec())
            .map_err(failed)
    }

    /// `count` points along edge `edge` (1-based), its ends included.
    pub fn edge_points(&self, edge: u32, count: u32) -> Result<Vec<[f64; 3]>> {
        sys::edge_points(self.raw(), edge, count)
            .map(|v| {
                v.as_slice()
                    .chunks_exact(3)
                    .map(|p| [p[0], p[1], p[2]])
                    .collect()
            })
            .map_err(failed)
    }

    /// A shape from OCCT's text BRep (FreeCAD's `exportBrepToString`).
    pub fn from_brep_text(text: &str) -> Result<Shape> {
        sys::read_brep_text(text).map(Shape::wrap).map_err(failed)
    }

    /// OCCT's text BRep of it.
    pub fn to_brep_text(&self) -> Result<String> {
        sys::write_brep_text(self.raw()).map_err(failed)
    }

    /// A square face `2 half` wide on the plane through `origin` square
    /// to `normal`: what a cut back to a plane splits by.
    pub fn plane_face(origin: [f64; 3], normal: [f64; 3], half: f64) -> Result<Shape> {
        sys::plane_face(origin, normal, half)
            .map(Shape::wrap)
            .map_err(failed)
    }

    /// Face `face` (1-based) carried on past its edges by `reach` mm where
    /// its surface is analytic (a quarter turn each way at most where it
    /// closes round, from where a sweep from `toward` along `way` first
    /// meets it, else where it faces `toward`), else as it is: what an end
    /// at a curved face splits by.
    pub fn face_extended(
        &self,
        face: u32,
        reach: f64,
        toward: [f64; 3],
        way: [f64; 3],
    ) -> Result<Shape> {
        sys::face_extended(self.raw(), face, reach, toward, way)
            .map(Shape::wrap)
            .map_err(failed)
    }
}
