//! A body cut across a span (`cpp/sections.cpp`): the
//! outlines planes `span · p = at` make of it, as the kernel that ran on
//! FreeCAD cut a wing into stations for the flight engines (one OCCT
//! section of a solid by all its planes at once, a plane lying on a face,
//! or a surface, sliced alone), and what the engine reads off it to place
//! the planes: its box, its corners, its flat faces across the span and a
//! mesh of a copy of it.

use crate::sections_ffi::ffi as sys;
use crate::{Result, Shape, failed};

/// What [`facts`] reads off a shape.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// The tight box of its geometry (a B-spline's control points apart),
    /// lo and hi; `None` when it has none.
    pub tight: Option<([f64; 3], [f64; 3])>,
    /// OCCT's quick box, the same way.
    pub loose: Option<([f64; 3], [f64; 3])>,
    /// Its vertices' points.
    pub vertices: Vec<[f64; 3]>,
    /// Its plane faces' planes: an origin and a unit normal each.
    pub planes: Vec<([f64; 3], [f64; 3])>,
    pub solids: u32,
}

/// A triangulation of a copy of a shape (its own is left as it is).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub nodes: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

/// One wire a plane cut: its points in order, whether it closes (a
/// closed one's first point not repeated).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outline {
    pub closed: bool,
    pub points: Vec<[f64; 3]>,
}

fn boxed(b: [f64; 6]) -> Option<([f64; 3], [f64; 3])> {
    (b != [0.0; 6]).then_some(([b[0], b[1], b[2]], [b[3], b[4], b[5]]))
}

fn points(v: &[f64]) -> Vec<[f64; 3]> {
    v.chunks_exact(3).map(|p| [p[0], p[1], p[2]]).collect()
}

/// `shape`'s boxes, vertices, plane faces and solids.
pub fn facts(shape: &Shape) -> Result<Facts> {
    let f = sys::section_facts(shape.raw()).map_err(failed)?;
    Ok(Facts {
        tight: boxed(f.tight),
        loose: boxed(f.loose),
        vertices: points(&f.vertices),
        planes: f
            .planes
            .chunks_exact(6)
            .map(|p| ([p[0], p[1], p[2]], [p[3], p[4], p[5]]))
            .collect(),
        solids: f.solids,
    })
}

/// A copy of `shape` meshed to within `deflection` (mm), FreeCAD's
/// angular deflection from it.
pub fn mesh(shape: &Shape, deflection: f64) -> Result<Mesh> {
    let m = sys::section_mesh(shape.raw(), deflection).map_err(failed)?;
    Ok(Mesh {
        nodes: points(&m.nodes),
        triangles: m
            .triangles
            .chunks_exact(3)
            .map(|t| [t[0], t[1], t[2]])
            .collect(),
    })
}

/// How a cut's wires become points: each edge to within `share` of its
/// wire's size (at least 1e-4 mm) and turning at most `turn` radians
/// from one point to the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing {
    pub share: f64,
    pub turn: f64,
}

/// `shape` cut by each plane `span · p = at` of `ats` (`span`, `e1`, `e2`
/// unit vectors square to each other, the planes' own
/// coordinates): per station, its wires as points. A station `sliced` is
/// cut alone (a plane lying on one of the shape's faces); the rest of a
/// solid's in one section, a plane whose wires do not all close sliced
/// too.
pub fn cuts(
    shape: &Shape,
    span: [f64; 3],
    across: ([f64; 3], [f64; 3]),
    ats: &[f64],
    sliced: &[bool],
    spacing: Spacing,
) -> Result<Vec<Vec<Outline>>> {
    let flags: Vec<u8> = sliced.iter().map(|&s| u8::from(s)).collect();
    let made = sys::section_cuts(
        shape.raw(),
        &span,
        &across.0,
        &across.1,
        ats,
        &flags,
        spacing.share,
        spacing.turn,
    )
    .map_err(failed)?;
    let mut out = vec![Vec::new(); ats.len()];
    for o in made {
        if let Some(at) = out.get_mut(o.station as usize) {
            at.push(Outline {
                closed: o.closed,
                points: points(&o.points),
            });
        }
    }
    Ok(out)
}
