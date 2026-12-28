//! Meshing: shapes' private copy meshed once by
//! OCCT's BRepMesh as `Part.meshFaces` meshes it ([`mesh_shape`],
//! [`mesh_parts`]: a part's bodies in one pipeline, as FreeCAD's kernel
//! meshes them in one compound), then read from any number of threads
//! ([`Meshed`]): each face's triangles as `Part.meshFaces` packs them, each
//! edge's polyline as `Edge.discretize(Deflection=)` gives it with every
//! chord that strays past the tolerance halved ([`Polylines`]), the
//! vertices, the box, and the whole as `Shape.tessellate` merges it (what
//! STL and 3MF write).
//!
//! The work is spread over rayon's pool, the one the caller runs in:
//! BRepMesh's face stage (most of the time) by workers taking the faces
//! biggest first from a shared counter, through the bridge's callback
//! (`ffi.rs`'s `run_faces`), and the packing a face or an edge a task, every
//! body's at once. OCCT's other stages run one after another, or on OCCT's
//! pool where a shape has many faces ([`Stages`]): its parallel mode wakes
//! every thread of its pool at each stage and waits for the slowest, twice
//! as slow as one thread on a small body on a busy machine.
//! A body meshed in a compound of the
//! part's bodies is meshed to the bit as alone.
//!
//! For drawing, a face Velarium meshes (a B-spline of
//! many spans, [`spline_faces`]) is meshed by the mesher the caller gives
//! ([`MeshParams::splines`]: the engine's is Velarium, cad-features),
//! beside BRepMesh on the rest. With [`MeshParams::shared_edges`] (the
//! engine's) it meshes them once BRepMesh has meshed the rest, on the
//! points BRepMesh gave each edge between, and the triangles across are cut
//! where it put points of its own (`stitch.rs`): the faces meet at the same
//! points, to the bit.

use crate::{Cancel, OcctError, Result, Shape, failed, ffi::ffi as sys};
use rayon::prelude::*;
use std::sync::{Arc, Mutex};

// SAFETY: a `Meshed` is a private copy of shapes that nothing writes into
// once `mesh_shape` returns (its methods are const, reading triangles,
// curves and surfaces: OCCT's geometry evaluates without caches of its
// own, and every adaptor is made per call), so any number of threads may
// read it at once.
unsafe impl Send for sys::Meshed {}
unsafe impl Sync for sys::Meshed {}
// SAFETY: a face job's `run` takes faces from an atomic counter and meshes
// each, writing only that face's data in OCCT's mesh model, as OCCT's own
// parallel face stage does; the progress it asks is atomic.
unsafe impl Sync for sys::FaceJob {}

/// The angular deflection FreeCAD meshes with for a linear one
/// (`Part.meshFaces`, `Shape.tessellate`): radians. FreeCAD's
/// `std::min(0.1, tolerance * 5 + 0.005)` is compiled to one fused
/// multiply-add (clang contracts within an expression by default; its
/// Part.so has `fmadd` there), one rounding where Rust's `a * b + c` makes
/// two: `mul_add` gives FreeCAD's angle to the bit.
pub fn freecad_angular(deflection: f64) -> f64 {
    deflection.mul_add(5.0, 0.005).min(0.1)
}

/// Where OCCT's own meshing stages run (all but the faces, which are
/// ours): its edges, healing, pre- and post-processing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stages {
    /// One after another, on the caller's thread.
    Serial,
    /// On OCCT's own pool (`InParallel`, as FreeCAD runs them).
    Parallel,
    /// On OCCT's pool where the shape has at least this many faces, or
    /// this many wires (its healer checks a face's wires in parallel).
    From(u32),
}

/// How an edge's polyline is made for drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Polylines {
    /// `Edge.discretize(Deflection=)`'s points (OCCT's
    /// `GCPnts_UniformDeflection`) with every chord that strays further
    /// than the tolerance from its curve halved until none does
    /// (FreeCAD's left a stretched sphere's B-spline
    /// seam 400 tolerances off): the engine's.
    Within,
    /// The same, and no chord turning more than the faces' may
    /// ([`MeshParams::angular`]): what the view draws. By the tolerance alone
    /// a small round edge was a polygon inside its own smooth face.
    Turning,
    /// `Edge.discretize(Deflection=)`'s points alone, FreeCAD's to the bit.
    AsFreeCad,
}

/// A face on a B-spline surface: its surface's control net, made
/// non-periodic, and the loops that trim it in its parameters, each as
/// FreeCAD's API gives them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SplineFace {
    /// Its index among the shape's faces (map order, 0-based).
    pub face: u32,
    pub degree: [usize; 2],
    /// Each knot as often as its multiplicity.
    pub knots_u: Vec<f64>,
    pub knots_v: Vec<f64>,
    /// v fastest: pole (i, j) is `poles[i * nv + j]`.
    pub poles: Vec<[f64; 3]>,
    /// One a pole, the same order; none for a polynomial surface.
    pub weights: Option<Vec<f64>>,
    /// Closed polylines in the surface's parameters, outer and holes.
    pub loops: Vec<Vec<[f64; 2]>>,
    /// The face is its surface turned round.
    pub reversed: bool,
    /// [`shared_spline_faces`]': each loop point's place,
    /// as `loops` holds them, for the mesher to keep; empty from
    /// [`spline_faces`].
    pub points: Vec<Vec<[f64; 3]>>,
    /// Whether each loop point is one of its edge's own, which every face
    /// along the edge is meshed with, not one put between them for this
    /// face's trim (on the straight line between); as `points`.
    pub shared: Vec<Vec<bool>>,
    /// The faces sharing an edge with it (map order, 0-based).
    pub neighbours: Vec<u32>,
    /// How far the face is from the surface the poles make, along its
    /// normal: an offset surface's basis (OCCT's `Geom_OffsetSurface`, an
    /// Offset Surface's or Thicken's face; [`MeshParams::offsets`]), 0 on
    /// the surface itself.
    pub offset: f64,
    /// The face is on a torus or a sphere, not on the net
    /// ([`MeshParams::tori`]): its frame and radii, the
    /// net's fields empty.
    pub elementary: Option<Elementary>,
}

/// A torus or sphere in OCCT's parameters (`ElSLib`): a torus `origin +
/// (r1 + r2 cos v)(cos u x + sin u y) + r2 sin v z`, a sphere `origin + r1
/// cos v (cos u x + sin u y) + r1 sin v z`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Elementary {
    /// 4 a torus, 3 a sphere (OCCT's `GeomAbs_SurfaceType`'s order).
    pub kind: u8,
    pub origin: [f64; 3],
    pub x: [f64; 3],
    pub y: [f64; 3],
    pub z: [f64; 3],
    /// A torus's major radius, a sphere's radius.
    pub r1: f64,
    /// A torus's minor radius.
    pub r2: f64,
}

/// A point a mesher put on a face's trim between two of its loop points
/// ([`SplineFace::loops`]: loop `ring`, points `a` and `b`, neighbours
/// along it either way round), and where: on the straight line between
/// theirs where [`SplineFace::points`] gives them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrimPoint {
    pub ring: u32,
    pub a: u32,
    pub b: u32,
    pub point: [f64; 3],
}

/// The faces of `shape` Velarium meshes at `deflection` (on a B-spline surface of 8 knot
/// spans or more, or 100 tolerances across), each as it hands it over;
/// none whose trim it cannot follow (it meshes those with BRepMesh).
pub fn spline_faces(shape: &Shape, deflection: f64) -> Vec<SplineFace> {
    spline_faces_with(shape, deflection, false, false)
}

/// [`spline_faces`], with `offsets` offsets of such surfaces too
/// ([`MeshParams::offsets`]), with `tori` every face on a torus or sphere
/// ([`MeshParams::tori`]).
pub fn spline_faces_with(
    shape: &Shape,
    deflection: f64,
    offsets: bool,
    tori: bool,
) -> Vec<SplineFace> {
    sys::spline_faces(shape.raw(), deflection, offsets, tori)
        .into_iter()
        .map(spline_face)
        .collect()
}

/// The faces `faces` of `shape` (map order) as [`spline_faces`] gives
/// them, the points of their loops along each edge the ones every face
/// beside it is meshed with: where `rest` (`mesh_rest`'s,
/// BRepMesh's mesh of the other faces) meshed a face beside the edge, the
/// points it gave that face there, to the bit; else ones made once for
/// every face along it. Between them, each face's own points for its trim,
/// on the straight lines between. None whose trim cannot be followed.
#[allow(clippy::too_many_arguments)]
fn shared_spline_faces(
    shape: &Shape,
    deflection: f64,
    angular: f64,
    faces: &[u32],
    rest: &Meshed,
    offsets: bool,
    tori: bool,
    parallel: bool,
) -> Vec<SplineFace> {
    sys::shared_spline_faces(
        shape.raw(),
        deflection,
        angular,
        faces,
        rest.raw(),
        offsets,
        tori,
        parallel,
    )
    .into_iter()
    .map(spline_face)
    .collect()
}

fn spline_face(d: sys::SplineFaceData) -> SplineFace {
    let mut loops = Vec::with_capacity(d.loop_points.len());
    let mut points = Vec::new();
    let mut shared = Vec::new();
    let placed = d.points.len() == 3 * d.loops.len() / 2 && d.shared.len() == d.loops.len() / 2;
    let mut at = 0usize;
    for &n in &d.loop_points {
        let n = n as usize;
        loops.push(
            d.loops[2 * at..2 * (at + n)]
                .chunks_exact(2)
                .map(|p| [p[0], p[1]])
                .collect(),
        );
        if placed {
            points.push(
                d.points[3 * at..3 * (at + n)]
                    .chunks_exact(3)
                    .map(|p| [p[0], p[1], p[2]])
                    .collect(),
            );
            shared.push(d.shared[at..at + n].iter().map(|&s| s != 0).collect());
        }
        at += n;
    }
    SplineFace {
        face: d.face,
        degree: [d.degree_u as usize, d.degree_v as usize],
        knots_u: d.knots_u,
        knots_v: d.knots_v,
        poles: d
            .poles
            .chunks_exact(3)
            .map(|p| [p[0], p[1], p[2]])
            .collect(),
        weights: (!d.weights.is_empty()).then_some(d.weights),
        loops,
        reversed: d.reversed,
        points,
        shared,
        neighbours: d.neighbours,
        offset: d.offset,
        elementary: matches!(d.kind, 3 | 4).then(|| {
            let f = d.frame;
            Elementary {
                kind: d.kind,
                origin: [f[0], f[1], f[2]],
                x: [f[3], f[4], f[5]],
                y: [f[6], f[7], f[8]],
                z: [f[9], f[10], f[11]],
                r1: d.r1,
                r2: d.r2,
            }
        }),
    }
}

/// What meshes a [`SplineFace`] at a tolerance instead of BRepMesh (the
/// engine's: Velarium, `cad_features::drawing_params`), or gives it
/// back to BRepMesh (`None`). A function, so the bridge knows nothing of it,
/// that reads nothing but the two, and of the face neither its number nor its
/// neighbours': what it makes is kept for the next mesh by the rest
/// (`kept.rs`).
#[derive(Clone, Copy)]
pub struct SplineMesher(pub fn(&SplineFace, f64) -> Option<FaceTriangles>);

impl PartialEq for SplineMesher {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::fn_addr_eq(self.0, other.0)
    }
}

impl std::fmt::Debug for SplineMesher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SplineMesher")
    }
}

/// What [`mesh_shape`] meshes with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshParams {
    /// mm.
    pub deflection: f64,
    /// Radians: FreeCAD's from the deflection ([`freecad_angular`]).
    pub angular: f64,
    /// BRepMesh's faces, the packing and the edges on rayon's pool.
    pub parallel: bool,
    pub stages: Stages,
    /// The edges' polylines, the vertices and the box too (what drawing
    /// takes beside the faces); without, the faces alone, as
    /// `Part.meshFaces` gives them.
    pub drawing: bool,
    /// The edges' polylines: the engine's, within the tolerance.
    pub polylines: Polylines,
    /// A plane whose triangles overlap (OCCT's Watson Delaunay of a
    /// polygon with needle-shaped notches) meshed again by OCCT's
    /// Delabella, kept where it covers the plane once;
    /// a face OCCT's healer left with no triangles, its wire touching
    /// itself or another at a vertex, meshed regardless and kept where it
    /// covers what its wires enclose: the engine's; off,
    /// FreeCAD's triangles whatever they are, and no triangles there.
    pub repair: bool,
    /// For drawing: the faces Velarium meshes ([`spline_faces`]) meshed
    /// by this, the rest by BRepMesh in a compound of their own
    /// (`Part.Compound(rest)`, as the kernel meshes them), the box that
    /// of what is drawn; none: BRepMesh every face, as `Part.meshFaces`
    /// does.
    pub splines: Option<SplineMesher>,
    /// With [`MeshParams::splines`], the faces it meshes and the faces
    /// beside them meet at the same points: BRepMesh meshes the rest
    /// first, the mesher's faces take the points it gave each edge they
    /// share (or ones made once for an edge only theirs meet), and the
    /// triangles across each edge are split where a face put a point of
    /// its own on it, so the drawn faces close with no gap between (the
    /// engine's); off, each face's edge points its own.
    pub shared_edges: bool,
    /// With [`MeshParams::splines`], a face on an offset of such a B-spline
    /// (an Offset Surface's, a Thicken's) meshed by it too, from the
    /// basis's points and normals ([`SplineFace::offset`]; the engine's,
    /// BRepMesh spent half a second a drag step on a wing skin's offset);
    /// off, BRepMesh.
    pub offsets: bool,
    /// With [`MeshParams::splines`], every face on a torus or a sphere meshed by it too
    /// ([`SplineFace::elementary`]; the engine's): OCCT's mesher grids a fillet's torus some sixty
    /// by sixty whatever its size, a rounded corner's sphere a thousand triangles; off, BRepMesh.
    pub tori: bool,
}

impl MeshParams {
    /// As `Part.meshFaces` meshes at `deflection`, everything parallel
    /// that pays.
    pub fn freecad(deflection: f64) -> MeshParams {
        MeshParams {
            deflection,
            angular: freecad_angular(deflection),
            parallel: true,
            stages: Stages::From(STAGES_FROM),
            drawing: true,
            polylines: Polylines::Within,
            repair: true,
            splines: None,
            shared_edges: true,
            offsets: true,
            tori: true,
        }
    }

    /// As FreeCAD meshes at `deflection` to the bit, the engine's
    /// improvements left out ([`Polylines::AsFreeCad`], no repair, no
    /// other mesher, no shared edges).
    pub fn as_freecad(deflection: f64) -> MeshParams {
        MeshParams {
            polylines: Polylines::AsFreeCad,
            repair: false,
            splines: None,
            shared_edges: false,
            offsets: false,
            tori: false,
            ..MeshParams::freecad(deflection)
        }
    }

    /// The faces alone ([`MeshParams::drawing`] off), as `Part.meshFaces`
    /// meshes them: what the speed gate holds to it, like for like.
    pub fn faces_only(deflection: f64) -> MeshParams {
        MeshParams {
            drawing: false,
            ..MeshParams::freecad(deflection)
        }
    }

    fn options(&self, parts: bool, pack: bool) -> sys::MeshOptions {
        let (stages, stages_from) = match self.stages {
            Stages::Serial => (0, 0),
            Stages::Parallel => (1, 0),
            Stages::From(n) => (2, n),
        };
        sys::MeshOptions {
            deflection: self.deflection,
            angular: self.angular,
            faces_in_parallel: self.parallel,
            stages,
            stages_from,
            parts,
            pack,
            repair: self.repair,
            keep: crate::kept::on(),
        }
    }
}

/// Above zero (not NaN): a tolerance a mesh can be made at.
fn positive(x: f64) -> bool {
    x.partial_cmp(&0.0) == Some(std::cmp::Ordering::Greater)
}

/// Faces, or wires, from which OCCT's own stages run on its pool.
pub const STAGES_FROM: u32 = 64;

/// Shapes meshed: read them from as many threads as you like.
pub struct Meshed(cxx::UniquePtr<sys::Meshed>);

/// One face's triangles: every triangle's three corners in turn, x, y, z
/// each.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FaceTriangles {
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    /// A [`SplineMesher`]'s: the points it put on the face's trim, where
    /// its own lines cross it.
    pub trim: Vec<TrimPoint>,
}

/// A shape's triangles as `Shape.tessellate` gives them: its faces' points
/// merged (exactly equal ones first, then those within
/// `Precision::Confusion()` of each other), each triangle three indices
/// into them, wound as its face is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Merged {
    pub points: Vec<[f64; 3]>,
    pub facets: Vec<[u32; 3]>,
}

fn copied<T: cxx::vector::VectorElement + cxx::ExternType<Kind = cxx::kind::Trivial> + Copy>(
    v: &cxx::UniquePtr<cxx::CxxVector<T>>,
) -> Vec<T> {
    v.as_ref().map_or_else(Vec::new, |v| v.as_slice().to_vec())
}

fn slice<T: cxx::vector::VectorElement + cxx::ExternType<Kind = cxx::kind::Trivial>>(
    v: &cxx::UniquePtr<cxx::CxxVector<T>>,
) -> &[T] {
    v.as_ref().map_or(&[][..], |v| v.as_slice())
}

impl Meshed {
    fn raw(&self) -> &sys::Meshed {
        self.0.as_ref().expect("a meshed shape always holds one")
    }

    /// How many parts (one for [`mesh_shape`]).
    pub fn parts(&self) -> u32 {
        self.raw().part_count()
    }

    /// How many faces part `part` has (map order).
    pub fn faces(&self, part: u32) -> u32 {
        self.raw().face_count(part)
    }

    /// How many edges part `part` has (map order).
    pub fn edges(&self, part: u32) -> u32 {
        self.raw().edge_count(part)
    }

    /// The faces of part `part` (0-based, map order) whose triangles are
    /// the repair's ([`MeshParams::repair`]): a plane OCCT's Watson
    /// Delaunay covered other than once, meshed again by its Delabella.
    pub fn mended(&self, part: u32) -> Vec<u32> {
        (0..self.faces(part))
            .filter(|&f| self.raw().face_mended(part, f))
            .collect()
    }

    /// Face `face` (0-based) of part `part` as `Part.meshFaces` packs it.
    pub fn face(&self, part: u32, face: u32) -> Result<FaceTriangles> {
        let m = self.raw().pack_face(part, face).map_err(failed)?;
        Ok(FaceTriangles {
            positions: copied(&m.positions),
            normals: copied(&m.normals),
            trim: vec![],
        })
    }

    /// Edge `edge` (0-based) of part `part` as `Edge.discretize(Deflection=)`
    /// gives it, its straying chords halved ([`Polylines::Within`]), x, y, z
    /// a point.
    pub fn edge(&self, part: u32, edge: u32, deflection: f64) -> Result<Vec<f32>> {
        self.edge_by(part, edge, deflection, 0.0, Polylines::Within)
    }

    /// The same, its straying chords halved or not ([`Polylines`]), and none
    /// turning more than `angular` where they keep to it.
    pub fn edge_by(
        &self,
        part: u32,
        edge: u32,
        deflection: f64,
        angular: f64,
        polylines: Polylines,
    ) -> Result<Vec<f32>> {
        let within = polylines != Polylines::AsFreeCad;
        let turn = match polylines {
            Polylines::Turning => angular,
            _ => 0.0,
        };
        self.raw()
            .edge_polyline(part, edge, deflection, within, turn)
            .map(|v| copied(&v))
            .map_err(failed)
    }

    /// The vertices of part `part`, x, y, z each, in map order.
    pub fn vertices(&self, part: u32) -> Vec<f32> {
        copied(&self.raw().vertex_positions(part))
    }

    /// The box of what part `part` draws (FreeCAD's `BoundBox` of a meshed
    /// shape: its triangles' nodes), `None` when nothing is.
    pub fn bbox(&self, part: u32) -> Result<Option<[[f64; 3]; 2]>> {
        let b = self.raw().bounds(part).map_err(failed)?;
        Ok((!b.empty).then_some([b.low, b.high]))
    }

    /// Part `part`'s triangles as `Shape.tessellate` gives them.
    pub fn merged(&self, part: u32) -> Result<Merged> {
        let m = self.raw().merged(part).map_err(failed)?;
        let points = slice(&m.points);
        let facets = slice(&m.facets);
        Ok(Merged {
            points: points.chunks_exact(3).map(|p| [p[0], p[1], p[2]]).collect(),
            facets: facets.chunks_exact(3).map(|f| [f[0], f[1], f[2]]).collect(),
        })
    }
}

fn run(shape: &Shape, options: &sys::MeshOptions, cancel: &Cancel) -> Result<Meshed> {
    sys::mesh_shape(shape.raw(), options, cancel.raw())
        .map(Meshed)
        .map_err(|e| {
            if cancel.is_cancelled() {
                OcctError::Cancelled
            } else {
                failed(e)
            }
        })
}

/// `shape`'s faces but `skip` meshed as [`run`] meshes them, keeping where
/// BRepMesh put its points along each edge the faces left out share with
/// them, for [`shared_spline_faces`].
fn run_rest(
    shape: &Shape,
    skip: &[u32],
    options: &sys::MeshOptions,
    cancel: &Cancel,
) -> Result<Meshed> {
    sys::mesh_rest(shape.raw(), skip, options, cancel.raw())
        .map(Meshed)
        .map_err(|e| {
            if cancel.is_cancelled() {
                OcctError::Cancelled
            } else {
                failed(e)
            }
        })
}

/// Lets go of the triangles made of faces lately, which are kept for the next
/// mesh: a feature changes a few of a body's faces and the
/// view meshes the body whole. A face is known by every number its triangles
/// hang on, to the last bit (`cpp/kept_faces.h`, `kept.rs`), so taking them from
/// there changes no mesh; some 80 MB at most.
///
/// Asked for once no document is open, and where a mesh is timed.
pub fn forget_faces() {
    sys::forget_faces();
    crate::kept::forget();
}

/// Whether faces' triangles are kept for the next mesh and taken from the last,
/// as they are until this says otherwise: not where the meshing itself is what
/// is tested, each mesh made by all of its stages.
pub fn keep_faces(on: bool) {
    crate::kept::keep(on);
}

/// How many bytes of faces' triangles are kept for the next mesh, about.
pub fn kept_faces() -> usize {
    sys::kept_face_bytes() + crate::kept::bytes()
}

/// Meshes a private copy of `shape` as `Part.meshFaces` does
/// (`BRepMesh_IncrementalMesh` with its parameters), as one part. The
/// shape itself is never written into.
pub fn mesh_shape(shape: &Shape, params: &MeshParams, cancel: &Cancel) -> Result<Meshed> {
    run(shape, &params.options(false, false), cancel)
}

/// Meshes a private copy of every shape in one pipeline (a part's bodies:
/// what they share copied and meshed once), each a part of the result in
/// order. A null shape is an empty part.
pub fn mesh_parts(shapes: &[&Shape], params: &MeshParams, cancel: &Cancel) -> Result<Meshed> {
    if !positive(params.deflection) {
        return Err(OcctError::Failed(
            "Standard_Failure: tolerance must be positive".into(),
        ));
    }
    // a compound leaves a null shape out, and the parts would not line up
    if shapes.iter().any(|s| s.is_null()) {
        return Err(OcctError::Failed(
            "cad-occt: a null shape among the parts".into(),
        ));
    }
    let compound = Shape::compound(shapes.iter().copied())?;
    run(&compound, &params.options(true, false), cancel)
}

/// A shape meshed for drawing ([`tessellate`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tessellation {
    /// Every triangle's three corners in turn, face after face.
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    /// Corners each face has (three a triangle), in map order.
    pub face_corners: Vec<u32>,
    pub edge_positions: Vec<f32>,
    /// Points each edge's polyline has, in map order.
    pub edge_points: Vec<u32>,
    pub vertex_positions: Vec<f32>,
    /// The box of what is drawn, `None` when nothing is.
    pub bbox: Option<[[f64; 3]; 2]>,
    /// The faces whose triangles are the repair's ([`MeshParams::repair`]),
    /// in map order: none but where OCCT's Watson Delaunay covered a plane
    /// other than once, or its healer left a face
    /// with no triangles.
    pub mended: Vec<u32>,
    /// The faces [`MeshParams::splines`] meshed, in map
    /// order.
    pub splined: Vec<u32>,
    /// The faces [`MeshParams::shared_edges`] changed, in
    /// map order: the mesher's, meshed on the points shared along their
    /// edges, and the faces whose triangles were split where a face beside
    /// them put a point on their edge.
    pub stitched: Vec<u32>,
}

impl Tessellation {
    pub fn triangles(&self) -> usize {
        self.positions.len() / 9
    }
}

/// Triangles below which a mesh is packed on one thread: waking another
/// costs more than packing them.
const PACK_ALONE: u32 = 6000;

/// Triangles a packing worker is worth.
const PACK_SHARE: u32 = 3000;

/// Edges an edge worker is worth (each a GCPnts discretization).
const EDGE_SHARE: usize = 24;

/// `shape` for drawing, meshed on a private copy: its edges' polylines and
/// vertices read from the shape itself beside BRepMesh's pipeline (they do
/// not need the mesh), each face packed as `Part.meshFaces` packs it by the
/// face stage's worker right after meshing it (so the packing is no tail
/// after the slowest face), what the stage did not pack (a face shared
/// under another place) packed after it beside the box. With
/// [`MeshParams::splines`], the faces of a B-spline surface are Velarium's, beside BRepMesh, which meshes the rest in a compound of their own, as
/// the kernel's tessellate.py does (`_drawn`); a face the mesher gives back
/// is BRepMesh's with the rest, and where it gives back every one, BRepMesh
/// meshes the shape whole. With [`MeshParams::shared_edges`], the mesher's
/// faces are meshed once BRepMesh has meshed the rest, their loops on the
/// points it gave the edges they share, and the triangles across each edge
/// are cut where a face put a point of its own on it. With `parallel`, the
/// work spread over the pool, each spread on as many threads as its work
/// keeps busy; the result is the same either way.
fn drawn(shape: &Shape, params: &MeshParams, cancel: &Cancel) -> Result<Tessellation> {
    let parallel = params.parallel;
    // the edges and the vertices, read from the shape itself, for drawing
    let index = params
        .drawing
        .then(|| Meshed(sys::index_shape(shape.raw())));
    let edges_n = index.as_ref().map_or(0, |i| i.edges(0) as usize);
    let edge_slots: Vec<Mutex<Option<Result<Vec<f32>>>>> =
        (0..edges_n).map(|_| Mutex::new(None)).collect();
    let edge = |i: usize| {
        let made = index.as_ref().expect("edges are read for drawing").edge_by(
            0,
            i as u32,
            params.deflection,
            params.angular,
            params.polylines,
        );
        *edge_slots[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(made);
    };
    // the faces another mesher takes, each a big item, first; with shared
    // edges, which they are alone, their trims followed
    // once BRepMesh has meshed the rest and given its points along the
    // edges between (below)
    let share = params.shared_edges && params.splines.is_some();
    let splines: Vec<SplineFace> = match params.splines {
        Some(_) if !share => {
            spline_faces_with(shape, params.deflection, params.offsets, params.tori)
        }
        _ => vec![],
    };
    let skip: Vec<u32> = if share {
        sys::spline_candidates(
            shape.raw(),
            params.deflection,
            params.offsets,
            params.tori,
            parallel,
        )
    } else {
        splines.iter().map(|f| f.face).collect()
    };
    let share = share && !skip.is_empty();
    let early = splines.len();
    let spline_slots: Vec<Mutex<Option<Arc<FaceTriangles>>>> =
        skip.iter().map(|_| Mutex::new(None)).collect();
    let mesh_spline = |k: usize, face: &SplineFace| {
        if let Some(mesher) = params.splines
            && !cancel.is_cancelled()
        {
            let made = crate::kept::meshed(mesher, face, params.deflection);
            *spline_slots[k].lock().unwrap_or_else(|e| e.into_inner()) = made;
        }
    };
    let item = |k: usize| {
        if k < early {
            mesh_spline(k, &splines[k]);
        } else {
            edge(k - early);
        }
    };
    let workers = if parallel {
        early + 1 + edges_n.div_ceil(EDGE_SHARE)
    } else {
        1
    };
    // BRepMesh's part: the shape whole, or the faces the mesher does not
    // take, in a compound of their own (`Part.Compound(rest)`); with shared
    // edges, keeping where it put its points along the edges they share
    let rest_of = |skip: &[u32]| -> Result<Shape> {
        sys::faces_but(shape.raw(), skip)
            .map(Shape::wrap)
            .map_err(failed)
    };
    let first = if skip.is_empty() || share {
        None
    } else {
        Some(rest_of(&skip)?)
    };
    let m = crate::spread::spread_beside(early + edges_n, workers, &item, || {
        if share {
            run_rest(shape, &skip, &params.options(false, true), cancel)
        } else {
            run(
                first.as_ref().unwrap_or(shape),
                &params.options(false, true),
                cancel,
            )
        }
    })?;
    if cancel.is_cancelled() {
        return Err(OcctError::Cancelled);
    }
    // with shared edges, the mesher's faces now, their loops on the points
    // BRepMesh gave the edges they share with the rest: one whose trim
    // cannot be followed is given back, as it is without
    let shared: Vec<Option<SplineFace>> = if share {
        let mut made = shared_spline_faces(
            shape,
            params.deflection,
            params.angular,
            &skip,
            &m,
            params.offsets,
            params.tori,
            parallel,
        )
        .into_iter()
        .peekable();
        skip.iter()
            .map(|&f| made.next_if(|s| s.face == f))
            .collect()
    } else {
        vec![]
    };
    let mut m = m;
    let mut shared = shared;
    let taken_now = |slots: &[Mutex<Option<Arc<FaceTriangles>>>]| -> Vec<u32> {
        skip.iter()
            .zip(slots)
            .filter(|(_, s)| s.lock().unwrap_or_else(|e| e.into_inner()).is_some())
            .map(|(&f, _)| f)
            .collect()
    };
    let mut taken: Vec<u32> = vec![];
    // the faces the pass asks the mesher for, the rest meshed by BRepMesh
    let mut asked: Vec<u32> = skip.clone();
    if share {
        // a face given back (its trim not followed, or the mesher refusing
        // it) is BRepMesh's, which puts its own points on its edges, where
        // a face the mesher took beside it had points made up for the edge
        // they share, both being the mesher's: the faces
        // taken are meshed again on the points BRepMesh then gives those
        // edges, until it gives none back (twice more at most, then all)
        for pass in 0..3 {
            let one = |k: usize| {
                if let Some(face) = &shared[k] {
                    mesh_spline(k, face);
                }
            };
            let workers = if parallel { shared.len() } else { 1 };
            crate::spread::spread_with(shared.len(), workers, &one);
            if cancel.is_cancelled() {
                return Err(OcctError::Cancelled);
            }
            let now = taken_now(&spline_slots);
            if now == asked || now.is_empty() {
                taken = now;
                break;
            }
            if pass == 2 {
                taken = vec![];
                break;
            }
            for s in &spline_slots {
                *s.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
            m = run_rest(shape, &now, &params.options(false, true), cancel)?;
            let mut made = shared_spline_faces(
                shape,
                params.deflection,
                params.angular,
                &now,
                &m,
                params.offsets,
                params.tori,
                parallel,
            )
            .into_iter()
            .peekable();
            shared = skip
                .iter()
                .map(|&f| {
                    if now.contains(&f) {
                        made.next_if(|s| s.face == f)
                    } else {
                        None
                    }
                })
                .collect();
            asked = now;
        }
        if taken.is_empty() {
            for s in &spline_slots {
                *s.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
        }
    } else {
        taken = taken_now(&spline_slots);
    }
    let ours: Vec<Option<Arc<FaceTriangles>>> = spline_slots
        .into_iter()
        .map(|s| s.into_inner().unwrap_or_else(|e| e.into_inner()))
        .collect();
    // where the mesher gave a face back, BRepMesh meshes it with the rest:
    // the whole shape where it gave back every one (with shared edges, the
    // last pass's mesh of the rest is that already)
    let m = if taken.len() == skip.len() || (share && !taken.is_empty()) {
        m
    } else if taken.is_empty() {
        run(shape, &params.options(false, true), cancel)?
    } else {
        run(&rest_of(&taken)?, &params.options(false, true), cancel)?
    };
    let faces_n = m.faces(0);
    let unpacked: Vec<u32> = (0..faces_n)
        .filter(|&i| !m.raw().face_packed(0, i))
        .collect();
    let slots: Vec<Mutex<Option<Result<sys::FaceMesh>>>> =
        unpacked.iter().map(|_| Mutex::new(None)).collect();
    let face = |k: usize| {
        let made = m.raw().pack_face(0, unpacked[k]).map_err(failed);
        *slots[k].lock().unwrap_or_else(|e| e.into_inner()) = Some(made);
    };
    let triangles = if unpacked.is_empty() {
        0
    } else {
        m.raw().triangle_count(0)
    };
    let face_workers = if parallel && triangles >= PACK_ALONE {
        1 + triangles.div_ceil(PACK_SHARE) as usize
    } else {
        1
    };
    // the box beside the packing left: both only read the mesh (with faces
    // the mesher took, the box of what is drawn, below)
    let bbox = crate::spread::spread_beside(unpacked.len(), face_workers, &face, || {
        if params.drawing && taken.is_empty() {
            m.bbox(0)
        } else {
            Ok(None)
        }
    })?;
    let later: Vec<sys::FaceMesh> = slots
        .into_iter()
        .map(|slot| {
            slot.into_inner()
                .unwrap_or_else(|e| e.into_inner())
                .expect("every face packed")
        })
        .collect::<Result<_>>()?;
    let mut later = later.iter();
    // BRepMesh's faces' corners: as the face stage packed them, or as
    // packed now
    let theirs: Vec<(&[f32], &[f32])> = (0..faces_n)
        .map(|i| {
            if m.raw().face_packed(0, i) {
                (
                    m.raw().packed_positions(0, i).as_slice(),
                    m.raw().packed_normals(0, i).as_slice(),
                )
            } else {
                let f = later.next().expect("a face not packed is packed now");
                (slice(&f.positions), slice(&f.normals))
            }
        })
        .collect();
    // every face in the shape's order, the mesher's where it took it; each
    // of BRepMesh's faces' place in the shape
    let mut faces: Vec<(&[f32], &[f32])> = Vec::with_capacity(theirs.len() + taken.len());
    let mut place: Vec<u32> = Vec::with_capacity(theirs.len());
    if taken.is_empty() {
        faces = theirs;
        place.extend(0..faces_n);
    } else {
        let mine: Vec<(u32, &FaceTriangles)> = skip
            .iter()
            .zip(&ours)
            .filter_map(|(&f, o)| o.as_deref().map(|t| (f, t)))
            .collect();
        let total = faces_n as usize + mine.len();
        let (mut next_ours, mut next_theirs) = (mine.iter().peekable(), theirs.into_iter());
        for k in 0..total as u32 {
            if next_ours.peek().is_some_and(|(at, _)| *at == k) {
                let (_, t) = next_ours.next().expect("peeked");
                faces.push((&t.positions, &t.normals));
            } else {
                faces.push(next_theirs.next().expect("a face of the rest"));
                place.push(k);
            }
        }
    }
    let edges: Vec<Vec<f32>> = edge_slots
        .into_iter()
        .map(|s| {
            s.into_inner()
                .unwrap_or_else(|e| e.into_inner())
                .expect("every edge discretized")
        })
        .collect::<Result<_>>()?;
    // with shared edges, each triangle across an edge from the mesher's
    // faces cut where a face put a point on it: the faces
    // meet at the same points
    let stitched: Vec<(usize, Vec<f32>, Vec<f32>)> = if share {
        let meshed: Vec<(&SplineFace, &FaceTriangles)> = shared
            .iter()
            .zip(&ours)
            .filter_map(|(s, o)| Some((s.as_ref()?, o.as_deref()?)))
            .collect();
        crate::stitch::stitch(&faces, &meshed)
    } else {
        vec![]
    };
    let mut cut = stitched.iter().peekable();
    let faces: Vec<(&[f32], &[f32])> = faces
        .iter()
        .enumerate()
        .map(|(k, f)| match cut.next_if(|c| c.0 == k) {
            Some((_, p, n)) => (&p[..], &n[..]),
            None => *f,
        })
        .collect();
    let mut changed: Vec<u32> = stitched.iter().map(|c| c.0 as u32).collect();
    if share {
        changed.extend(&taken);
    }
    changed.sort_unstable();
    changed.dedup();
    let corners: usize = faces.iter().map(|f| f.0.len()).sum();
    let mut t = Tessellation {
        positions: Vec::with_capacity(corners),
        normals: Vec::with_capacity(corners),
        face_corners: Vec::with_capacity(faces.len()),
        edge_positions: Vec::with_capacity(edges.iter().map(Vec::len).sum()),
        edge_points: Vec::with_capacity(edges.len()),
        vertex_positions: index.as_ref().map_or_else(Vec::new, |i| i.vertices(0)),
        bbox,
        mended: m.mended(0).into_iter().map(|j| place[j as usize]).collect(),
        splined: taken.clone(),
        stitched: changed,
    };
    for (positions, normals) in &faces {
        t.positions.extend_from_slice(positions);
        t.normals.extend_from_slice(normals);
        t.face_corners.push((positions.len() / 3) as u32);
    }
    for e in &edges {
        t.edge_positions.extend_from_slice(e);
        t.edge_points.push((e.len() / 3) as u32);
    }
    // with faces the mesher took, the box of what is drawn: every corner,
    // edge point and vertex as float32 (tessellate.py's `_box`, numpy's
    // min and max of the arrays it sends)
    if params.drawing && !taken.is_empty() {
        t.bbox = drawn_box(&[&t.positions, &t.edge_positions, &t.vertex_positions]);
    }
    Ok(t)
}

/// The box of float32 points, x, y, z each, as numpy's `min` and `max` of
/// them give it; `None` for no point.
fn drawn_box(parts: &[&[f32]]) -> Option<[[f64; 3]; 2]> {
    let mut low = [f32::INFINITY; 3];
    let mut high = [f32::NEG_INFINITY; 3];
    let mut any = false;
    for part in parts {
        for p in part.chunks_exact(3) {
            any = true;
            for a in 0..3 {
                low[a] = low[a].min(p[a]);
                high[a] = high[a].max(p[a]);
            }
        }
    }
    any.then(|| {
        [
            [low[0] as f64, low[1] as f64, low[2] as f64],
            [high[0] as f64, high[1] as f64, high[2] as f64],
        ]
    })
}

/// Meshes a private copy of `shape` as `Part.meshFaces` does and gives it
/// for drawing: each face's triangles as `Part.meshFaces` packs them,
/// each edge as `Edge.discretize(Deflection=)` gives it, its straying
/// chords halved ([`Polylines::Within`]), the vertices and the box. With `parallel`, BRepMesh's faces, the packing and the edges
/// are spread over rayon's pool; the result is the same either way.
pub fn tessellate(
    shape: &Shape,
    deflection: f64,
    angular: f64,
    parallel: bool,
    cancel: &Cancel,
) -> Result<Tessellation> {
    if !positive(deflection) {
        return Err(OcctError::Failed(
            "Standard_Failure: tolerance must be positive".into(),
        ));
    }
    if shape.is_null() {
        // as the bridge has always answered a null shape: nothing drawn
        return Ok(Tessellation::default());
    }
    let params = MeshParams {
        deflection,
        angular,
        parallel,
        stages: if parallel {
            Stages::From(STAGES_FROM)
        } else {
            Stages::Serial
        },
        drawing: true,
        polylines: Polylines::Within,
        repair: true,
        splines: None,
        shared_edges: false,
        offsets: false,
        tori: false,
    };
    drawn(shape, &params, cancel)
}

/// Every shape meshed for drawing (a part's bodies), each as [`tessellate`]
/// meshes it: its own pipeline, the biggest bodies first, every body,
/// face and edge spread over rayon's pool with no thread waiting behind
/// another's work ([`crate::spread`]). A null shape draws nothing.
pub fn tessellate_bodies(
    shapes: &[&Shape],
    params: &MeshParams,
    cancel: &Cancel,
) -> Vec<Result<Tessellation>> {
    let each: Vec<(&Shape, &MeshParams)> = shapes.iter().map(|s| (*s, params)).collect();
    tessellate_each(&each, cancel)
}

/// [`tessellate_bodies`] with each shape's own parameters: bodies meshed
/// at different deflections spread together, where one call per
/// deflection waited for its slowest body before the next began, and a
/// body alone at its deflection meshed alone. Each body
/// is meshed as it would be by itself, so the triangles are the same.
pub fn tessellate_each(
    shapes: &[(&Shape, &MeshParams)],
    cancel: &Cancel,
) -> Vec<Result<Tessellation>> {
    let one = |(s, params): (&Shape, &MeshParams)| -> Result<Tessellation> {
        if !positive(params.deflection) {
            return Err(OcctError::Failed(
                "Standard_Failure: tolerance must be positive".into(),
            ));
        }
        if s.is_null() {
            return Ok(Tessellation::default());
        }
        drawn(s, params, cancel)
    };
    if shapes.len() < 2 || shapes.iter().any(|(_, p)| !p.parallel) {
        return shapes.iter().map(|&x| one(x)).collect();
    }
    // the slowest bodies first: one left to the end would mesh alone
    let work: Vec<f64> = shapes
        .par_iter()
        .map(|(s, params)| {
            if s.is_null() || !positive(params.deflection) {
                0.0
            } else {
                sys::mesh_work(s.raw(), params.deflection)
            }
        })
        .collect();
    let mut order: Vec<usize> = (0..shapes.len()).collect();
    order.sort_by(|a, b| work[*b].total_cmp(&work[*a]));
    let slots: Vec<Mutex<Option<Result<Tessellation>>>> =
        shapes.iter().map(|_| Mutex::new(None)).collect();
    crate::spread::spread(order.len(), &|k| {
        let i = order[k];
        let made = one(shapes[i]);
        *slots[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(made);
    });
    slots
        .into_iter()
        .map(|s| {
            s.into_inner()
                .unwrap_or_else(|e| e.into_inner())
                .expect("every body ran")
        })
        .collect()
}
