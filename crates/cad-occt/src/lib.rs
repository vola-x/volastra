//! # cad-occt
//!
//! The app's engine's bridge to OCCT: a C++ layer of the app's over OCCT 8
//! (`cpp/`), reached through
//! `cxx`, the only code that knows OCCT. Its calls are coarse ("fillet
//! these edges with these radii, report progress, return the shape and
//! its history"), on opaque [`Shape`]s; every OCCT failure comes back as an
//! [`OcctError`], never a crash of the caller; every operation returns
//! OCCT's history as index maps ([`Operation`]), which naming
//! (`cad-topo`) turns into element ids. Long operations take a
//! [`Cancel`] token that OCCT's progress indicator asks.
//!
//! Elements are numbered as FreeCAD numbers them (`FaceN`: the N-th face
//! of `TopExp::MapShapes`), 1-based.
//!
//! Threads: a [`Shape`] may be read from any number of threads. The
//! bridge never writes into a shape it is given: meshing works on a
//! private copy, and every operation builds new shapes.
//!
//! ## Licence
//!
//! LGPL-2.1-or-later. Copyright (C) 2026 The Volastra authors.
//!
//! Parts are ported from FreeCAD (its `src/Mod/Part`) and changed since. FreeCAD's code in them is
//! copyright (c) Juergen Riegel, Werner Mayer, Victor Titov (DeepSOIC), Nathan Miller,
//! Jan Rheinländer, Zheng Lei (realthunder), Uwe Stöhr, Eivind Kvedalen, the FreeCAD
//! Project Association and FreeCAD's other authors.

pub mod attach;
mod attach_ffi;
mod ffi;
pub mod fills;
mod fills_ffi;
pub mod geom;
pub mod hlr;
mod hlr_ffi;
mod kept;
mod mesh;
mod ops;
mod ops_ffi;
pub mod rematch;
mod rematch_ffi;
pub mod sections;
mod sections_ffi;
pub mod sketch;
mod sketch_ffi;
pub mod solids;
mod solids_ffi;
pub mod spread;
pub mod step;
mod step_ffi;
mod stitch;
pub mod surfaces;
mod surfaces_ffi;
pub mod sweeps;
mod sweeps_ffi;

pub use ffi::ffi::{Curve3, EdgeInfo, FaceInfo, Gone, Link, MassProps};
pub use mesh::{
    Elementary, FaceTriangles, Merged, MeshParams, Meshed, Polylines, STAGES_FROM, SplineFace,
    SplineMesher, Stages, Tessellation, TrimPoint, forget_faces, freecad_angular, keep_faces,
    kept_faces, mesh_parts, mesh_shape, spline_faces, spline_faces_with, tessellate,
    tessellate_bodies, tessellate_each,
};
pub use ops::{
    Boolean, FilletReport, IDENTITY, Matrix, State, boolean, chamfer, compound_of, face_uv_dump,
    fillet_mend, fillet_occt, fillet_occt_made, fillet_radii, fillet_report, fillet_try,
    join_edges_at, join_wires, loose_edges, mend_paces, mirror_matrix, offset_2d, refine,
    refine_direct, revolve, rotation_matrix, scale, scale_along, split_keep, transform,
    translation, unsound, wrapped_faces,
};

use ffi::ffi as sys;

/// Why an OCCT call failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OcctError {
    /// OCCT (or the bridge) refused or failed, in its own words: the
    /// exception's type and message ("StdFail_NotDone: BRep_API: command
    /// not done").
    #[error("{0}")]
    Failed(String),
    /// The task's [`Cancel`] stopped it.
    #[error("{}", cad_words::occt::lib::CANCELLED)]
    Cancelled,
}

impl OcctError {
    /// What the user reads: the bridge's sentence by its id where it said
    /// one ([`surfaces::said`]), else OCCT's own words as they are (only
    /// English has them).
    pub fn text(&self) -> cad_words::Text {
        match self {
            Self::Failed(raw) => {
                surfaces::said(self).unwrap_or_else(|| cad_words::Text::verbatim(raw.clone()))
            }
            Self::Cancelled => cad_words::occt::lib::CANCELLED.into(),
        }
    }
}

pub type Result<T> = std::result::Result<T, OcctError>;

fn failed(e: cxx::Exception) -> OcctError {
    if e.what() == "Cancelled" {
        OcctError::Cancelled
    } else {
        OcctError::Failed(e.what().to_owned())
    }
}

/// What an element is: the bridge's numbering of kinds.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Vertex = 0,
    Edge = 1,
    Face = 2,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Vertex, Kind::Edge, Kind::Face];

    pub fn from_u8(k: u8) -> Option<Kind> {
        match k {
            0 => Some(Kind::Vertex),
            1 => Some(Kind::Edge),
            2 => Some(Kind::Face),
            _ => None,
        }
    }

    /// FreeCAD's word for it, as element names say it (`Face3`).
    pub fn word(self) -> &'static str {
        match self {
            Kind::Vertex => "Vertex",
            Kind::Edge => "Edge",
            Kind::Face => "Face",
        }
    }
}

/// How an output element came from an input one ([`Link::relation`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Relation {
    /// The very element, shared.
    Same,
    /// Modified into it.
    Modified,
    /// It generated it (an edge a prism's side face, a filleted edge its
    /// round).
    Generated,
    /// Its copy at a sweep's start.
    First,
    /// Its copy at a sweep's end.
    Last,
    /// Its copy under a transform: a mirror's or a pattern's image of it.
    Image,
}

impl Relation {
    pub fn of(link: &Link) -> Relation {
        match link.relation {
            0 => Relation::Same,
            1 => Relation::Modified,
            2 => Relation::Generated,
            3 => Relation::First,
            4 => Relation::Last,
            _ => Relation::Image,
        }
    }
}

impl Link {
    pub fn from_kind(&self) -> Kind {
        Kind::from_u8(self.from_kind).unwrap_or(Kind::Face)
    }

    pub fn to_kind(&self) -> Kind {
        Kind::from_u8(self.to_kind).unwrap_or(Kind::Face)
    }

    pub fn relation(&self) -> Relation {
        Relation::of(self)
    }
}

// SAFETY: a TopoDS_Shape held by value; its geometry is reference counted
// with atomic counts (Standard_Transient), and the bridge never writes
// into a shape it was given (meshing copies it first, every operation
// builds new shapes), so shapes may be sent and shared between threads.
unsafe impl Send for sys::Shape {}
unsafe impl Sync for sys::Shape {}
// SAFETY: the flag is atomics only, its methods const.
unsafe impl Send for sys::CancelFlag {}
unsafe impl Sync for sys::CancelFlag {}

/// An OCCT shape, by value: cloning it shares its geometry (OCCT's
/// handles), never duplicates it. The bridge never writes into a shape it
/// was given, so a clone shares the C++ shape itself, a reference count
/// (a part's bodies are cloned into every feature's result after them: a
/// clone across the bridge was most of Delete Body's time).
pub struct Shape(std::sync::Arc<Held>);

/// The C++ shape, and what is worked out of it once, kept beside it: a
/// shape is never written once made (above), so what it came to is what it
/// still comes to, for every clone.
struct Held {
    shape: cxx::UniquePtr<sys::Shape>,
    /// Which shape it is of all this process has held ([`Shape::serial`]).
    serial: u64,
    /// Its volume and how far that may be off, once asked
    /// ([`Shape::weighed`]): a freeform solid takes a tenth of a second and
    /// more to weigh, and a cut asks it of one shape more than once.
    volume: std::sync::OnceLock<[f64; 2]>,
    /// What a boolean of it found its volume to be ([`Shape::roughly`]).
    roughly: std::sync::OnceLock<[f64; 2]>,
}

impl Held {
    fn new(shape: cxx::UniquePtr<sys::Shape>) -> std::sync::Arc<Held> {
        static MADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        std::sync::Arc::new(Held {
            shape,
            serial: MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            volume: std::sync::OnceLock::new(),
            roughly: std::sync::OnceLock::new(),
        })
    }
}

impl Clone for Shape {
    fn clone(&self) -> Self {
        Shape(self.0.clone())
    }
}

impl std::fmt::Debug for Shape {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.is_null() {
            return write!(f, "Shape(null)");
        }
        write!(
            f,
            "Shape({} faces, {} edges, {} vertices)",
            self.count(Kind::Face),
            self.count(Kind::Edge),
            self.count(Kind::Vertex)
        )
    }
}

impl Default for Shape {
    fn default() -> Self {
        Shape::null()
    }
}

impl Shape {
    fn raw(&self) -> &sys::Shape {
        // a Shape always holds one (every constructor makes one)
        self.0
            .shape
            .as_ref()
            .expect("a shape always holds a TopoDS_Shape")
    }

    fn wrap(p: cxx::UniquePtr<sys::Shape>) -> Shape {
        if p.is_null() {
            Shape::null()
        } else {
            Shape(Held::new(p))
        }
    }

    pub fn null() -> Shape {
        Shape(Held::new(sys::null_shape()))
    }

    pub fn is_null(&self) -> bool {
        self.raw().is_null()
    }

    /// `TopAbs_ShapeEnum`: 0 compound, 1 compsolid, 2 solid, 3 shell, 4
    /// face, 5 wire, 6 edge, 7 vertex; 8 for the null shape.
    pub fn shape_type(&self) -> u8 {
        self.raw().shape_type()
    }

    /// A deep copy: new topology and geometry, no triangles.
    pub fn deep_copy(&self) -> Result<Shape> {
        sys::copy_shape(self.raw()).map(Shape::wrap).map_err(failed)
    }

    /// Whether the two are clones of one shape: the very same, not one
    /// that comes to the same.
    pub fn shares(&self, other: &Shape) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }

    /// Which shape it is, its clones' too and no other's while this process
    /// runs, one gone included: what is kept of a shape can be named by it.
    pub fn serial(&self) -> u64 {
        self.0.serial
    }

    /// The same topology (OCCT's `IsSame`).
    pub fn is_same(&self, other: &Shape) -> bool {
        sys::is_same(self.raw(), other.raw())
    }

    /// The same topology, placed and oriented the same (OCCT's `IsEqual`):
    /// one shape, where `is_same` also takes it reversed.
    pub fn is_equal(&self, other: &Shape) -> bool {
        sys::is_equal(self.raw(), other.raw())
    }

    /// A compound of `parts`, in order (a null part left out).
    pub fn compound<'a>(parts: impl IntoIterator<Item = &'a Shape>) -> Result<Shape> {
        let mut c = sys::new_compound();
        for p in parts {
            sys::compound_add(c.pin_mut(), p.raw()).map_err(failed)?;
        }
        Ok(Shape(Held::new(c)))
    }

    /// How many elements of `kind` it has.
    pub fn count(&self, kind: Kind) -> u32 {
        sys::count(self.raw(), kind as u8)
    }

    /// The tolerance OCCT holds each vertex, edge or face to (by `kind`), in
    /// map order: what an operation that must leave its input as it found
    /// it is checked by.
    pub fn tolerances(&self, kind: Kind) -> Vec<f64> {
        sys::tolerances(self.raw(), kind as u8)
    }

    /// The shapes a compound holds directly, in the order they were added.
    pub fn children(&self) -> Result<Vec<Shape>> {
        (0..sys::child_count(self.raw()))
            .map(|i| sys::child(self.raw(), i).map(Shape::wrap).map_err(failed))
            .collect()
    }

    /// How many solids it has.
    pub fn solids(&self) -> u32 {
        sys::count(self.raw(), 3)
    }

    /// Element `index` (1-based) of `kind`.
    pub fn sub_shape(&self, kind: Kind, index: u32) -> Result<Shape> {
        sys::sub_shape(self.raw(), kind as u8, index)
            .map(Shape::wrap)
            .map_err(failed)
    }

    /// OCCT's binary BRep of it, without triangles.
    pub fn to_binary(&self) -> Result<Vec<u8>> {
        // again where a boolean that a stop left running gave one of its
        // edges a curve meanwhile (`Changed` in `binary.cpp`)
        for _ in 0..8 {
            if let Some(bytes) = self.to_binary_once()? {
                return Ok(bytes);
            }
        }
        self.to_binary_by_occt()
    }

    /// [`Shape::to_binary`] tried once: none where the shape is not as it
    /// was when its bytes were counted, which a shape that nothing else uses
    /// always is.
    pub fn to_binary_once(&self) -> Result<Option<Vec<u8>>> {
        let mut writing = sys::start_writing(self.raw()).map_err(failed)?;
        let size = writing.size();
        let mut out = Vec::with_capacity(size);
        // SAFETY: `out` has room for `size` bytes, and every one of them is
        // written where `write` says so.
        unsafe {
            let to = out.as_mut_ptr();
            if !writing.pin_mut().write(to, size).map_err(failed)? {
                return Ok(None);
            }
            out.set_len(size);
        }
        Ok(Some(out))
    }

    /// What it says of itself, to the bit: every number, every element and
    /// what shares what, as [`Shape::to_binary`] has them, less two things
    /// OCCT keeps with a shape that others do to it: whether another shape
    /// holds it, and the curves a boolean gave its edges on surfaces of its
    /// tools, on which it has no face with that edge. None where only OCCT's own
    /// writer writes it, or it is being changed.
    pub fn itself(&self) -> Option<Vec<u8>> {
        let bytes = sys::write_itself(self.raw()).ok()?;
        (!bytes.is_empty()).then(|| bytes.as_slice().to_vec())
    }

    /// Whether the two are the same to the bit ([`Shape::itself`]).
    pub fn same_to_the_bit(&self, other: &Shape) -> bool {
        self.shares(other)
            || matches!((self.itself(), other.itself()), (Some(a), Some(b)) if a == b)
    }

    /// A shape from OCCT's binary BRep: the one that was written, to the last
    /// bit.
    pub fn from_binary(bytes: &[u8]) -> Result<Shape> {
        if bytes.is_empty() {
            return Err(OcctError::Failed("no bytes to read a shape from".into()));
        }
        sys::read_binary(bytes).map(Shape::wrap).map_err(failed)
    }

    /// [`Shape::to_binary`] by OCCT's own writer, which the bridge's stands
    /// in for: what it is checked against, byte for byte.
    pub fn to_binary_by_occt(&self) -> Result<Vec<u8>> {
        sys::write_binary_occt(self.raw())
            .map(|v| v.as_slice().to_vec())
            .map_err(failed)
    }

    /// A shape from FreeCAD's own binary BRep (`Shape.exportBinary`:
    /// OCCT's shape set, then the shape's index, location and
    /// orientation), as some of the test shapes are kept.
    pub fn from_freecad_binary(bytes: &[u8]) -> Result<Shape> {
        if bytes.is_empty() {
            return Err(OcctError::Failed("no bytes to read a shape from".into()));
        }
        sys::read_freecad_binary(bytes)
            .map(Shape::wrap)
            .map_err(failed)
    }

    /// Its elements, what each is, and what touches what.
    pub fn describe(&self) -> Result<Topology> {
        sys::describe(self.raw())
            .map(Topology::from_sys)
            .map_err(failed)
    }

    /// Volume, area, centre, inertia at unit density, and its exact box.
    pub fn mass_properties(&self) -> Result<MassProps> {
        sys::mass_properties(self.raw()).map_err(failed)
    }

    /// [`Shape::mass_properties`]' box alone, low corner and high, without
    /// its integrals (a Move's handle on a body of a thousand holes spent
    /// 0.3 s on them); all zero for an empty shape.
    pub fn bound_box(&self) -> Result<([f64; 3], [f64; 3])> {
        let b = sys::quick_box(self.raw()).map_err(failed)?;
        Ok(([b[0], b[1], b[2]], [b[3], b[4], b[5]]))
    }

    /// Weighed for Mass Properties: its area; a solid's volume (0 for a
    /// surface), centre and inertia put together solid by solid, a
    /// surface's face by face by area, about their common centre; with
    /// nothing to weigh, its box's centre.
    pub fn weigh(&self) -> Result<MassProps> {
        sys::weigh(self.raw()).map_err(failed)
    }

    /// [`Shape::weigh`] as a measure shows it: a surface's faces
    /// integrated span by span, as a solid's are, where OCCT's own takes
    /// at most 61 points each way and is some thousandths off on a freeform
    /// face. What a build reads (Scale's centroid) and
    /// what the geometry tests hold stay [`Shape::weigh`]'s.
    pub fn weigh_measured(&self) -> Result<MassProps> {
        sys::weigh_measured(self.raw()).map_err(failed)
    }

    /// Face `face`'s (1-based) exact area and centre of area (what a
    /// measure shows; `describe` leaves them out, a millisecond on a
    /// torus).
    pub fn face_props(&self, face: u32) -> Result<(f64, [f64; 3])> {
        let p = sys::face_props(self.raw(), face).map_err(failed)?;
        Ok((p[0], [p[1], p[2], p[3]]))
    }

    /// [`Shape::face_props`] integrated span by span, as a measure shows it: what builds compare and place by stays
    /// [`Shape::face_props`]'.
    pub fn face_measure(&self, face: u32) -> Result<(f64, [f64; 3])> {
        let p = sys::face_measure(self.raw(), face).map_err(failed)?;
        Ok((p[0], [p[1], p[2], p[3]]))
    }

    /// Which of `points` this shape hides from who looks at it from the way
    /// `toward` points (unit): a face of it is met on the way there.
    pub fn hides_points(&self, points: &[[f64; 3]], toward: [f64; 3]) -> Result<Vec<bool>> {
        let flat: Vec<f64> = points.iter().flatten().copied().collect();
        let hidden = sys::hides_points(self.raw(), &flat, toward).map_err(failed)?;
        Ok(hidden.into_iter().map(|h| h != 0).collect())
    }

    /// How far a cylindrical face runs (Measure's longest across a hole
    /// stays on it). Refused for any other face.
    pub fn cylinder_extent(&self, face: u32) -> Result<CylinderExtent> {
        let p = sys::cylinder_extent(self.raw(), face).map_err(failed)?;
        let at = |i: usize| [p[3 * i], p[3 * i + 1], p[3 * i + 2]];
        Ok(CylinderExtent {
            axis: [at(0), at(1)],
            sides: [at(2), at(3), at(4)],
            sweep: p[15],
        })
    }

    /// Whether OCCT's checker (`BRepCheck_Analyzer`) finds it valid.
    pub fn is_valid(&self) -> Result<bool> {
        sys::is_valid(self.raw()).map_err(failed)
    }
}

/// How far a cylindrical face runs: [`Shape::cylinder_extent`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CylinderExtent {
    /// Its axis level with its two ends.
    pub axis: [[f64; 3]; 2],
    /// A point of its first side, of its middle and of its last side,
    /// round the axis, at its middle height.
    pub sides: [[f64; 3]; 3],
    /// How far round the axis it goes, radians: a whole turn for a hole.
    pub sweep: f64,
}

/// A task's cancel token, as OCCT's progress indicator asks it: shared
/// between the task that runs and whoever stops it (`kernel.stop`).
#[derive(Clone)]
pub struct Cancel(cxx::SharedPtr<sys::CancelFlag>);

impl Default for Cancel {
    fn default() -> Self {
        Cancel::new()
    }
}

impl std::fmt::Debug for Cancel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cancel({})", self.is_cancelled())
    }
}

impl Cancel {
    pub fn new() -> Cancel {
        Cancel(sys::new_cancel_flag())
    }

    fn raw(&self) -> &sys::CancelFlag {
        self.0
            .as_ref()
            .expect("a cancel token always holds its flag")
    }

    pub fn cancel(&self) {
        self.raw().cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.raw().is_cancelled()
    }

    /// Cancels itself the `checks`-th time OCCT asks it from now: a cancel
    /// at a known point inside an operation, for tests.
    pub fn cancel_after(&self, checks: i64) {
        self.raw().cancel_after(checks);
    }

    /// How many times OCCT has asked it whether to stop.
    pub fn checks(&self) -> i64 {
        self.raw().checks()
    }
}

/// An operation's result and its history: [`Link`]s from the inputs'
/// elements to the result's, and the input elements it deleted.
pub struct Operation {
    pub shape: Shape,
    pub links: Vec<Link>,
    pub deleted: Vec<Gone>,
}

impl std::fmt::Debug for Operation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Operation")
            .field("shape", &self.shape)
            .field("links", &self.links.len())
            .field("deleted", &self.deleted.len())
            .finish()
    }
}

impl Operation {
    fn from_sys(o: sys::OpOutput) -> Operation {
        Operation {
            shape: Shape::wrap(o.shape),
            links: o.links.into_iter().collect(),
            deleted: o.deleted.into_iter().collect(),
        }
    }
}

/// A sketch's curves as edges joined end to end into wires
/// (`SketchObject::buildShape`), and which curve each edge is (by the
/// wires' edges' order; `None` where the bridge lost track, a wire FreeCAD's
/// fix rebuilt).
pub fn sketch_wires(curves: &[Curve3]) -> Result<(Shape, Vec<Option<usize>>)> {
    let w = sys::sketch_wires(curves).map_err(failed)?;
    let edges = w
        .edge_curve
        .iter()
        .map(|&c| usize::try_from(c).ok())
        .collect();
    Ok((Shape::wrap(w.shape), edges))
}

/// Planar faces of closed wires, holes in them (FreeCAD's Bull's-eye face
/// maker), on a private copy. Input 0 is `wires`.
pub fn make_faces(wires: &Shape) -> Result<Operation> {
    sys::make_faces(wires.raw())
        .map(Operation::from_sys)
        .map_err(failed)
}

/// The prism of `profile` along `vector` (FreeCAD's Extrusion). Input 0
/// is `profile`.
pub fn prism(profile: &Shape, vector: [f64; 3], cancel: &Cancel) -> Result<Operation> {
    sys::prism(profile.raw(), vector, cancel.raw())
        .map(Operation::from_sys)
        .map_err(|e| {
            if cancel.is_cancelled() {
                OcctError::Cancelled
            } else {
                failed(e)
            }
        })
}

/// Fillets `edges` (1-based indices of `base`'s edges) with `radii`
/// (FreeCAD's Part::Fillet). Input 0 is `base`.
pub fn fillet(base: &Shape, edges: &[u32], radii: &[f64], cancel: &Cancel) -> Result<Operation> {
    sys::fillet(base.raw(), edges, radii, cancel.raw())
        .map(Operation::from_sys)
        .map_err(|e| {
            if cancel.is_cancelled() {
                OcctError::Cancelled
            } else {
                failed(e)
            }
        })
}

/// A shape's elements in map order and what touches what.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Topology {
    pub solids: u32,
    pub shells: u32,
    pub wires: u32,
    pub faces: Vec<FaceInfo>,
    pub edges: Vec<EdgeInfo>,
    pub vertices: Vec<[f64; 3]>,
    edge_faces: Vec<u32>,
    edge_faces_at: Vec<u32>,
    face_edges: Vec<u32>,
    face_edges_at: Vec<u32>,
    face_edges_way: Vec<u8>,
    vertex_edges: Vec<u32>,
    vertex_edges_at: Vec<u32>,
}

impl Topology {
    fn from_sys(t: sys::Topology) -> Topology {
        let v: Vec<f64> = t.vertices.into_iter().collect();
        Topology {
            solids: t.solids,
            shells: t.shells,
            wires: t.wires,
            faces: t.faces.into_iter().collect(),
            edges: t.edges.into_iter().collect(),
            vertices: v.chunks_exact(3).map(|p| [p[0], p[1], p[2]]).collect(),
            edge_faces: t.edge_faces.into_iter().collect(),
            edge_faces_at: t.edge_faces_at.into_iter().collect(),
            face_edges: t.face_edges.into_iter().collect(),
            face_edges_at: t.face_edges_at.into_iter().collect(),
            face_edges_way: t.face_edges_way.into_iter().collect(),
            vertex_edges: t.vertex_edges.into_iter().collect(),
            vertex_edges_at: t.vertex_edges_at.into_iter().collect(),
        }
    }

    pub fn count(&self, kind: Kind) -> usize {
        match kind {
            Kind::Vertex => self.vertices.len(),
            Kind::Edge => self.edges.len(),
            Kind::Face => self.faces.len(),
        }
    }

    fn row<'a>(list: &'a [u32], at: &[u32], index: u32) -> &'a [u32] {
        let i = index as usize;
        match (i.checked_sub(1), at.get(i)) {
            (Some(k), Some(&end)) => &list[at[k] as usize..end as usize],
            _ => &[],
        }
    }

    /// The faces edge `index` (1-based) bounds, 1-based.
    pub fn faces_of_edge(&self, index: u32) -> &[u32] {
        Self::row(&self.edge_faces, &self.edge_faces_at, index)
    }

    /// The edges of face `index`.
    pub fn edges_of_face(&self, index: u32) -> &[u32] {
        Self::row(&self.face_edges, &self.face_edges_at, index)
    }

    /// The edges of face `index`, each with the vertices its boundary runs
    /// along it from and to, the material on the same side all the way round
    /// a solid's face: none along a seam, which it runs along both ways, and
    /// along an edge with no end.
    pub fn boundary_of_face(
        &self,
        index: u32,
    ) -> impl Iterator<Item = (u32, Option<(u32, u32)>)> + '_ {
        let start = (index as usize)
            .checked_sub(1)
            .and_then(|k| self.face_edges_at.get(k))
            .map_or(0, |at| *at as usize);
        self.edges_of_face(index)
            .iter()
            .enumerate()
            .map(move |(k, &e)| {
                let info = &self.edges[e as usize - 1];
                let (first, last) = (info.first_vertex, info.last_vertex);
                let runs = match self.face_edges_way.get(start + k) {
                    _ if first == 0 || last == 0 => None,
                    Some(1) => Some((first, last)),
                    Some(2) => Some((last, first)),
                    _ => None,
                };
                (e, runs)
            })
    }

    /// Whether edge `index` is a seam: the one face it bounds runs along it
    /// both ways (a cylinder's line where its surface closes), where an open
    /// edge of a surface bounds one face one way.
    pub fn is_seam(&self, index: u32) -> bool {
        let [face] = self.faces_of_edge(index) else {
            return false;
        };
        let start = (*face as usize)
            .checked_sub(1)
            .and_then(|k| self.face_edges_at.get(k))
            .map_or(0, |at| *at as usize);
        self.edges_of_face(*face)
            .iter()
            .position(|&e| e == index)
            .and_then(|k| self.face_edges_way.get(start + k))
            == Some(&3)
    }

    /// The edges that meet at vertex `index`.
    pub fn edges_of_vertex(&self, index: u32) -> &[u32] {
        Self::row(&self.vertex_edges, &self.vertex_edges_at, index)
    }

    /// The neighbours naming goes by for an element without history:
    /// a face's edges, an edge's faces, a vertex's edges.
    pub fn neighbours(&self, kind: Kind, index: u32) -> (Kind, &[u32]) {
        match kind {
            Kind::Face => (Kind::Edge, self.edges_of_face(index)),
            Kind::Edge => (Kind::Face, self.faces_of_edge(index)),
            Kind::Vertex => (Kind::Edge, self.edges_of_vertex(index)),
        }
    }
}
