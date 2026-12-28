//! The bridge's third half: cad-features's solid features after the core
//! (`cpp/solids.cpp`), decoded by `solids.rs`. A cxx bridge of its own, so
//! sections that grow the bridge beside it touch other files; it returns
//! `ops_ffi`'s `Made`.

#[allow(clippy::module_inception, clippy::too_many_arguments)]
#[cxx::bridge(namespace = "cad_occt")]
pub(crate) mod ffi {
    unsafe extern "C++" {
        include!("cad-occt/cpp/solids.h");

        type Shape = crate::ffi::ffi::Shape;
        type CancelFlag = crate::ffi::ffi::CancelFlag;
        type Made = crate::ops_ffi::ffi::Made;

        fn sub_shape_made(shape: &Shape, kind: u8, index: u32, copy: bool) -> Result<Made>;
        fn loops_cross(wires: &Shape) -> bool;
        fn max_tolerance(shape: &Shape) -> f64;
        fn split_face_by_edges(
            face: &Shape,
            edges: &Shape,
            keep_points: &[f64],
            cancel: &CancelFlag,
        ) -> Result<Made>;
        #[allow(clippy::too_many_arguments)]
        fn draft_prism(
            profile: &Shape,
            direction: [f64; 3],
            length_fwd: f64,
            length_rev: f64,
            angle_fwd: f64,
            angle_rev: f64,
            inner_inverted: bool,
            cancel: &CancelFlag,
        ) -> Result<Made>;
        fn draft_sheet(
            profile: &Shape,
            direction: [f64; 3],
            length_fwd: f64,
            length_rev: f64,
            angle_fwd: f64,
            angle_rev: f64,
            cancel: &CancelFlag,
        ) -> Result<Made>;
        fn offset_face(face: &Shape, offset: f64) -> Result<Made>;
        fn face_near(face: &Shape, point: [f64; 3]) -> Result<[f64; 6]>;
        fn faces_tighter_than(shape: &Shape, radius: f64, convex: bool) -> Vec<u32>;
        fn thick_solid(
            shape: &Shape,
            faces: &[u32],
            offset: f64,
            intersection_join: bool,
            cancel: &CancelFlag,
        ) -> Result<Made>;
        #[allow(clippy::too_many_arguments)]
        fn draft_faces(
            shape: &Shape,
            faces: &[u32],
            pull: [f64; 3],
            angle: f64,
            plane_origin: [f64; 3],
            plane_normal: [f64; 3],
            cancel: &CancelFlag,
        ) -> Result<Made>;
        fn hole_proto(profile: &[f64], z: [f64; 3], x: [f64; 3]) -> Result<Made>;
        fn wrapped_solid(
            location: [f64; 3],
            axis: [f64; 3],
            x: [f64; 3],
            inner: f64,
            outer: f64,
            counts: &[u32],
            uv: &[f64],
            exact: bool,
        ) -> Result<Made>;
        fn edge_through(points: &[f64]) -> Result<Made>;
        fn boolean_plain(
            op: u8,
            arguments: &Shape,
            tools: &Shape,
            cancel: &CancelFlag,
        ) -> Result<Made>;
        fn line_hits(shape: &Shape, a: [f64; 3], b: [f64; 3]) -> bool;
        fn part_cut(base: &Shape, tools: &Shape, cancel: &CancelFlag) -> Result<Made>;
        fn moved_shape(shape: &Shape, m: [f64; 12]) -> Result<UniquePtr<Shape>>;
    }
}
