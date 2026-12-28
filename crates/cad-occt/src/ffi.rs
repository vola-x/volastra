//! The bridge's declarations: what Rust and the app's C++ over OCCT
//! (`cpp/`) say to each other. Coarse calls on opaque shapes; every call
//! that can fail returns a `Result` (the C++ side turns every
//! `Standard_Failure` into one, `bridge.h`); every operation returns its
//! history as index maps ([`Link`], [`Gone`]).
//!
//! Elements are named by kind and index: kind 0 a vertex, 1 an edge, 2 a
//! face; the index 1-based in `TopExp::MapShapes` order of the shape they
//! belong to (FreeCAD's `VertexN`, `EdgeN`, `FaceN` count the same way).

// cxx's bridge is a module of its own, named for what it is
#[allow(clippy::module_inception, clippy::too_many_arguments)]
#[cxx::bridge(namespace = "cad_occt")]
pub(crate) mod ffi {
    /// One curve of a sketch, placed in 3D (the sketch's placement
    /// applied): what [`sketch_wires`] builds edges of.
    #[derive(Clone, Debug, Default)]
    struct Curve3 {
        /// 0 a line from `start` to `end`; 1 a full circle; 2 an arc of a
        /// circle from angle `first` to `last`, counter-clockwise about
        /// `normal` from `x_axis`.
        kind: u8,
        start: [f64; 3],
        end: [f64; 3],
        centre: [f64; 3],
        normal: [f64; 3],
        x_axis: [f64; 3],
        radius: f64,
        first: f64,
        last: f64,
    }

    /// A sketch's wires and which curve each of their edges is.
    struct Wires {
        shape: UniquePtr<Shape>,
        /// For each edge of `shape`, in its map's order: the curve (index
        /// into the input) it was made of, -1 for none.
        edge_curve: Vec<i32>,
    }

    /// One step of an operation's history: element `from` (kind
    /// `from_kind`) of input `input` became element `to` of the result.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    struct Link {
        input: u8,
        from_kind: u8,
        from: u32,
        /// 0 the same element (shared); 1 modified into it; 2 generated
        /// it; 3 its copy at a sweep's start; 4 its copy at the end.
        relation: u8,
        to_kind: u8,
        to: u32,
    }

    /// An input element the operation deleted.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    struct Gone {
        input: u8,
        kind: u8,
        index: u32,
    }

    /// What an operation made and how.
    struct OpOutput {
        shape: UniquePtr<Shape>,
        links: Vec<Link>,
        deleted: Vec<Gone>,
    }

    /// A face as naming and references see it.
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    struct FaceInfo {
        /// OCCT's surface type (`GeomAbs_SurfaceType`): 0 plane, 1
        /// cylinder, 2 cone, 3 sphere, 4 torus, 5 Bezier, 6 B-spline, 7
        /// revolution, 8 extrusion, 9 offset, 10 other.
        surface: u8,
        /// Not worked out here (0): `Shape::face_props` gives the area.
        area: f64,
        /// A point of it: its surface at the middle of its parameters
        /// (cheap and lasting; `Shape::face_props` gives its centre of
        /// area).
        centre: [f64; 3],
        /// A plane's normal out of the material (the face's orientation
        /// applied); a cylinder's, cone's or torus's axis.
        direction: [f64; 3],
        /// A plane's origin; a cylinder's, cone's or sphere's location.
        location: [f64; 3],
        /// A cylinder's, sphere's radius; a torus's major one.
        radius: f64,
        low: [f64; 3],
        high: [f64; 3],
    }

    /// An edge as naming and references see it.
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    struct EdgeInfo {
        /// OCCT's curve type (`GeomAbs_CurveType`): 0 line, 1 circle, 2
        /// ellipse, 3 hyperbola, 4 parabola, 5 Bezier, 6 B-spline, 7
        /// offset, 8 other.
        curve: u8,
        length: f64,
        /// Its point at the middle of its parameter range.
        middle: [f64; 3],
        start: [f64; 3],
        end: [f64; 3],
        /// A line's direction; a circle's axis.
        direction: [f64; 3],
        /// A circle's centre.
        location: [f64; 3],
        radius: f64,
        low: [f64; 3],
        high: [f64; 3],
        degenerated: bool,
        /// Its first and last vertex (1-based, 0 none).
        first_vertex: u32,
        last_vertex: u32,
    }

    /// A shape's elements in map order, what each is, and what touches
    /// what. Adjacency in compressed rows: element `i`'s neighbours are
    /// `list[at[i]..at[i + 1]]`, 1-based.
    struct Topology {
        solids: u32,
        shells: u32,
        wires: u32,
        faces: Vec<FaceInfo>,
        edges: Vec<EdgeInfo>,
        /// x, y, z a vertex.
        vertices: Vec<f64>,
        edge_faces: Vec<u32>,
        edge_faces_at: Vec<u32>,
        face_edges: Vec<u32>,
        face_edges_at: Vec<u32>,
        /// Which way face `i`'s boundary runs along each of its edges, in
        /// `face_edges`' order: 1 from its first vertex to its last, 2 back,
        /// 3 both (a seam).
        face_edges_way: Vec<u8>,
        vertex_edges: Vec<u32>,
        vertex_edges_at: Vec<u32>,
    }

    /// Mass properties at unit density.
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    struct MassProps {
        volume: f64,
        area: f64,
        /// The centre of the volume (of the area where there is none).
        centre: [f64; 3],
        /// The inertia tensor about `centre`, row by row.
        inertia: [f64; 9],
        low: [f64; 3],
        high: [f64; 3],
    }

    /// One face's triangles for drawing, as `Part.meshFaces` packs a face
    /// (freecad/patches 0006): every triangle's three corners in turn,
    /// their places and their normals, x, y, z each.
    struct FaceMesh {
        // C++ vectors, not rust::Vec: filled a float at a time, a rust::Vec
        // pays a call across the bridge for each
        positions: UniquePtr<CxxVector<f32>>,
        normals: UniquePtr<CxxVector<f32>>,
    }

    /// A shape's triangles as `Shape.tessellate` gives them (FreeCAD's
    /// `TopoShape::getFaces`): its faces' points merged, each triangle
    /// three indices into them.
    struct MergedMesh {
        /// x, y, z a point.
        points: UniquePtr<CxxVector<f64>>,
        /// Three a triangle.
        facets: UniquePtr<CxxVector<u32>>,
    }

    /// How a shape is meshed ([`mesh_shape`]).
    #[derive(Clone, Copy, Debug)]
    struct MeshOptions {
        /// mm.
        deflection: f64,
        /// Radians.
        angular: f64,
        /// BRepMesh's faces on rayon's pool.
        faces_in_parallel: bool,
        /// OCCT's other stages (edges, healing, pre- and post-processing)
        /// on OCCT's own pool: 0 never, 1 always, 2 when the shape has at
        /// least `stages_from` faces.
        stages: u8,
        stages_from: u32,
        /// Each shape a compound holds is a part of its own (a part's
        /// bodies, meshed in one pipeline).
        parts: bool,
        /// Each face packed as `Part.meshFaces` packs it by the face
        /// stage's worker right after meshing it (`Meshed::face_packed`).
        pack: bool,
        /// A plane whose triangles cover it other than once (overlapping)
        /// meshed again by OCCT's Delabella.
        repair: bool,
        /// Faces' triangles are kept for the next mesh, and taken from the
        /// last (`kept_faces.h`).
        keep: bool,
    }

    /// A face on a B-spline surface: its surface's control net, made
    /// non-periodic, and the loops that trim it in its parameters.
    struct SplineFaceData {
        /// Its index among the shape's faces (map order, 0-based).
        face: u32,
        degree_u: u32,
        degree_v: u32,
        /// Each knot as often as its multiplicity.
        knots_u: Vec<f64>,
        knots_v: Vec<f64>,
        /// x, y, z a pole, v fastest.
        poles: Vec<f64>,
        /// One a pole; none for a polynomial surface.
        weights: Vec<f64>,
        /// The points each loop has, in turn.
        loop_points: Vec<u32>,
        /// u, v a point, the loops one after another.
        loops: Vec<f64>,
        /// The face is its surface turned round.
        reversed: bool,
        /// `shared_spline_faces`': x, y, z each loop
        /// point's place, as `loops` holds them; empty from
        /// `spline_faces`.
        points: Vec<f64>,
        /// Whether each loop point is one of its edge's, which every face
        /// along it is meshed with (1), or one put between them for the
        /// face's trim, on the straight line between (0).
        shared: Vec<u8>,
        /// The faces beside it, sharing an edge with it (map order,
        /// 0-based).
        neighbours: Vec<u32>,
        /// How far the face is from the surface `poles` make, along its
        /// normal (an offset surface's basis); 0 on it.
        offset: f64,
        /// Not a net (`tori`): 4 a torus, 3 a sphere, its
        /// frame and radii below, the net's fields empty; 0 a net.
        kind: u8,
        /// The surface's origin, x, y and z directions, the face's place
        /// applied (u turns from x towards y).
        frame: [f64; 12],
        /// A torus's major and minor radii, a sphere's radius.
        r1: f64,
        r2: f64,
    }

    /// The box of what a meshed shape draws; `empty` when it draws
    /// nothing.
    struct MeshBounds {
        low: [f64; 3],
        high: [f64; 3],
        empty: bool,
    }

    extern "Rust" {
        /// Runs meshing's face stage of `count` faces: its workers on the
        /// thread pool when `parallel`, else one (`ffi.rs`).
        fn run_faces(job: &FaceJob, count: usize, parallel: bool);
    }

    unsafe extern "C++" {
        include!("cad-occt/cpp/bridge.h");

        /// A `TopoDS_Shape`, held by value: copying it shares its
        /// geometry (OCCT's handles), never duplicates it.
        type Shape;
        /// A task's cancel token as OCCT sees it: the bridge's progress
        /// indicator asks it in `UserBreak`.
        type CancelFlag;

        fn new_cancel_flag() -> SharedPtr<CancelFlag>;
        fn cancel(self: &CancelFlag);
        fn is_cancelled(self: &CancelFlag) -> bool;
        /// Cancels itself when asked the `checks`-th time from now: a
        /// cancel at a known point inside an operation, for tests.
        fn cancel_after(self: &CancelFlag, checks: i64);
        /// How many times OCCT has asked it.
        fn checks(self: &CancelFlag) -> i64;

        fn null_shape() -> UniquePtr<Shape>;
        fn is_null(self: &Shape) -> bool;
        /// `TopAbs_ShapeEnum`: 0 compound .. 7 vertex, 8 shape.
        fn shape_type(self: &Shape) -> u8;
        /// A deep copy: new topology and geometry, no triangulation.
        fn copy_shape(shape: &Shape) -> Result<UniquePtr<Shape>>;
        fn is_same(a: &Shape, b: &Shape) -> bool;
        fn is_equal(a: &Shape, b: &Shape) -> bool;
        fn new_compound() -> UniquePtr<Shape>;
        fn compound_add(compound: Pin<&mut Shape>, part: &Shape) -> Result<()>;
        /// Element `index` (1-based) of kind `kind` (0 vertex, 1 edge, 2
        /// face, 3 solid).
        fn sub_shape(shape: &Shape, kind: u8, index: u32) -> Result<UniquePtr<Shape>>;
        fn count(shape: &Shape, kind: u8) -> u32;
        /// The tolerance of each element of kind `kind` (vertices, edges or
        /// faces), in map order.
        fn tolerances(shape: &Shape, kind: u8) -> Vec<f64>;
        /// How many shapes a compound holds directly.
        fn child_count(shape: &Shape) -> u32;
        /// A compound's `index`-th shape (0-based), in the order added.
        fn child(shape: &Shape, index: u32) -> Result<UniquePtr<Shape>>;

        /// A shape about to be written as OCCT's binary BRep (`BinTools`),
        /// without triangles.
        type Writing;
        fn start_writing(shape: &Shape) -> Result<UniquePtr<Writing>>;
        /// How many bytes it takes.
        fn size(self: &Writing) -> usize;
        /// Writes them at `to`, which has room for `room`: its `size`. False
        /// where the shape changed since they were counted: start again.
        ///
        /// # Safety
        /// `to` must be valid for writes of `room` bytes.
        unsafe fn write(self: Pin<&mut Writing>, to: *mut u8, room: usize) -> Result<bool>;
        /// What a shape says of itself, less what others did to it; empty
        /// where that cannot be told.
        fn write_itself(shape: &Shape) -> Result<UniquePtr<CxxVector<u8>>>;
        fn read_binary(bytes: &[u8]) -> Result<UniquePtr<Shape>>;
        /// The bytes by OCCT's own `BinTools`.
        fn write_binary_occt(shape: &Shape) -> Result<UniquePtr<CxxVector<u8>>>;

        fn describe(shape: &Shape) -> Result<Topology>;
        fn mass_properties(shape: &Shape) -> Result<MassProps>;
        /// `mass_properties`' box alone, low then high: no integration.
        fn quick_box(shape: &Shape) -> Result<[f64; 6]>;
        /// A body weighed: its solids (else its faces) part by part.
        fn weigh(shape: &Shape) -> Result<MassProps>;
        /// The same, a surface's faces integrated span by span, as a
        /// measure shows them.
        fn weigh_measured(shape: &Shape) -> Result<MassProps>;
        /// `BRepCheck_Analyzer`'s verdict.
        fn is_valid(shape: &Shape) -> Result<bool>;
        /// Face `face`'s (1-based) exact area and centre of area.
        fn face_props(shape: &Shape, face: u32) -> Result<[f64; 4]>;
        /// The same integrated span by span, as a measure shows it.
        fn face_measure(shape: &Shape, face: u32) -> Result<[f64; 4]>;
        /// How far a cylindrical face runs: its axis level with its two
        /// ends, a point of its first side, middle and last side, x, y, z
        /// each, then how far round it goes (radians).
        fn cylinder_extent(shape: &Shape, face: u32) -> Result<[f64; 16]>;
        /// Which of `points` (x, y, z each) `shape` hides from who looks at
        /// it from the way `toward` points.
        fn hides_points(shape: &Shape, points: &[f64], toward: [f64; 3]) -> Result<Vec<u8>>;

        /// Edges of the curves, joined end to end into wires as FreeCAD's
        /// sketch joins them (`SketchObject::buildShape`).
        fn sketch_wires(curves: &[Curve3]) -> Result<Wires>;
        /// Planar faces of closed wires, holes in them, as FreeCAD's
        /// Bull's-eye face maker makes them; on a private copy of `wires`.
        /// History: input 0 is `wires`.
        fn make_faces(wires: &Shape) -> Result<OpOutput>;
        /// The prism of `profile` along `vector` (`BRepPrimAPI_MakePrism`,
        /// as FreeCAD's Extrusion). History: input 0 is `profile`.
        fn prism(profile: &Shape, vector: [f64; 3], cancel: &CancelFlag) -> Result<OpOutput>;
        /// Fillets edges (1-based indices into `base`'s edges) with their
        /// radii (`BRepFilletAPI_MakeFillet`, as FreeCAD's Part::Fillet).
        /// History: input 0 is `base`. Cancelled, it fails saying so.
        fn fillet(
            base: &Shape,
            edges: &[u32],
            radii: &[f64],
            cancel: &CancelFlag,
        ) -> Result<OpOutput>;

        /// FreeCAD's own binary BRep (`TopoShape::exportBinary`), as
        /// some of the test shapes are kept.
        fn read_freecad_binary(bytes: &[u8]) -> Result<UniquePtr<Shape>>;

        /// Meshing's face stage: its faces, biggest first.
        type FaceJob;
        fn count(self: &FaceJob) -> usize;
        /// How many threads its faces keep busy, by its estimates.
        fn workers(self: &FaceJob) -> usize;
        /// The `k`-th face meshed (never throws: a face that fails is
        /// marked failed).
        fn face(self: &FaceJob, k: usize);

        /// Roughly how much work meshing `shape` at `deflection` is.
        fn mesh_work(shape: &Shape, deflection: f64) -> f64;

        /// Shapes meshed together, a private copy of them: read only, by
        /// any number of threads at once.
        type Meshed;
        /// Meshes a private copy of `shape` as `Part.meshFaces` does
        /// (`BRepMesh_IncrementalMesh`, the same parameters), in one
        /// pipeline: with `options.parts`, each shape the compound holds a
        /// part of its own.
        fn mesh_shape(
            shape: &Shape,
            options: &MeshOptions,
            cancel: &CancelFlag,
        ) -> Result<UniquePtr<Meshed>>;
        /// Lets go of the triangles made of faces lately, which the next
        /// mesh takes (`kept_faces.h`).
        fn forget_faces();
        /// How many bytes of them are kept, about.
        fn kept_face_bytes() -> usize;
        fn part_count(self: &Meshed) -> u32;
        fn face_count(self: &Meshed, part: u32) -> u32;
        fn edge_count(self: &Meshed, part: u32) -> u32;
        /// Face `face` (0-based, map order) of a part, as `Part.meshFaces`
        /// packs it.
        fn pack_face(self: &Meshed, part: u32, face: u32) -> Result<FaceMesh>;
        /// Whether the face stage packed that face (`MeshOptions::pack`),
        /// and what it packed: empty where it did not.
        fn face_packed(self: &Meshed, part: u32, face: u32) -> bool;
        fn packed_positions(self: &Meshed, part: u32, face: u32) -> &CxxVector<f32>;
        fn packed_normals(self: &Meshed, part: u32, face: u32) -> &CxxVector<f32>;
        /// Whether that face was meshed again by the repair
        /// (`MeshOptions::repair`).
        fn face_mended(self: &Meshed, part: u32, face: u32) -> bool;
        /// Edge `edge` (0-based) as `Edge.discretize(Deflection=)` gives it;
        /// `within`: each chord further than `deflection` from the curve
        /// halved until none is, nor turns more than
        /// `turn` (radians, 0: as it will).
        fn edge_polyline(
            self: &Meshed,
            part: u32,
            edge: u32,
            deflection: f64,
            within: bool,
            turn: f64,
        ) -> Result<UniquePtr<CxxVector<f32>>>;
        fn vertex_positions(self: &Meshed, part: u32) -> UniquePtr<CxxVector<f32>>;
        fn bounds(self: &Meshed, part: u32) -> Result<MeshBounds>;
        /// The triangles as `Shape.tessellate` gives them.
        fn merged(self: &Meshed, part: u32) -> Result<MergedMesh>;
        fn triangle_count(self: &Meshed, part: u32) -> u32;
        /// `shape` indexed as a part, nothing meshed: its edges and
        /// vertices read from it directly.
        fn index_shape(shape: &Shape) -> UniquePtr<Meshed>;
        /// Edge `edge` (1-based) as a mesh at `deflection` draws it (within
        /// the tolerance, no chord turning more than `turn`), not meshing the
        /// shape.
        fn edge_drawn(
            shape: &Shape,
            edge: u32,
            deflection: f64,
            turn: f64,
        ) -> Result<UniquePtr<CxxVector<f32>>>;

        /// The faces of `shape` Velarium meshes at `deflection` (on a B-spline surface of 8
        /// knot spans or more, or 100 tolerances across), each as it hands
        /// it over (velarium.py's `mesh_face` and `_trim`); none whose trim
        /// it cannot follow. With `offsets`, an offset of such a surface too
        /// (the engine's); with `tori`, every face on a torus or sphere (the
        /// engine's).
        fn spline_faces(
            shape: &Shape,
            deflection: f64,
            offsets: bool,
            tori: bool,
        ) -> Vec<SplineFaceData>;
        /// The faces (map order) `spline_faces` would give, their trims
        /// not yet followed: tessellate.py's `_ours` alone.
        fn spline_candidates(
            shape: &Shape,
            deflection: f64,
            offsets: bool,
            tori: bool,
            parallel: bool,
        ) -> Vec<u32>;
        /// A compound of `shape`'s faces (map order) but those listed, as
        /// `Part.Compound(rest)` makes it.
        fn faces_but(shape: &Shape, skip: &[u32]) -> Result<UniquePtr<Shape>>;
        /// `faces_but(shape, skip)` meshed as `mesh_shape` meshes it, one
        /// part, keeping where BRepMesh put its points along each edge the
        /// faces left out share with it.
        fn mesh_rest(
            shape: &Shape,
            skip: &[u32],
            options: &MeshOptions,
            cancel: &CancelFlag,
        ) -> Result<UniquePtr<Meshed>>;
        /// The faces listed (map order) as `spline_faces` hands them to
        /// Velarium, their loops' points along each edge the ones every
        /// face beside it is meshed with: BRepMesh's where `rest`
        /// (`mesh_rest`'s) meshed a face there, else ones made once for
        /// all of them.
        fn shared_spline_faces(
            shape: &Shape,
            deflection: f64,
            angular: f64,
            faces: &[u32],
            rest: &Meshed,
            offsets: bool,
            tori: bool,
            parallel: bool,
        ) -> Vec<SplineFaceData>;
    }
}

/// Meshing's face stage, called from the bridge's C++ (`mesh.cpp`'s
/// `FaceStage`): its faces, biggest first, spread over rayon's pool
/// ([`crate::spread`]: the stage's thread never takes up other work while
/// it waits for its faces), or one after another. A face catches whatever
/// OCCT throws, so nothing unwinds through here.
fn run_faces(job: &ffi::FaceJob, count: usize, parallel: bool) {
    let count = count.min(job.count());
    if parallel {
        crate::spread::spread_with(count, job.workers(), &|k| job.face(k));
    } else {
        for k in 0..count {
            job.face(k);
        }
    }
}
