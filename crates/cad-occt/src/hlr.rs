//! A model projected onto a view plane with exact hidden-line removal, for
//! drawings (`cpp/hlr.cpp`): OCCT's HLRBRep walked as its own
//! `HLRBRep_HLRToShape` walks it, each piece typed in the view frame and
//! named by the model element it draws, read from HLR's record of what it
//! came from rather than found again by geometry (FreeCAD's kernel's
//! projection.py). Sections cut the model first and follow the cut's
//! history, so an edge the plane trims still names its model edge. And the
//! geometry drawing references give of an element (FreeCAD's kernel's
//! geometry.element_geometry).

use crate::hlr_ffi::ffi as sys;
use crate::{Cancel, Kind, Result, Shape, failed};

/// What a projection depends on besides the shapes: the OCCT linked (its
/// `make occt` stamp: the tag and the patches) and this bridge's
/// hidden-line code. A projection kept across sessions (a drawing's, in
/// its file) is the same only while these are.
pub const PROJECTOR: [&[u8]; 4] = [
    env!("CAD_OCCT_STAMP").as_bytes(),
    include_bytes!("../cpp/hlr.cpp"),
    include_bytes!("../cpp/occlude.cpp"),
    include_bytes!("../cpp/meet.cpp"),
];

/// A 2D curve in the view frame (x along the view's right, y up, origin at
/// the model origin, mm). Angles are radians counter-clockwise from +x;
/// arcs run counter-clockwise from `start` to `end`, `end - start` in
/// (0, 2π].
#[derive(Clone, Debug, PartialEq)]
pub enum Curve2 {
    Line {
        start: [f64; 2],
        end: [f64; 2],
    },
    Circle {
        center: [f64; 2],
        radius: f64,
    },
    Arc {
        center: [f64; 2],
        radius: f64,
        start: f64,
        end: f64,
    },
    Ellipse {
        center: [f64; 2],
        major: f64,
        minor: f64,
        rotation: f64,
    },
    EllipticArc {
        center: [f64; 2],
        major: f64,
        minor: f64,
        rotation: f64,
        start: f64,
        end: f64,
    },
    Polyline {
        points: Vec<[f64; 2]>,
    },
}

/// What kind of model edge a projected curve draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    /// Where faces meet at an angle.
    Sharp,
    /// Where faces meet smoothly (a fillet's boundary).
    Tangent,
    /// A curved face's outline, which no edge draws.
    Silhouette,
}

/// A model element: its body (the place in the bodies given) and its
/// index on that body (1-based, map order).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Element {
    pub kind: Kind,
    pub body: usize,
    pub index: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    pub curve: Curve2,
    pub visible: bool,
    pub class: Class,
    /// The edge it draws (a split edge's whole one); a silhouette's face;
    /// none for what a section's cut made.
    pub source: Option<Element>,
}

/// A model vertex as the view shows it: visible where a visible piece of
/// an edge ends on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub at: [f64; 2],
    pub visible: bool,
    pub vertex: Element,
}

/// A face the section plane cut, of body `body`: its outer loop first,
/// then its holes, each as curves running along it.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub body: usize,
    pub loops: Vec<Vec<Curve2>>,
}

/// A section's plane: what lies on the `normal` side is taken away.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub origin: [f64; 3],
    pub normal: [f64; 3],
}

/// Where a projection's time went, ms.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Timing {
    pub cut: f64,
    /// HLR's data built (each body's outlines found), within `hlr`.
    pub update: f64,
    pub hlr: f64,
    pub walk: f64,
    pub points: f64,
    /// How many threads the hiding was split across.
    pub shares: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Projection {
    /// Sharp and tangent edges, then outlines; each visible, then hidden
    /// (FreeCAD's kernel's order). Seams are never sent.
    pub curves: Vec<Curve>,
    pub points: Vec<Point>,
    pub regions: Vec<Region>,
    /// Nothing was left to project (a section past the model).
    pub empty: bool,
    /// The lines of the bodies wholly behind others were left out, being
    /// more than asked for ([`project_with`]'s `hidden_at_most`).
    pub hidden_left_out: bool,
    pub timing: Timing,
}

fn curve2(c: &sys::HlrCurve) -> Option<Curve2> {
    let d = &c.data;
    let p = |i: usize| [d[i], d[i + 1]];
    Some(match c.kind {
        0 if d.len() >= 4 => Curve2::Line {
            start: p(0),
            end: p(2),
        },
        1 if d.len() >= 3 => Curve2::Circle {
            center: p(0),
            radius: d[2],
        },
        2 if d.len() >= 5 => Curve2::Arc {
            center: p(0),
            radius: d[2],
            start: d[3],
            end: d[4],
        },
        3 if d.len() >= 5 => Curve2::Ellipse {
            center: p(0),
            major: d[2],
            minor: d[3],
            rotation: d[4],
        },
        4 if d.len() >= 7 => Curve2::EllipticArc {
            center: p(0),
            major: d[2],
            minor: d[3],
            rotation: d[4],
            start: d[5],
            end: d[6],
        },
        5 => Curve2::Polyline {
            points: d.chunks_exact(2).map(|q| [q[0], q[1]]).collect(),
        },
        _ => return None,
    })
}

/// `bodies` projected along `toward` (from the model toward the viewer,
/// unit) with `right` the sheet's +x (unit, perpendicular to it), every
/// class and visibility; cut first by `cut`'s planes in order (a section of
/// a section: its parents' first, its own last) when there are any, its own
/// plane's faces the regions. Sources are named on `bodies` as given.
///
/// The hiding is split across threads, as many as the model keeps busy on
/// the machine's performance cores (each with HLR's data of its own, the
/// outlines found once, a curved face that could hide thousands of edges
/// split by edges, what those hide whole told to all, and the other faces
/// dealt out whole by a plan made before the hiding). The projection is
/// the same every time and on any number of threads, curve
/// for curve and in its order, so on any computer: nothing a face's hiding
/// comes to may read what its thread met before. [`project_on`] names the number of threads.
pub fn project(
    bodies: &[&Shape],
    toward: [f64; 3],
    right: [f64; 3],
    cut: &[Plane],
) -> Result<Projection> {
    project_on(bodies, toward, right, cut, 0)
}

/// [`project`] with its hiding split across `threads` threads (0: as many
/// as the model keeps busy).
pub fn project_on(
    bodies: &[&Shape],
    toward: [f64; 3],
    right: [f64; 3],
    cut: &[Plane],
    threads: u32,
) -> Result<Projection> {
    project_with(
        bodies,
        toward,
        right,
        cut,
        &[],
        threads,
        DEFLECTION,
        None,
        &KeptMeshes::default(),
        &Cancel::new(),
    )
}

/// What the views of one model make on their way and keep for its next view:
/// the coarse meshes that tell what is wholly behind something else
/// (`cpp/occlude.h`). One a document; a projection is the same whatever it
/// holds, and one with none kept makes what it needs.
pub struct KeptMeshes(cxx::UniquePtr<sys::KeptMeshes>);

// Safety: what it holds is behind its own lock, and the shapes it holds are
// counted by atomics as any (`Shape`).
unsafe impl Send for sys::KeptMeshes {}
unsafe impl Sync for sys::KeptMeshes {}

impl Default for KeptMeshes {
    fn default() -> Self {
        Self(sys::new_kept_meshes())
    }
}

/// How far a projected curve that is neither a line, an arc nor an
/// ellipse's may lie from its polyline unless asked otherwise (mm).
pub const DEFLECTION: f64 = 0.01;

/// [`project_on`] with the bodies `whole` (indices into `bodies`) left uncut
/// by the section (an assembly's fasteners, shafts and pins, as they are
/// usually kept out of a section): each stays whole where the planes would
/// cut it, goes only when it lies wholly on a side they take away, and
/// makes no region. A curve that is neither a line, an arc nor an ellipse's
/// is a polyline within `deflection` mm of it ([`DEFLECTION`] as a rule;
/// Settings' Curve quality). With more than `hidden_at_most`
/// edges in bodies wholly behind others, their lines are neither worked out
/// nor returned ([`Projection::hidden_left_out`]). `meshes` are the model's,
/// from its views before. `cancel` stops it ([`OcctError::Cancelled`]).
#[allow(clippy::too_many_arguments)]
pub fn project_with(
    bodies: &[&Shape],
    toward: [f64; 3],
    right: [f64; 3],
    cut: &[Plane],
    whole: &[usize],
    threads: u32,
    deflection: f64,
    hidden_at_most: Option<usize>,
    meshes: &KeptMeshes,
    cancel: &Cancel,
) -> Result<Projection> {
    let model = Shape::compound(bodies.iter().copied())?;
    let planes: Vec<f64> = cut
        .iter()
        .flat_map(|p| p.origin.into_iter().chain(p.normal))
        .collect();
    let whole: Vec<u32> = whole.iter().map(|&b| b as u32).collect();
    let r = sys::hlr_project(
        model.raw(),
        toward,
        right,
        &planes,
        &whole,
        threads,
        deflection,
        hidden_at_most.map_or(u32::MAX, |n| u32::try_from(n).unwrap_or(u32::MAX)),
        meshes.0.as_ref().expect("made with it"),
        cancel.raw(),
    )
    .map_err(crate::ops::stopped(cancel))?;
    let element = |kind: Kind, body: u32, index: u32| Element {
        kind,
        body: body as usize,
        index,
    };
    let curves = r
        .curves
        .iter()
        .filter_map(|c| {
            Some(Curve {
                curve: curve2(c)?,
                visible: c.visible,
                class: match c.cls {
                    0 => Class::Sharp,
                    1 => Class::Tangent,
                    _ => Class::Silhouette,
                },
                source: match c.source {
                    1 => Some(element(Kind::Edge, c.body, c.index)),
                    2 => Some(element(Kind::Face, c.body, c.index)),
                    _ => None,
                },
            })
        })
        .collect();
    let points = r
        .points
        .iter()
        .map(|p| Point {
            at: p.at,
            visible: p.visible,
            vertex: element(Kind::Vertex, p.body, p.index),
        })
        .collect();
    let regions = r
        .regions
        .iter()
        .map(|g| Region {
            body: g.body as usize,
            loops: g
                .loops
                .iter()
                .map(|l| l.curves.iter().filter_map(curve2).collect())
                .collect(),
        })
        .collect();
    Ok(Projection {
        curves,
        points,
        regions,
        empty: r.empty,
        hidden_left_out: r.hidden_left_out,
        timing: Timing {
            cut: r.cut_ms,
            update: r.update_ms,
            hlr: r.hlr_ms,
            walk: r.walk_ms,
            points: r.points_ms,
            shares: r.shares,
        },
    })
}

/// An element's geometry as a drawing reference gives it, model
/// coordinates, mm.
#[derive(Clone, Debug, PartialEq)]
pub enum Geometry {
    Point {
        at: [f64; 3],
    },
    Line {
        start: [f64; 3],
        end: [f64; 3],
    },
    /// A full circle, or an arc from `start` to `end` (points on it).
    Circle {
        center: [f64; 3],
        axis: [f64; 3],
        radius: f64,
        ends: Option<([f64; 3], [f64; 3])>,
    },
    /// Any other curve, within 0.01 mm.
    Curve {
        points: Vec<[f64; 3]>,
    },
    /// A point on it (its centre of area) and its normal out of the
    /// material.
    Plane {
        origin: [f64; 3],
        normal: [f64; 3],
    },
    /// The point of its axis level with its centre of area.
    Cylinder {
        origin: [f64; 3],
        axis: [f64; 3],
        radius: f64,
    },
    /// Any other face: its centre of area.
    Surface {
        center: [f64; 3],
    },
}

/// Each of `elements` of `shape` (1-based, map order) as a drawing
/// reference gives its geometry; none for one the shape lacks.
pub fn geometry(shape: &Shape, elements: &[(Kind, u32)]) -> Result<Vec<Option<Geometry>>> {
    let kinds: Vec<u8> = elements.iter().map(|(k, _)| *k as u8).collect();
    let indices: Vec<u32> = elements.iter().map(|(_, i)| *i).collect();
    let all = sys::element_geometry(shape.raw(), &kinds, &indices).map_err(failed)?;
    Ok(all
        .iter()
        .map(|g| {
            let d = &g.data;
            let p = |i: usize| [d[i], d[i + 1], d[i + 2]];
            Some(match g.kind {
                0 if d.len() >= 3 => Geometry::Point { at: p(0) },
                1 if d.len() >= 6 => Geometry::Line {
                    start: p(0),
                    end: p(3),
                },
                2 if d.len() >= 7 => Geometry::Circle {
                    center: p(0),
                    axis: p(3),
                    radius: d[6],
                    ends: (d.len() >= 13).then(|| (p(7), p(10))),
                },
                3 => Geometry::Curve {
                    points: d.chunks_exact(3).map(|q| [q[0], q[1], q[2]]).collect(),
                },
                4 if d.len() >= 6 => Geometry::Plane {
                    origin: p(0),
                    normal: p(3),
                },
                5 if d.len() >= 7 => Geometry::Cylinder {
                    origin: p(0),
                    axis: p(3),
                    radius: d[6],
                },
                6 if d.len() >= 3 => Geometry::Surface { center: p(0) },
                _ => return None,
            })
        })
        .collect())
}
