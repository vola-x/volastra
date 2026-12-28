//! The bridge's lofts and sweeps (`cpp/sweeps.cpp`),
//! decoded by `sweeps.rs`. A cxx bridge of its own, so sections that grow
//! the bridge beside it touch other files; it returns `ops_ffi`'s `Made`.

#[allow(clippy::module_inception)]
#[cxx::bridge(namespace = "cad_occt")]
pub(crate) mod ffi {
    unsafe extern "C++" {
        include!("cad-occt/cpp/sweeps.h");

        type Shape = crate::ffi::ffi::Shape;
        type CancelFlag = crate::ffi::ffi::CancelFlag;
        type Made = crate::ops_ffi::ffi::Made;

        #[allow(clippy::too_many_arguments)]
        fn loft_made(
            profiles: &Shape,
            guides: &Shape,
            solid: bool,
            ruled: bool,
            closed: bool,
            max_degree: i32,
            hole: i32,
            cancel: &CancelFlag,
        ) -> Result<Made>;
        #[allow(clippy::too_many_arguments)]
        fn pipe_made(
            spine: &Shape,
            profiles: &Shape,
            frenet: bool,
            transition: u8,
            solid: bool,
            hole: i32,
            cancel: &CancelFlag,
        ) -> Result<Made>;
        fn hole_chains(profiles: &Shape, loft: bool) -> u32;
        fn wires_made(edges: &Shape) -> Result<Made>;
        fn sub_shapes_made(shape: &Shape, kind: u8, indices: &[u32]) -> Result<Made>;
        fn edge_discretized(
            shape: &Shape,
            edge: u32,
            count: u32,
        ) -> Result<UniquePtr<CxxVector<f64>>>;
    }
}
