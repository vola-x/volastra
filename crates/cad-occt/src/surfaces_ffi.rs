//! The bridge's part for Cut and the surface tools on bodies
//! (`cpp/surfaces.cpp`), decoded by `surfaces.rs`. A
//! cxx bridge of its own, so sections that grow the bridge beside it touch
//! other files; it returns `ops_ffi`'s `Made`.

#[allow(clippy::module_inception)]
#[cxx::bridge(namespace = "cad_occt")]
pub(crate) mod ffi {
    unsafe extern "C++" {
        include!("cad-occt/cpp/surfaces.h");

        type Shape = crate::ffi::ffi::Shape;
        type CancelFlag = crate::ffi::ffi::CancelFlag;
        type Made = crate::ops_ffi::ffi::Made;

        /// Keeps the polyhedra of freeform faces while it lives
        /// (`surfaces.h`, OCCT's patch 0027).
        type KeptPolyhedra;
        fn keep_polyhedra() -> UniquePtr<KeptPolyhedra>;

        /// Lets go of what is kept from one boolean to the next
        /// (`surfaces.h`).
        fn forget_kept();
        /// How many bytes of where faces and edges meet are kept, about.
        fn kept_meetings() -> usize;

        /// Keeps what solids are checked by while it lives (`surfaces.h`).
        type KeptChecks;
        fn keep_checks() -> UniquePtr<KeptChecks>;

        fn slice_shape(
            base: &Shape,
            tools: &Shape,
            apart: bool,
            reach: bool,
            cancel: &CancelFlag,
        ) -> Result<Made>;
        fn child_elements(whole: &Shape) -> Result<UniquePtr<CxxVector<u32>>>;
        fn pieces_fault(base: &Shape, pieces: &Shape) -> String;
        fn offset_shape(
            shape: &Shape,
            offset: f64,
            fill: bool,
            cancel: &CancelFlag,
        ) -> Result<Made>;
        fn has_c0(shape: &Shape) -> bool;
        fn offsettable_copy(shape: &Shape) -> Result<Made>;
        fn offset_lands(source: &Shape, made: &Shape, distance: f64, solid: bool) -> bool;
        fn offset_folds(shape: &Shape, distance: f64) -> [f64; 2];
        fn offset_faces(
            bodies: &Shape,
            faces: &[u32],
            distance: f64,
            cancel: &CancelFlag,
        ) -> Result<Made>;
        fn crease_lost(solid: &Shape, opened: &[u32]) -> Result<bool>;
        fn mitred_skin(
            solid: &Shape,
            opened: &[u32],
            distance: f64,
            reach: f64,
            tolerance: f64,
            cancel: &CancelFlag,
        ) -> Result<Made>;
        fn delete_faces(shape: &Shape, faces: &[u32]) -> Result<Made>;
        fn remove_holes(shape: &Shape, edges: &[u32]) -> Result<Made>;
        fn patch_faces(shape: &Shape, faces: &[u32], cancel: &CancelFlag) -> Result<Made>;
        fn fill_faces(shape: &Shape, faces: &[u32], tangent: bool) -> Result<Made>;
        fn extend_edges(shape: &Shape, picks: &[u32], distance: f64, linear: bool) -> Result<Made>;
        fn face_arrow(shape: &Shape, face: u32) -> Result<[f64; 6]>;
        fn face_outline(
            shape: &Shape,
            face: u32,
            per_edge: u32,
        ) -> Result<UniquePtr<CxxVector<f64>>>;
        fn edge_handle(shape: &Shape, edge: u32) -> Result<[f64; 6]>;
        fn side_of(
            piece: &Shape,
            face: bool,
            index: u32,
            tool: &Shape,
            tool_face: u32,
        ) -> Result<i32>;
        fn open_edges(shape: &Shape) -> Result<UniquePtr<CxxVector<u32>>>;
        fn split_faces(
            shape: &Shape,
            faces: &[u32],
            curves: &Shape,
            normal: [f64; 3],
            extend: bool,
            cancel: &CancelFlag,
        ) -> Result<Made>;
        fn move_faces(shape: &Shape, picks: &[u32], matrix: [f64; 12]) -> Result<Made>;
    }
}
