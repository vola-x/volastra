//! The bridge's sections across a span (`cpp/sections.cpp`): a body cut by planes into outlines, and what the
//! engine reads off it to place them (its box, corners, flat faces across
//! the span, a mesh). Decoded by `sections.rs`; a cxx bridge of its own.

#[allow(clippy::module_inception)]
#[cxx::bridge(namespace = "cad_occt")]
pub(crate) mod ffi {
    /// What `section_facts` reads off a shape.
    #[derive(Clone, Debug, Default)]
    struct SectionFacts {
        /// The tight box from the geometry (BRepBndLib::AddOptimal, no
        /// triangulation, no tolerances): x0 y0 z0 x1 y1 z1; all zero when
        /// the shape has none.
        tight: [f64; 6],
        /// OCCT's quick box (BRepBndLib::Add, no gap), the same way.
        loose: [f64; 6],
        /// Its vertices' points, x y z each, in map order.
        vertices: Vec<f64>,
        /// Its plane faces: each one's plane's origin and normal, six
        /// numbers.
        planes: Vec<f64>,
        /// How many solids it has.
        solids: u32,
    }

    /// A triangulation of a private copy of a shape.
    #[derive(Clone, Debug, Default)]
    struct SectionMesh {
        /// x y z each.
        nodes: Vec<f64>,
        /// Three node indices each.
        triangles: Vec<u32>,
    }

    /// One wire a plane cut.
    #[derive(Clone, Debug, Default)]
    struct SectionOutline {
        /// Its station: an index into the `ats` asked for.
        station: u32,
        closed: bool,
        /// x y z each, in the wire's order.
        points: Vec<f64>,
    }

    unsafe extern "C++" {
        include!("cad-occt/cpp/sections.h");

        type Shape = crate::ffi::ffi::Shape;

        fn section_facts(shape: &Shape) -> Result<SectionFacts>;
        fn section_mesh(shape: &Shape, deflection: f64) -> Result<SectionMesh>;
        #[allow(clippy::too_many_arguments)]
        fn section_cuts(
            shape: &Shape,
            span: &[f64],
            e1: &[f64],
            e2: &[f64],
            ats: &[f64],
            sliced: &[u8],
            share: f64,
            turn: f64,
        ) -> Result<Vec<SectionOutline>>;
    }
}
