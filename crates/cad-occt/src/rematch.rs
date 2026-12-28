//! What finding a face, edge or vertex of an imported body again measures
//! of it (Update from File; `cpp/rematch.cpp`): the measures of the app's
//! kernel's rematch.py, over OCCT directly. The rules that compare them
//! are the feature library's (`cad_features::rematch`).

use crate::rematch_ffi::ffi as sys;
use crate::{Kind, OcctError, Result, Shape, failed};

pub use sys::ElementMeasure;

/// A shape's box as FreeCAD measures one (`TopoShape::getBoundBox`), low
/// corner then high; `None` for an empty shape. Cheap: no integration,
/// as mass properties would be.
pub fn bound_box(shape: &Shape) -> Result<Option<([f64; 3], [f64; 3])>> {
    let b = sys::bound_box(shape.raw()).map_err(failed)?;
    Ok(b.iter()
        .all(|x| x.is_finite())
        .then(|| ([b[0], b[1], b[2]], [b[3], b[4], b[5]])))
}

// SAFETY: an index of a shape's elements, read only once made; OCCT's
// geometry evaluates without caches of its own and every adaptor and
// projection is made per call.
unsafe impl Send for sys::Elements {}
unsafe impl Sync for sys::Elements {}

/// A shape's elements indexed (map order, 1-based), to ask about many
/// times.
pub struct Elements(cxx::UniquePtr<sys::Elements>);

impl Elements {
    pub fn of(shape: &Shape) -> Elements {
        Elements(sys::elements_of(shape.raw()))
    }

    fn raw(&self) -> &sys::Elements {
        self.0.as_ref().expect("an index always holds its maps")
    }

    pub fn count(&self, kind: Kind) -> u32 {
        self.raw().count(kind as u8)
    }

    pub fn measure(&self, kind: Kind, index: u32) -> Result<ElementMeasure> {
        self.raw().measure(kind as u8, index).map_err(failed)
    }

    /// How far `point` is from the element.
    pub fn distance(&self, kind: Kind, index: u32, point: [f64; 3]) -> Result<f64> {
        self.raw()
            .distance(kind as u8, index, point)
            .map_err(failed)
    }

    /// How far `point` is from the element's boundary (a face's wires, an
    /// edge's vertices).
    pub fn boundary_distance(&self, kind: Kind, index: u32, point: [f64; 3]) -> Result<f64> {
        self.raw()
            .boundary_distance(kind as u8, index, point)
            .map_err(failed)
    }

    /// How far `point` is from the whole surface or curve the element lies
    /// on.
    pub fn carrier_distance(&self, kind: Kind, index: u32, point: [f64; 3]) -> Result<f64> {
        self.raw()
            .carrier_distance(kind as u8, index, point)
            .map_err(failed)
    }

    /// Face `index`'s normal where `point` falls on its surface, none where
    /// it does not.
    pub fn normal_at(&self, index: u32, point: [f64; 3]) -> Option<[f64; 3]> {
        let n = self.raw().normal_at(index, point).ok()?;
        (n != [0.0; 3]).then_some(n)
    }
}

impl std::fmt::Debug for Elements {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Elements({} faces, {} edges, {} vertices)",
            self.count(Kind::Face),
            self.count(Kind::Edge),
            self.count(Kind::Vertex)
        )
    }
}

/// An error asking about an element that is not there.
pub fn no_element() -> OcctError {
    OcctError::Failed("cad-occt: no such element".into())
}
