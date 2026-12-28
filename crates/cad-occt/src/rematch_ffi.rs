//! The bridge's measures for Update from File (`cpp/rematch.cpp`),
//! decoded by `rematch.rs`: a cxx bridge of its own.

#[allow(clippy::module_inception)]
#[cxx::bridge(namespace = "cad_occt")]
pub(crate) mod ffi {
    /// An element as finding it again measures it (the app's kernel's
    /// rematch.py).
    #[derive(Clone, Debug, Default)]
    struct ElementMeasure {
        /// 0 a vertex, 1 an edge, 2 a face.
        kind: u8,
        /// OCCT's surface type (`GeomAbs_SurfaceType`: 0 plane, 1
        /// cylinder, 2 cone, 3 sphere, 4 torus, 5 Bezier, 6 B-spline, 7
        /// revolution, 8 extrusion, 9 offset, 10 other) or curve type
        /// (`GeomAbs_CurveType`: 0 line, 1 circle, 2 ellipse, 3 hyperbola,
        /// 4 parabola, 5 Bezier, 6 B-spline, 7 offset, 8 other).
        geometry: u8,
        /// Where its surface or curve is, as numbers that do not depend on
        /// its parameters: a plane's normal and its foot, a cylinder's
        /// axis, foot and radius, a cone's axis, apex and half-angle, a
        /// sphere's centre and radius, a torus's axis, centre and radii, a
        /// line's direction and foot, a circle's axis, centre and radius,
        /// an ellipse's axis, centre, major axis and radii, a B-spline's
        /// or Bezier's degrees, pole counts and some poles; empty for one
        /// compared by its points.
        carrier: Vec<f64>,
        /// A face's area, an edge's length.
        size: f64,
        /// A face's centre of area, an edge's of length, a vertex.
        centre: [f64; 3],
        /// Its box as FreeCAD measures one.
        bbox: [f64; 6],
        /// A face's points well inside it (up to three), an edge's at a
        /// quarter, half and three quarters, a vertex: x, y, z each.
        points: Vec<f64>,
        /// A face's normal at each of its points.
        normals: Vec<f64>,
        /// A face's points just inside its edges; an edge's ends.
        rim: Vec<f64>,
        degenerated: bool,
    }

    unsafe extern "C++" {
        include!("cad-occt/cpp/rematch.h");

        type Shape = crate::ffi::ffi::Shape;

        /// A shape's elements indexed, to ask about many times.
        type Elements;
        fn elements_of(shape: &Shape) -> UniquePtr<Elements>;
        fn count(self: &Elements, kind: u8) -> u32;
        fn measure(self: &Elements, kind: u8, index: u32) -> Result<ElementMeasure>;
        fn distance(self: &Elements, kind: u8, index: u32, point: [f64; 3]) -> Result<f64>;
        fn boundary_distance(self: &Elements, kind: u8, index: u32, point: [f64; 3])
        -> Result<f64>;
        fn carrier_distance(self: &Elements, kind: u8, index: u32, point: [f64; 3]) -> Result<f64>;
        fn normal_at(self: &Elements, index: u32, point: [f64; 3]) -> Result<[f64; 3]>;

        /// A shape's box as FreeCAD measures one (`TopoShape::getBoundBox`:
        /// `BRepBndLib::Add`, no gap): low x, y, z, high x, y, z; NaN for
        /// an empty shape.
        fn bound_box(shape: &Shape) -> Result<[f64; 6]>;
    }
}
