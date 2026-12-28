//! The attacher's arithmetic (`cpp/attach.cpp`):
//! where FreeCAD's attacher puts a plane, an axis or a point for each mode
//! the app uses, from references given as shapes and the placements of
//! the objects holding them. Which mode a reference takes, what each
//! reference must be, the offsets and the words of a refusal are
//! `cad-features`' (its `attach` module, the table of modes); this is
//! FreeCAD's code ported, so a frame comes out as FreeCAD's.

use crate::attach_ffi::ffi as sys;
use crate::{Result, Shape, failed};

pub use sys::AttachFrame;

/// FreeCAD's attacher's precision for a face flat without being a plane
/// (`AttachEngine::precision`, Attacher.h:425).
pub const PRECISION: f64 = 1.0e-7;

/// A placement as the attacher takes it: origin, then the x, y and z axes.
pub type Placement = [f64; 12];

/// The world's frame: a body's, its shape being in the world's
/// coordinates.
pub const WORLD: Placement = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

/// The modes, as `cpp/attach.cpp` numbers them (FreeCAD's names).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Mode {
    /// A plane on a flat face or a plane: the face's normal out of it, the
    /// object's origin projected onto it, its x by the legacy rule.
    FlatFace = 0,
    /// A plane touching a face at a vertex: through the vertex (the vertex
    /// given first) or through its projection onto the face.
    TangentPlane = 1,
    /// A plane through three points (vertices, an edge's two ends).
    ThreePointsPlane = 2,
    /// A plane square to a curve at a point of it.
    NormalToEdge = 3,
    /// A frame from an origin vertex, its x and then its y direction.
    Oxy = 4,
    /// A frame from an origin vertex, its z and then its x direction.
    Ozx = 5,
    /// A line along an object's z (the line engine's ObjectXY).
    ObjectZ = 6,
    /// A line where two faces' surfaces meet.
    IntersectionLine = 7,
    /// A line through two points.
    TwoPointLine = 8,
    /// A line through a curve's centre of curvature, square to its plane.
    AxisOfCurvature = 9,
    /// A point at a vertex (an edge's first point).
    Vertex = 10,
    /// A point at an object's origin.
    ObjectOrigin = 11,
    /// A point at a curve's centre of curvature.
    CenterOfCurvature = 12,
    /// A point at the centre of mass of shapes.
    CenterOfMass = 13,
}

/// An attachment's references, in order, built up one by one.
pub struct Attachment(cxx::UniquePtr<sys::Attachment>);

impl Default for Attachment {
    fn default() -> Self {
        Attachment::new()
    }
}

impl Attachment {
    pub fn new() -> Attachment {
        Attachment(sys::new_attachment())
    }

    fn pin(&mut self) -> std::pin::Pin<&mut sys::Attachment> {
        // made by `new`, never null
        self.0.pin_mut()
    }

    /// A face, an edge or a vertex held by an object at `placement`;
    /// `whole`: the object itself, no element named.
    pub fn shape(&mut self, shape: &Shape, placement: Placement, whole: bool) -> Result<()> {
        sys::attach_shape(self.pin(), shape.raw(), placement, whole).map_err(failed)
    }

    /// A plane object (its endless face) at `placement`.
    pub fn plane(&mut self, placement: Placement) -> Result<()> {
        sys::attach_plane(self.pin(), placement).map_err(failed)
    }

    /// A line object (its endless edge along `base` of its own frame: an
    /// origin axis's x, a reference axis's z) at `placement`.
    pub fn line(&mut self, placement: Placement, base: [f64; 3]) -> Result<()> {
        sys::attach_line(self.pin(), placement, base).map_err(failed)
    }

    /// A point object (a vertex at its origin) at `placement`.
    pub fn point(&mut self, placement: Placement) -> Result<()> {
        sys::attach_point(self.pin(), placement).map_err(failed)
    }

    /// Where `mode` puts it, before any offset; `reversed` FreeCAD's
    /// MapReversed, `parameter` its MapPathParameter.
    pub fn place(&self, mode: Mode, reversed: bool, parameter: f64) -> Result<AttachFrame> {
        let a = self
            .0
            .as_ref()
            .expect("an attachment always holds its references");
        sys::attach_place(a, mode as u8, reversed, parameter, PRECISION).map_err(failed)
    }
}

/// A face's centre of mass (BRepGProp's surface properties).
pub fn face_centre_of_mass(face: &Shape) -> Result<[f64; 3]> {
    sys::face_centre_of_mass(face.raw()).map_err(failed)
}

/// A face's first circular edge in its own order (FreeCAD's `face.Edges`):
/// what the kernel takes a round face's axis from; none when it has none.
pub fn first_circle_edge(face: &Shape) -> Result<Option<Shape>> {
    let edge = sys::first_circle_edge(face.raw())
        .map(Shape::wrap)
        .map_err(failed)?;
    Ok((!edge.is_null()).then_some(edge))
}

/// A face's vertices in its own order (FreeCAD's `face.Vertexes`).
pub fn face_vertex_points(face: &Shape) -> Result<Vec<[f64; 3]>> {
    let flat = sys::face_vertex_points(face.raw()).map_err(failed)?;
    Ok(flat.chunks_exact(3).map(|p| [p[0], p[1], p[2]]).collect())
}

/// An edge's two ends as the attacher reads them: its curve at its first
/// and last parameters (0 and 1 for an endless one).
pub fn edge_ends(edge: &Shape) -> Result<[[f64; 3]; 2]> {
    let e = sys::edge_ends(edge.raw()).map_err(failed)?;
    Ok([[e[0], e[1], e[2]], [e[3], e[4], e[5]]])
}

/// A shape's own placement, its top-level location: what FreeCAD's
/// attacher reads as the placement of the object holding a reference
/// (Attacher.cpp's `Place`, its origin `refOrg`). A body's is the world's
/// ([`WORLD`]), but for one moved or copied as a whole (Move/Copy Bodies,
/// a pattern's copy of a body): the engine moves it by a
/// location.
pub fn shape_placement(shape: &Shape) -> Result<Placement> {
    sys::shape_placement(shape.raw()).map_err(failed)
}
