//! The bridge's second half: the operations, measures and geometry that
//! the bridge adds (`cpp/ops.cpp`, `cpp/geom.cpp`), decoded by `ops.rs`
//! and `geom.rs`. Histories cross as flat `u32` runs (a C++ vector each,
//! copied once), the shapes and handles as opaque values.

#[allow(clippy::module_inception)]
#[cxx::bridge(namespace = "cad_occt")]
pub(crate) mod ffi {
    /// What an operation made: its shape, its history as runs of six
    /// (input, from kind, from, relation, to kind, to) and what it deleted
    /// as runs of three (input, kind, index). And, from a boolean that found
    /// it on its way, what its arguments weigh and what its result does, each
    /// a volume and how far that may be off (`Sound::weighed`); else none.
    struct Made {
        shape: UniquePtr<Shape>,
        links: UniquePtr<CxxVector<u32>>,
        deleted: UniquePtr<CxxVector<u32>>,
        weighed: UniquePtr<CxxVector<f64>>,
    }

    /// One curve of cad-occt's description (`geom.rs`), flat: a
    /// trimmed or offset curve's basis is the next record of the
    /// chain.
    #[derive(Clone, Debug, Default)]
    struct CurveRec {
        /// 0 line, 1 circle, 2 ellipse, 3 hyperbola, 4 parabola, 5 Bezier,
        /// 6 B-spline, 7 trimmed, 8 offset.
        kind: u8,
        /// location, main direction (z), x direction.
        frame: [f64; 9],
        /// A circle's radius; a conic's major radius or focal length.
        r1: f64,
        /// A conic's minor radius; an offset's distance.
        r2: f64,
        /// x, y, z a pole.
        poles: Vec<f64>,
        weights: Vec<f64>,
        knots: Vec<f64>,
        multiplicities: Vec<i32>,
        degree: i32,
        periodic: bool,
        /// A trimmed curve's range.
        first: f64,
        last: f64,
    }

    /// One surface of cad-occt's description, flat as [`CurveRec`]: an
    /// offset or trimmed surface's basis is the next record; a surface of
    /// revolution's or extrusion's curve is `curve`.
    #[derive(Clone, Debug, Default)]
    struct SurfaceRec {
        /// 0 plane, 1 cylinder, 2 cone, 3 sphere, 4 torus, 5 Bezier, 6
        /// B-spline, 7 revolution, 8 extrusion, 9 offset, 10 trimmed.
        kind: u8,
        frame: [f64; 9],
        /// An elementary surface's frame is left-handed (its y is x by z).
        left: bool,
        r1: f64,
        r2: f64,
        /// A cone's semi-angle; an offset's distance.
        angle: f64,
        /// x, y, z a pole, row by row (u rows of v poles).
        poles: Vec<f64>,
        u_count: i32,
        v_count: i32,
        weights: Vec<f64>,
        u_knots: Vec<f64>,
        v_knots: Vec<f64>,
        u_multiplicities: Vec<i32>,
        v_multiplicities: Vec<i32>,
        u_degree: i32,
        v_degree: i32,
        u_periodic: bool,
        v_periodic: bool,
        /// A trimmed surface's ranges.
        bounds: [f64; 4],
        curve: Vec<CurveRec>,
    }

    /// What OCCT's fillet says of one build with its own settings
    /// (`fillet_report`): how far it got and, where it stopped, why.
    #[derive(Clone, Debug, Default)]
    struct FilletReport {
        /// 0 built and valid; 1 a contour could not be walked; 2 a corner
        /// could not be closed; 3 it failed after both (putting the faces
        /// together); 4 built and not a valid solid; 5 an edge refused as it
        /// was added.
        stage: u8,
        /// OCCT's words, where it threw.
        message: String,
        /// Each contour OCCT made of the edges, as runs: its edge count,
        /// then its edges (1-based, of the base), tangent ones carried on to
        /// included.
        contours: Vec<u32>,
        /// Each contour it could not walk, as pairs: the contour (1-based),
        /// its `ChFiDS_ErrorStatus` (1 error, 2 walking, 3 no start, 4
        /// twisted).
        faulty: Vec<u32>,
        /// x, y, z of each corner it could not close.
        vertices: Vec<f64>,
        /// Whether it left a partial result.
        partial: bool,
    }

    unsafe extern "C++" {
        include!("cad-occt/cpp/ops.h");
        include!("cad-occt/cpp/geom.h");

        type Shape = crate::ffi::ffi::Shape;
        type CancelFlag = crate::ffi::ffi::CancelFlag;
        /// An OCCT curve (`Geom_Curve`), held by its handle.
        type CurveHandle;
        /// An OCCT surface (`Geom_Surface`), held by its handle.
        type SurfaceHandle;

        fn transform_shape(shape: &Shape, matrix: [f64; 12], image: bool) -> Result<Made>;
        fn scale_shape(
            shape: &Shape,
            centre: [f64; 3],
            factors: [f64; 3],
            frame: [f64; 9],
        ) -> Result<Made>;
        fn boolean_op(
            op: u8,
            arguments: &Shape,
            tools: &Shape,
            cancel: &CancelFlag,
        ) -> Result<Made>;
        fn refine_shape(shape: &Shape) -> Result<Made>;
        fn join_edges_at(shape: &Shape, points: &[f64]) -> Result<Made>;
        fn compound_made(arguments: &Shape, tools: &Shape) -> Result<Made>;
        fn refine_shape_direct(shape: &Shape) -> Result<Made>;
        fn mend_paces(shape: &Shape) -> Result<Made>;
        fn fillet_edges(
            base: &Shape,
            edges: &[u32],
            start_radii: &[f64],
            end_radii: &[f64],
            cancel: &CancelFlag,
        ) -> Result<Made>;
        fn fillet_report(
            base: &Shape,
            edges: &[u32],
            start_radii: &[f64],
            end_radii: &[f64],
        ) -> Result<FilletReport>;
        fn face_uv_dump(shape: &Shape, face: u32) -> Result<String>;
        fn wrapped_faces(shape: &Shape) -> Result<Vec<u32>>;
        fn fillet_occt(
            base: &Shape,
            edges: &[u32],
            start_radii: &[f64],
            end_radii: &[f64],
        ) -> Result<UniquePtr<Shape>>;
        fn fillet_occt_made(
            base: &Shape,
            edges: &[u32],
            start_radii: &[f64],
            end_radii: &[f64],
        ) -> Result<Vec<u32>>;
        fn fillet_mend(base: &Shape, result: &Shape, which: u8) -> Result<bool>;
        fn loose_edges(base: &Shape, result: &Shape, limit: f64) -> Result<Vec<f64>>;
        fn fillet_try(
            base: &Shape,
            edges: &[u32],
            start_radii: &[f64],
            end_radii: &[f64],
            params: &[f64],
            shape: u8,
        ) -> Result<Vec<f64>>;
        fn chamfer_edges(
            base: &Shape,
            edges: &[u32],
            faces: &[u32],
            first: &[f64],
            second: &[f64],
            angle: bool,
            cancel: &CancelFlag,
        ) -> Result<Made>;
        fn revolve_shape(
            profile: &Shape,
            point: [f64; 3],
            direction: [f64; 3],
            angle: f64,
            cancel: &CancelFlag,
        ) -> Result<Made>;
        fn split_keep(
            shape: &Shape,
            tools: &Shape,
            keep_points: &[f64],
            cancel: &CancelFlag,
        ) -> Result<Made>;
        fn offset_2d(shape: &Shape, distance: f64, intersection: bool, fill: bool) -> Result<Made>;
        fn join_wires(edges: &Shape) -> Result<Made>;

        fn check_valid(shape: &Shape, parallel: bool) -> Result<bool>;
        fn shape_weighed(shape: &Shape) -> Result<[f64; 2]>;
        fn shape_weighed_roughly(shape: &Shape) -> Result<[f64; 2]>;
        fn solid_closure(shape: &Shape) -> Result<[f64; 3]>;
        fn shape_distance(a: &Shape, b: &Shape) -> Result<f64>;
        fn shapes_touch(a: &Shape, b: &Shape, tolerance: f64) -> Result<bool>;
        fn nearest_points(a: &Shape, b: &Shape) -> Result<[f64; 7]>;
        fn point_distances(shape: &Shape, points: &[f64]) -> Result<UniquePtr<CxxVector<f64>>>;
        fn classify_point(shape: &Shape, point: [f64; 3], tolerance: f64) -> Result<u8>;
        fn sample_points(
            shape: &Shape,
            per_edge: u32,
            per_face: u32,
        ) -> Result<UniquePtr<CxxVector<f64>>>;
        fn edge_points(shape: &Shape, edge: u32, count: u32) -> Result<UniquePtr<CxxVector<f64>>>;
        fn read_brep_text(text: &str) -> Result<UniquePtr<Shape>>;
        fn write_brep_text(shape: &Shape) -> Result<String>;
        fn plane_face(origin: [f64; 3], normal: [f64; 3], half: f64) -> Result<UniquePtr<Shape>>;
        fn face_extended(
            shape: &Shape,
            face: u32,
            reach: f64,
            toward: [f64; 3],
            way: [f64; 3],
        ) -> Result<UniquePtr<Shape>>;

        fn curve_make(chain: &[CurveRec]) -> Result<UniquePtr<CurveHandle>>;
        fn curve_describe(curve: &CurveHandle) -> Result<Vec<CurveRec>>;
        fn curve_value(curve: &CurveHandle, t: f64) -> Result<[f64; 3]>;
        fn curve_d1(curve: &CurveHandle, t: f64) -> Result<[f64; 6]>;
        /// first, last, closed (0/1), periodic (0/1)
        fn curve_range(curve: &CurveHandle) -> Result<[f64; 4]>;
        fn curve_edge(curve: &CurveHandle, first: f64, last: f64) -> Result<UniquePtr<Shape>>;
        fn edge_curve(shape: &Shape, edge: u32) -> Result<UniquePtr<CurveHandle>>;
        fn surface_make(chain: &[SurfaceRec]) -> Result<UniquePtr<SurfaceHandle>>;
        fn surface_describe(surface: &SurfaceHandle) -> Result<Vec<SurfaceRec>>;
        fn surface_value(surface: &SurfaceHandle, u: f64, v: f64) -> Result<[f64; 3]>;
        fn surface_normal(surface: &SurfaceHandle, u: f64, v: f64) -> Result<[f64; 3]>;
        fn surface_bounds(surface: &SurfaceHandle) -> Result<[f64; 4]>;
        fn surface_face(surface: &SurfaceHandle, bounds: [f64; 4]) -> Result<UniquePtr<Shape>>;
        fn face_surface(shape: &Shape, face: u32) -> Result<UniquePtr<SurfaceHandle>>;
    }
}
