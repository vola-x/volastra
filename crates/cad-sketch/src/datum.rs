//! A plane, an axis or a point of the part as a sketch sees it: what a sketch links of one, worked out here once for
//! the app, which offers it to select from the Features tree while the
//! sketch is open, and for the engine, which keeps the link and follows the
//! datum when it moves.
//!
//! A plane is the line where it crosses the sketch's plane, and nothing
//! where the two are parallel; an axis is the line it projects to, or the
//! point it is seen as where it is square to the sketch; a point is the
//! point it projects to. A line runs [`HALF_LENGTH`] each side of where the
//! datum is placed, as the view draws a made axis; the solver reads every
//! line as running on without end, so its length changes no dimension.

use cad_protocol::sketch::{Geometry, Point2, UnderlayItem};

/// How far a datum's line runs each side of where the datum is, mm: as far
/// as the view draws a made axis (`refgeom_view::AXIS_HALF_LENGTH`).
pub const HALF_LENGTH: f64 = 40.0;

/// Below this a direction has no length: a plane parallel to the sketch,
/// an axis square to it.
const TINY: f64 = 1e-9;

/// How near a datum must be seen to the sketch's plane or its origin to be
/// taken as there, mm.
const SAME: f64 = 1e-7;

/// A reference plane, axis or point, where it is in the part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Datum {
    /// Through `origin`, square to `normal`.
    Plane {
        origin: [f64; 3],
        normal: [f64; 3],
    },
    /// Through `origin`, along `direction`.
    Axis {
        origin: [f64; 3],
        direction: [f64; 3],
    },
    Point {
        at: [f64; 3],
    },
}

/// A sketch's plane: its origin and its unit axes, `normal` square to `x`
/// and `y`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub origin: [f64; 3],
    pub x: [f64; 3],
    pub y: [f64; 3],
    pub normal: [f64; 3],
}

/// Why a datum gives nothing in a sketch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unseen {
    /// A plane parallel to the sketch's: it crosses it nowhere.
    Parallel,
    /// Where it crosses was asked of what does not cross the sketch's
    /// plane: an axis parallel to it, a point off it.
    NotCrossing,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

impl Frame {
    /// Where `p` is seen in the sketch: its projection, in the sketch's
    /// axes.
    pub fn local(&self, p: [f64; 3]) -> Point2 {
        let d = sub(p, self.origin);
        [dot(d, self.x), dot(d, self.y)]
    }

    /// How far `p` is from the sketch's plane, along its normal.
    pub fn height(&self, p: [f64; 3]) -> f64 {
        dot(sub(p, self.origin), self.normal)
    }

    /// A direction as the sketch sees it: its part in the plane.
    fn along(&self, d: [f64; 3]) -> Point2 {
        [dot(d, self.x), dot(d, self.y)]
    }
}

/// The line through `at` (sketch coordinates) along `dir` (any length),
/// `HALF_LENGTH` each side.
fn line_through(at: Point2, dir: Point2) -> Geometry {
    let n = dir[0].hypot(dir[1]);
    let u = [dir[0] / n, dir[1] / n];
    Geometry::Line {
        start: [at[0] - u[0] * HALF_LENGTH, at[1] - u[1] * HALF_LENGTH],
        end: [at[0] + u[0] * HALF_LENGTH, at[1] + u[1] * HALF_LENGTH],
    }
}

/// Where a plane through `origin` square to `normal` crosses the sketch's
/// plane: the line, through the point of it nearest the plane's origin.
fn plane_crossing(origin: [f64; 3], normal: [f64; 3], frame: &Frame) -> Result<Geometry, Unseen> {
    let dir = cross(normal, frame.normal);
    let len2 = dot(dir, dir);
    if len2 < TINY * TINY {
        return Err(Unseen::Parallel);
    }
    // the point on both planes nearest the world's origin: for planes
    // n1·p = h1 and n2·p = h2, (h1 (n2 × d) + h2 (d × n1)) / |d|²
    let (h1, h2) = (dot(normal, origin), dot(frame.normal, frame.origin));
    let on = scale(
        add(
            scale(cross(frame.normal, dir), h1),
            scale(cross(dir, normal), h2),
        ),
        1.0 / len2,
    );
    // moved along the line to where it passes nearest the plane's origin
    let unit = scale(dir, 1.0 / len2.sqrt());
    let at = add(on, scale(unit, dot(sub(origin, on), unit)));
    Ok(line_through(frame.local(at), frame.along(unit)))
}

/// What `datum` is in the sketch on `frame`, seen in it: a plane's
/// crossing, an axis's projection (a point where it is square to the
/// sketch), a point's projection.
pub fn seen(datum: Datum, frame: &Frame) -> Result<Geometry, Unseen> {
    match datum {
        Datum::Plane { origin, normal } => plane_crossing(origin, normal, frame),
        Datum::Axis { origin, direction } => {
            let dir = frame.along(direction);
            let at = frame.local(origin);
            if dir[0].hypot(dir[1]) < TINY {
                Ok(Geometry::Point { at })
            } else {
                Ok(line_through(at, dir))
            }
        }
        Datum::Point { at } => Ok(Geometry::Point {
            at: frame.local(at),
        }),
    }
}

/// Where `datum` crosses the sketch's plane (Intersection Curve's and
/// Pierce's reading): a plane's line, as [`seen`]; the point where an axis
/// pierces it; a point lying in it.
pub fn crossing(datum: Datum, frame: &Frame) -> Result<Geometry, Unseen> {
    match datum {
        Datum::Plane { .. } => seen(datum, frame),
        Datum::Axis { origin, direction } => {
            let across = dot(direction, frame.normal);
            if across.abs() < TINY {
                return Err(Unseen::NotCrossing);
            }
            let t = -frame.height(origin) / across;
            Ok(Geometry::Point {
                at: frame.local(add(origin, scale(direction, t))),
            })
        }
        Datum::Point { at } if frame.height(at).abs() < SAME => Ok(Geometry::Point {
            at: frame.local(at),
        }),
        Datum::Point { .. } => Err(Unseen::NotCrossing),
    }
}

/// Whether `geometry` (a datum [`seen`]) is the sketch's own origin: the
/// part's origin, a point there or an axis seen end-on through it, which the
/// sketch has already. A line along the sketch's own axis is not taken as
/// that axis: the axes are no curve Automode Dimension measures, so a plane
/// or an axis comes in as a line of its own.
pub fn at_origin(geometry: &Geometry) -> bool {
    matches!(geometry, Geometry::Point { at } if at[0].abs() < SAME && at[1].abs() < SAME)
}

/// Whether underlay item `u` is a plane, an axis or a point of the part,
/// which the app adds to the underlay when its row is selected: named
/// whole, its element empty. The view draws nothing of it in the sketch,
/// so no snap or pick in the view takes it (`SketchModel::in_reach`).
pub fn added(u: &UnderlayItem) -> bool {
    u.source.element.as_str().is_empty()
}
