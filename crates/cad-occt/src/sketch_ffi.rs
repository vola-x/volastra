//! The bridge's sketch half (`cpp/sketch.cpp`): a sketch placed on a flat
//! face as FreeCAD's attacher places it, and the model brought into a
//! sketch as FreeCAD's Sketcher brings it; decoded by `sketch.rs`.

#[allow(clippy::module_inception)]
#[cxx::bridge(namespace = "cad_occt")]
pub(crate) mod ffi {
    /// A sketch's frame (FreeCAD's sketch placement): its origin and its
    /// axes, unit vectors in the world.
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    struct SketchFrame {
        origin: [f64; 3],
        x: [f64; 3],
        y: [f64; 3],
        normal: [f64; 3],
    }

    /// One geometry the model brings into a sketch, in the sketch's
    /// coordinates, as FreeCAD's Part geometry holds it.
    #[derive(Clone, Debug, Default, PartialEq)]
    struct Geom2 {
        /// 0 a point, 1 a line segment, 2 a circle, 3 an arc of a circle,
        /// 4 an ellipse, 5 an arc of an ellipse, 6 a B-spline.
        kind: u8,
        /// A point; a segment's start; a conic's or a spline's start
        /// point.
        start: [f64; 3],
        /// A segment's end; a conic's or a spline's end point.
        end: [f64; 3],
        /// A conic's centre.
        centre: [f64; 3],
        /// A conic's axis (its sign says which way its parameter turns),
        /// and its x direction (an ellipse's major axis).
        axis: [f64; 3],
        x_dir: [f64; 3],
        /// A circle's radius, an ellipse's major radius; an ellipse's
        /// minor radius.
        r1: f64,
        r2: f64,
        /// A trimmed conic's range of its parameter.
        first: f64,
        last: f64,
        /// A B-spline: its poles (x, y, z each), weights, knots, their
        /// multiplicities, degree, and whether it is periodic.
        poles: Vec<f64>,
        weights: Vec<f64>,
        knots: Vec<f64>,
        multiplicities: Vec<i32>,
        degree: i32,
        periodic: bool,
    }

    unsafe extern "C++" {
        include!("cad-occt/cpp/sketch.h");

        type Shape = crate::ffi::ffi::Shape;

        fn flat_face_frame(
            shape: &Shape,
            face: u32,
            reference: [f64; 12],
            precision: f64,
        ) -> Result<SketchFrame>;
        fn external_geometry(
            shape: &Shape,
            kind: u8,
            index: u32,
            frame: &SketchFrame,
            intersection: bool,
            arc_fit_tolerance: f64,
        ) -> Result<Vec<Geom2>>;
        fn curve_seen(shape: &Shape, index: u32, frame: &SketchFrame) -> Result<Geom2>;
        fn seam_edges(shape: &Shape) -> Result<Vec<u32>>;
        fn seam_split_edges(shape: &Shape) -> Result<Vec<u32>>;
        fn vertex_shape(point: [f64; 3]) -> Result<UniquePtr<Shape>>;
    }
}
