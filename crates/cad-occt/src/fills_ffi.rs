//! The bridge's surface tools from curves (`cpp/fills.cpp`), decoded by `surfaces.rs`. A cxx bridge of its own,
//! so sections that grow the bridge beside it touch other files; it
//! returns `ops_ffi`'s `Made`.

#[allow(clippy::module_inception)]
#[cxx::bridge(namespace = "cad_occt")]
pub(crate) mod ffi {
    /// Velarium's sides as the kernel samples them (`velarium.sides_of`),
    /// flat: each side's points and their parameters, its B-spline's inner
    /// knots and degree (0: none), and, for a side with a face beside it,
    /// the face's normal and the direction into it at each point, and its
    /// second fundamental form (six numbers) where the side is met in
    /// curvature.
    struct VelarSides {
        /// Per side: its points.
        counts: UniquePtr<CxxVector<u32>>,
        /// x, y, z a point.
        points: UniquePtr<CxxVector<f64>>,
        params: UniquePtr<CxxVector<f64>>,
        /// Per side: its inner knots, and its degree (0: not a B-spline).
        knot_counts: UniquePtr<CxxVector<u32>>,
        knots: UniquePtr<CxxVector<f64>>,
        degrees: UniquePtr<CxxVector<u32>>,
        /// x, y, z a point, for the sides with a face, in order.
        normals: UniquePtr<CxxVector<f64>>,
        beside: UniquePtr<CxxVector<f64>>,
        /// Six numbers a point, for the sides met in curvature, in order.
        forms: UniquePtr<CxxVector<f64>>,
    }

    unsafe extern "C++" {
        include!("cad-occt/cpp/fills.h");

        type Shape = crate::ffi::ffi::Shape;
        type CancelFlag = crate::ffi::ffi::CancelFlag;
        type Made = crate::ops_ffi::ffi::Made;

        fn sections_made(curves: &Shape) -> Result<Made>;
        fn geomfill_made(curves: &Shape, reversed: &[u8], style: u8) -> Result<Made>;
        #[allow(clippy::too_many_arguments)]
        fn filling_made(
            boundary: &Shape,
            faces: &Shape,
            boundary_face: &[i32],
            boundary_order: &[u8],
            unbound: &Shape,
            unbound_face: &[i32],
            unbound_order: &[u8],
            points: &[f64],
        ) -> Result<Made>;
        fn halves_made(edge: &Shape) -> Result<Made>;
        fn sewing_made(shapes: &Shape, tolerance: f64, cancel: &CancelFlag) -> Result<Made>;
        fn closed_solids_made(shape: &Shape) -> Result<Made>;
        fn knit_refine_made(shape: &Shape) -> Result<Made>;
        fn projected_made(
            a: &Shape,
            na: [f64; 3],
            b: &Shape,
            nb: [f64; 3],
            cancel: &CancelFlag,
        ) -> Result<Made>;

        fn edge_facts(edges: &Shape) -> Result<UniquePtr<CxxVector<f64>>>;
        fn velar_sides(
            edges: &Shape,
            faces: &Shape,
            face_of: &[i32],
            orders: &[u8],
            against: &[u8],
            counts: &[u32],
        ) -> Result<VelarSides>;
        fn edge_samples(edge: &Shape, count: u32) -> Result<UniquePtr<CxxVector<f64>>>;
        #[allow(clippy::too_many_arguments)]
        fn velar_face_made(
            poles: &[f64],
            nu: u32,
            nv: u32,
            knots_u: &[f64],
            knots_v: &[f64],
            degree: u32,
            edges: &Shape,
            free: &[f64],
            faces: &Shape,
            face_of: &[i32],
            settled: bool,
        ) -> Result<Made>;
        fn edge_tip(edge: &Shape, last: bool) -> Result<UniquePtr<CxxVector<f64>>>;
        fn face_frame(face: &Shape, x: f64, y: f64, z: f64) -> Result<UniquePtr<CxxVector<f64>>>;
        fn face_nearest_frame(
            face: &Shape,
            x: f64,
            y: f64,
            z: f64,
        ) -> Result<UniquePtr<CxxVector<f64>>>;
        fn edge_nurbs(shape: &Shape, edge: u32) -> Result<UniquePtr<CxxVector<f64>>>;
        fn bezier_edge_made(poles: &[f64]) -> Result<Made>;
        fn edges_nearest(a: &Shape, b: &Shape) -> Result<UniquePtr<CxxVector<f64>>>;
        fn edge_part_made(edge: &Shape, from: f64, to: f64) -> Result<Made>;
        #[allow(clippy::too_many_arguments)]
        fn skin_faces_made(
            sizes: &[u32],
            poles: &[f64],
            knots: &[f64],
            degree: u32,
            ring: bool,
            edges: &Shape,
            runs: &[f64],
            faces: &Shape,
            face_of: &[i32],
        ) -> Result<Made>;
        fn knit_open_edges(shape: &Shape) -> Result<UniquePtr<CxxVector<u32>>>;
        fn shape_box(shape: &Shape, optimal: bool) -> Result<UniquePtr<CxxVector<f64>>>;
    }
}
