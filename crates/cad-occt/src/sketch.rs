//! A sketch's side of the model (`cpp/sketch.cpp`): a sketch placed on a flat
//! face as FreeCAD's attacher places it (mode FlatFace), and the model brought
//! into a sketch as FreeCAD's Sketcher brings it (external geometry: an element
//! projected onto the sketch's plane, or where it crosses it), FreeCAD's own
//! code ported, fixed where it is wrong (said at the line in the C++).

use crate::sketch_ffi::ffi as sys;
use crate::{Kind, Result, Shape, failed};

pub use sys::{Geom2, SketchFrame};

/// FreeCAD's attacher's precision for a face that is flat without being a
/// plane (`AttachEngine::precision`, Attacher.h:425).
pub const ATTACH_PRECISION: f64 = 1.0e-7;

/// The Sketcher's tolerance for arcs of one circle taken as one
/// (`SketchObject::ArcFitTolerance`: `Precision::Confusion() * 10`).
pub const ARC_FIT_TOLERANCE: f64 = 1.0e-6;

/// The world's frame as a reference (origin, x, y, z): where a body is, its
/// shape being in the world's coordinates.
pub const WORLD: [f64; 12] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

/// Where a sketch on face `face` (1-based) of `shape` goes, as FreeCAD's
/// FlatFace attachment puts it for a face of an object placed at
/// `reference` (origin, then x, y and z axes; [`WORLD`] for a body): its
/// normal out of the face, its origin the reference's origin projected
/// onto the face's plane, its x axis the reference's axis the legacy rule
/// picks. Refused for a face that is not flat.
pub fn flat_face_frame(shape: &Shape, face: u32, reference: [f64; 12]) -> Result<SketchFrame> {
    sys::flat_face_frame(shape.raw(), face, reference, ATTACH_PRECISION).map_err(failed)
}

/// What element `index` (1-based) of `kind` of `shape` brings into a sketch
/// on `frame`: projected onto its plane (a vertex, an edge), or with
/// `intersection` where it crosses it (an edge's points, a face's curves),
/// each in the sketch's coordinates. A face projects by its edges, one by
/// one: refused here.
pub fn external_geometry(
    shape: &Shape,
    kind: Kind,
    index: u32,
    frame: &SketchFrame,
    intersection: bool,
) -> Result<Vec<Geom2>> {
    sys::external_geometry(
        shape.raw(),
        kind as u8,
        index,
        frame,
        intersection,
        ARC_FIT_TOLERANCE,
    )
    .map_err(failed)
}

/// Edge `index` (1-based) of `shape` as it projects into a sketch on
/// `frame`, exactly: an ellipse in a plane parallel to the sketch's as
/// itself, any other curve as its NURBS with its poles projected (weights
/// and knots kept), a periodic one clamped to the edge's range.
pub fn curve_seen(shape: &Shape, index: u32, frame: &SketchFrame) -> Result<Geom2> {
    sys::curve_seen(shape.raw(), index, frame).map_err(failed)
}

/// The edges of `shape` (1-based, in its map's order) that are seams: an
/// edge a face closes on (a cylinder's or a cone's line), which nobody
/// means to pick.
pub fn seam_edges(shape: &Shape) -> Result<Vec<u32>> {
    sys::seam_edges(shape.raw()).map_err(failed)
}

/// For each edge of `shape`, in its map's order, the number (1-based) of the
/// edge it reads as: itself, or the lowest of the edges a seam alone splits
/// it from. OCCT must end a seam at a vertex, so a rim a seam crosses is two
/// edges where other kernels have one. Two edges read as one where
/// they meet at a vertex a seam ends on, no other edge meets them there, they
/// lie on the same faces and go on tangent across it: the whole of that
/// vertex's reason to exist is the seam. Nothing here changes the shape.
pub fn seam_split_edges(shape: &Shape) -> Result<Vec<u32>> {
    sys::seam_split_edges(shape.raw()).map_err(failed)
}

/// Edge `edge` of `shape` and the edges a seam alone splits it from
/// ([`seam_split_edges`]), `edge` first: what a pick of it means.
pub fn rim_of(shape: &Shape, edge: u32) -> Vec<u32> {
    match seam_split_edges(shape) {
        Ok(reads) => rim_in(&reads, edge),
        Err(_) => vec![edge],
    }
}

/// [`rim_of`] a shape whose edges are read already (`reads`, what
/// [`seam_split_edges`] says of it): it walks the whole shape, so many edges
/// of one shape ask it once.
pub fn rim_in(reads: &[u32], edge: u32) -> Vec<u32> {
    let Some(&lead) = (edge as usize).checked_sub(1).and_then(|i| reads.get(i)) else {
        return vec![edge];
    };
    let mut out = vec![edge];
    out.extend((1..=reads.len() as u32).filter(|&j| j != edge && reads[j as usize - 1] == lead));
    out
}

/// A vertex at `point`.
pub fn vertex(point: [f64; 3]) -> Result<Shape> {
    sys::vertex_shape(point).map(Shape::wrap).map_err(failed)
}
