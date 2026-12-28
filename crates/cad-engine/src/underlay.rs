//! `sketch.underlay`: the model under a sketch, projected into it, for drawing to snap to and
//! Project Geometry to pick from ("Sketching on a face, the model underneath"): what the
//! sketch may refer to (the bodies as the timeline leaves them before it, and of the sketches
//! before it those showing), each vertex a point and each edge the curve it projects to:
//! lines, circles and arcs from any angle, a curve seen edge-on as the line over its extent;
//! every other curve from any angle too, exactly (a circle seen aslant as the ellipse it is
//! seen as, an ellipse in a parallel plane as itself, any other as the B-spline it projects
//! to); no seam, as the view draws none, but a curved face's in the plane, its outline there,
//! and no vertex only seams and full circles meet; a sketch's line seen end-on as the point
//! it is seen as, named for the line, so a click where it is drawn takes it, and a body's
//! edge so where it crosses the plane, so Pierce holds a point there; a body's edges and
//! vertices with the same projection once, the one nearest the plane, what lies in the plane
//! first, after the sketches' curves; another sketch's curves and points never merged (each
//! is picked where its sketch draws it, by its name: merged, a sketch seen edge-on kept one
//! curve of each set lying on one line, and the rest took no click), its points at one place
//! once.
//!
//! The app asks whenever a sketch opens, so it is read from what the
//! rebuild already has: each element's geometry from its body's topology
//! (lines and circles projected here, no call into OCCT a vertex or an
//! edge), OCCT asked only for what topology does not say (a circle's own
//! axes where it is seen edge-on, a free-form curve's exact projection,
//! seams on a body with a round face).

use crate::doc::Doc;
use crate::part::{PartBodies, Upto};
use crate::sketch_model::current;
use crate::{Answer, Engine, plain};
use cad_core::ids::{ElementKind, ElementName, ObjectName};
use cad_features::placed::geometry_of;
use cad_features::{Plane, Sketch};
use cad_model::ObjectId;
use cad_occt::geom::{Curve, CurveHandle};
use cad_occt::{EdgeInfo, Kind, Shape};
use cad_protocol::methods::feature::ElementRef;
use cad_protocol::methods::sketch as ps;
use cad_protocol::sketch::{ConstraintKind, Geometry, PointPos, UnderlayItem};
use cad_words::engine::underlay as words;
use std::collections::{HashMap, HashSet};

/// What counts as in the plane (the kernel's `_FLAT`).
const FLAT: f64 = 1e-6;

/// The sketch's frame: the world into its coordinates.
#[derive(Clone, Copy)]
struct To {
    o: [f64; 3],
    x: [f64; 3],
    y: [f64; 3],
    n: [f64; 3],
}

impl To {
    fn of(p: &Plane) -> To {
        To {
            o: p.origin,
            x: p.x_axis,
            y: p.y_axis,
            n: p.normal,
        }
    }

    fn at(&self, p: [f64; 3]) -> [f64; 3] {
        let d = [p[0] - self.o[0], p[1] - self.o[1], p[2] - self.o[2]];
        [dot(d, self.x), dot(d, self.y), dot(d, self.n)]
    }

    fn turned(&self, v: [f64; 3]) -> [f64; 3] {
        [dot(v, self.x), dot(v, self.y), dot(v, self.n)]
    }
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

/// An edge as the underlay reads it: from a body's topology, or a
/// sketch's curve placed in the model.
struct EdgeSeen<'a> {
    /// 0 a line, 1 a circle, else another curve (OCCT's numbering).
    curve: u8,
    start: [f64; 3],
    end: [f64; 3],
    centre: [f64; 3],
    axis: [f64; 3],
    radius: f64,
    closed: bool,
    /// The shape holding it and its index there, for what topology does
    /// not say.
    shape: &'a Shape,
    index: u32,
}

impl<'a> EdgeSeen<'a> {
    fn of(info: &EdgeInfo, shape: &'a Shape, index: u32) -> EdgeSeen<'a> {
        EdgeSeen {
            curve: info.curve,
            start: info.start,
            end: info.end,
            centre: info.location,
            axis: info.direction,
            radius: info.radius,
            closed: info.first_vertex != 0 && info.first_vertex == info.last_vertex,
            shape,
            index,
        }
    }
}

fn line(a: [f64; 2], b: [f64; 2]) -> Geometry {
    Geometry::Line { start: a, end: b }
}

/// The farthest two of `pts` (the first found of equals): the first, the
/// unit direction to the second, their distance; none under 1e-7 apart.
fn farthest(pts: &[[f64; 2]]) -> Option<([f64; 2], [f64; 2], f64)> {
    let mut far = -1.0;
    let (mut a, mut b) = ([0.0; 2], [0.0; 2]);
    for p in pts {
        for q in pts {
            let d = (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2);
            if d > far {
                far = d;
                (a, b) = (*p, *q);
            }
        }
    }
    let length = (b[0] - a[0]).hypot(b[1] - a[1]);
    (length >= 1e-7).then(|| (a, [(b[0] - a[0]) / length, (b[1] - a[1]) / length], length))
}

/// The line from `a` along `u` over the extent of `pts`.
fn over(pts: &[[f64; 2]], a: [f64; 2], u: [f64; 2]) -> Geometry {
    let along = pts
        .iter()
        .map(|p| (p[0] - a[0]) * u[0] + (p[1] - a[1]) * u[1]);
    let (lo, hi) = along.fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), t| {
        (l.min(t), h.max(t))
    });
    line(
        [a[0] + u[0] * lo, a[1] + u[1] * lo],
        [a[0] + u[0] * hi, a[1] + u[1] * hi],
    )
}

/// A circle square to the plane, as the line over its extent: its ends and
/// the points where it is farthest along the line (the kernel's
/// `_circle_edge_on`). Its own axes and range from OCCT.
fn circle_edge_on(to: &To, e: &EdgeSeen<'_>) -> Option<Geometry> {
    let curve = CurveHandle::of_edge(e.shape, e.index).ok()?;
    let (first, last, _, _) = curve.range().ok()?;
    let frame = match curve.describe().ok()? {
        Curve::Circle { frame, .. } => frame,
        Curve::Trimmed { basis, .. } => match *basis {
            Curve::Circle { frame, .. } => frame,
            _ => return None,
        },
        _ => return None,
    };
    let (x3, y3) = (frame.x, cross(frame.z, frame.x));
    let r = e.radius;
    let at = |t: f64| {
        let (c, s) = (r * t.cos(), r * t.sin());
        let p = [
            frame.origin[0] + c * x3[0] + s * y3[0],
            frame.origin[1] + c * x3[1] + s * y3[1],
            frame.origin[2] + c * x3[2] + s * y3[2],
        ];
        let q = to.at(p);
        [q[0], q[1]]
    };
    let mut sub: Vec<[f64; 2]> = (0..=96)
        .step_by(8)
        .map(|k| at(first + (last - first) * k as f64 / 96.0))
        .collect();
    let (a, u, _) = farthest(&sub)?;
    let (x, y) = (to.turned(x3), to.turned(y3));
    let t0 = (y[0] * u[0] + y[1] * u[1]).atan2(x[0] * u[0] + x[1] * u[1]);
    for t in [t0, t0 + std::f64::consts::PI] {
        let t = first + (t - first).rem_euclid(std::f64::consts::TAU);
        if t <= last + 1e-12 {
            sub.push(at(t));
        }
    }
    Some(over(&sub, a, u))
}

/// A circle seen aslant (centre `c` and axis `n` in the sketch's
/// coordinates, its ends `a` and `b` there): the ellipse it projects to
/// (the kernel's `_circle_seen`).
fn circle_seen(
    c: [f64; 3],
    n: [f64; 3],
    r: f64,
    closed: bool,
    a: [f64; 3],
    b: [f64; 3],
) -> Geometry {
    let (ux, uy) = (-n[1], n[0]);
    let length = ux.hypot(uy);
    let (ux, uy) = (ux / length, uy / length);
    let minor = r * n[2].abs();
    let angle = uy.atan2(ux);
    if closed {
        return Geometry::Ellipse {
            center: [c[0], c[1]],
            major_radius: r,
            minor_radius: minor,
            angle,
        };
    }
    let t = |p: [f64; 3]| {
        let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
        ((-uy * dx + ux * dy) / minor).atan2((ux * dx + uy * dy) / r)
    };
    let (mut t0, mut t1) = (t(a), t(b));
    if n[2] < 0.0 {
        std::mem::swap(&mut t0, &mut t1);
    }
    while t1 <= t0 {
        t1 += std::f64::consts::TAU;
    }
    Geometry::EllipticalArc {
        center: [c[0], c[1]],
        major_radius: r,
        minor_radius: minor,
        angle,
        start_angle: t0,
        end_angle: t1,
    }
}

/// A free-form curve seen edge-on, as the line over its extent; none when
/// it does not project to a line (the kernel's `_maybe_straight` and
/// `_edge_on_in`).
fn other_edge_on(to: &To, e: &EdgeSeen<'_>) -> Option<Geometry> {
    let flat = |p: [f64; 3]| {
        let q = to.at(p);
        [q[0], q[1]]
    };
    let five: Vec<[f64; 2]> = e
        .shape
        .edge_points(e.index, 5)
        .ok()?
        .into_iter()
        .map(flat)
        .collect();
    if let Some((a, u, length)) = farthest(&five)
        && five
            .iter()
            .any(|p| ((p[0] - a[0]) * u[1] - (p[1] - a[1]) * u[0]).abs() > 1e-3 * length.max(1.0))
    {
        return None;
    }
    let pts: Vec<[f64; 2]> = e
        .shape
        .edge_points(e.index, 97)
        .ok()?
        .into_iter()
        .map(flat)
        .collect();
    let sub: Vec<[f64; 2]> = pts.iter().step_by(8).copied().collect();
    let (a, u, length) = farthest(&sub)?;
    let off = 1e-6 * length.max(1.0);
    if pts
        .iter()
        .any(|p| ((p[0] - a[0]) * u[1] - (p[1] - a[1]) * u[0]).abs() > off)
    {
        return None;
    }
    // the extent exactly: its ends, and where it turns back along the
    // line, found between the samples (the samples'
    // alone left a 24 mm ellipse 2.7e-3 mm short)
    let exact = CurveHandle::of_edge(e.shape, e.index)
        .ok()
        .and_then(|c| extent_along(to, &c, &pts, a, u));
    Some(match exact {
        Some((lo, hi)) => line(
            [a[0] + u[0] * lo, a[1] + u[1] * lo],
            [a[0] + u[0] * hi, a[1] + u[1] * hi],
        ),
        None => over(&pts, a, u),
    })
}

/// How far along `u` from `a` a curve seen edge-on reaches, both ways:
/// `pts` its points in the sketch at parameters evenly over its range (as
/// `Shape::edge_points` gives them), each sample that is the farthest of
/// its neighbours taken to where the curve's slope along `u` is nothing
/// (regula falsi on its first derivative, Illinois'), its ends as they
/// are. None where the curve cannot be read.
fn extent_along(
    to: &To,
    curve: &CurveHandle,
    pts: &[[f64; 2]],
    a: [f64; 2],
    u: [f64; 2],
) -> Option<(f64, f64)> {
    let (first, last, _, periodic) = curve.range().ok()?;
    let n = pts.len().checked_sub(1).filter(|n| *n >= 2)?;
    let at = |k: f64| first + (last - first) * k / n as f64;
    let along = |p: [f64; 2]| (p[0] - a[0]) * u[0] + (p[1] - a[1]) * u[1];
    let s: Vec<f64> = pts.iter().map(|p| along(*p)).collect();
    // the slope along `u` at `t`
    let slope = |t: f64| -> Option<f64> {
        let (_, d) = curve.d1(t).ok()?;
        let v = to.turned(d);
        Some(v[0] * u[0] + v[1] * u[1])
    };
    let value = |t: f64| -> Option<f64> {
        let q = to.at(curve.value(t).ok()?);
        Some(along([q[0], q[1]]))
    };
    // where the slope is nothing between `t0` and `t1` (its signs apart)
    let turn = |mut t0: f64, mut t1: f64| -> Option<f64> {
        let (mut f0, mut f1) = (slope(t0)?, slope(t1)?);
        if f0 == 0.0 {
            return Some(t0);
        }
        if f1 == 0.0 {
            return Some(t1);
        }
        if f0.signum() == f1.signum() {
            return None;
        }
        let mut side = 0;
        for _ in 0..60 {
            let t = (t0 * f1 - t1 * f0) / (f1 - f0);
            let f = slope(t)?;
            if f == 0.0 || (t1 - t0).abs() <= 1e-15 * (1.0 + t.abs()) {
                return Some(t);
            }
            if f.signum() == f0.signum() {
                (t0, f0) = (t, f);
                if side == -1 {
                    f1 *= 0.5;
                }
                side = -1;
            } else {
                (t1, f1) = (t, f);
                if side == 1 {
                    f0 *= 0.5;
                }
                side = 1;
            }
        }
        Some(0.5 * (t0 + t1))
    };
    let (mut lo, mut hi) = (s[0].min(s[n]), s[0].max(s[n]));
    for k in 0..=n {
        // a closed periodic curve's samples run round: its first and last
        // are one point, and its neighbours either side of it
        let (prev, next) = match (k, periodic) {
            (0, true) => (s[n - 1], s[1]),
            (0, false) => continue,
            (k, true) if k == n => continue,
            (k, false) if k == n => continue,
            (k, _) => (s[k - 1], s[k + 1]),
        };
        let (t0, t1) = (at(k as f64 - 1.0), at(k as f64 + 1.0));
        if s[k] >= prev && s[k] >= next || s[k] <= prev && s[k] <= next {
            let Some(t) = turn(t0, t1) else {
                continue;
            };
            let v = value(t)?;
            lo = lo.min(v);
            hi = hi.max(v);
        }
    }
    Some((lo, hi))
}

/// Edge `e` in the sketch's coordinates (the kernel's `_project`): its
/// geometry (none when it projects to nothing: seen end-on), whether it
/// lies in the plane, and how far its ends are from it. A body's curve
/// other than a line or a circle only in a plane parallel to the sketch,
/// unless `aslant`.
fn project(to: &To, e: &EdgeSeen<'_>, aslant: bool) -> (Option<Geometry>, bool, f64, f64) {
    let (a, b) = (to.at(e.start), to.at(e.end));
    match e.curve {
        0 => {
            let flat = a[2].abs() < FLAT && b[2].abs() < FLAT;
            if (b[0] - a[0]).hypot(b[1] - a[1]) < 1e-7 {
                return (None, flat, a[2], b[2]);
            }
            (Some(line([a[0], a[1]], [b[0], b[1]])), flat, a[2], b[2])
        }
        1 => {
            let axis = to.turned(e.axis);
            let c = to.at(e.centre);
            let flat = c[2].abs() < FLAT;
            if axis[2].abs() < 1e-9 {
                return (circle_edge_on(to, e), false, a[2], b[2]);
            }
            if (axis[2].abs() - 1.0).abs() > 1e-9 {
                let g = aslant.then(|| circle_seen(c, axis, e.radius, e.closed, a, b));
                return (g, flat, a[2], b[2]);
            }
            if e.closed {
                return (
                    Some(Geometry::Circle {
                        center: [c[0], c[1]],
                        radius: e.radius,
                    }),
                    flat,
                    a[2],
                    b[2],
                );
            }
            let mut a0 = (a[1] - c[1]).atan2(a[0] - c[0]);
            let mut a1 = (b[1] - c[1]).atan2(b[0] - c[0]);
            if axis[2] < 0.0 {
                std::mem::swap(&mut a0, &mut a1);
            }
            while a1 <= a0 {
                a1 += std::f64::consts::TAU;
            }
            (
                Some(Geometry::Arc {
                    center: [c[0], c[1]],
                    radius: e.radius,
                    start_angle: a0,
                    end_angle: a1,
                }),
                flat,
                a[2],
                b[2],
            )
        }
        _ => {
            let flat = a[2].abs() < FLAT && b[2].abs() < FLAT;
            let mut g = if flat { None } else { other_edge_on(to, e) };
            if g.is_none() && (aslant || (a[2] - b[2]).abs() < FLAT) {
                g = curve_seen(to, e, aslant);
            }
            (g, flat, a[2], b[2])
        }
    }
}

/// A free-form curve as it projects, exactly (the kernel's
/// `_curve_seen_in`); unless `aslant`, only one in a plane parallel to the
/// sketch (its points as far from the plane as its ends).
fn curve_seen(to: &To, e: &EdgeSeen<'_>, aslant: bool) -> Option<Geometry> {
    if !aslant {
        let z0 = to.at(e.start)[2];
        let pts = e.shape.edge_points(e.index, 5).ok()?;
        if pts[1..4].iter().any(|p| (to.at(*p)[2] - z0).abs() > FLAT) {
            return None;
        }
    }
    let frame = cad_occt::sketch::SketchFrame {
        origin: to.o,
        x: to.x,
        y: to.y,
        normal: to.n,
    };
    let g = cad_occt::sketch::curve_seen(e.shape, e.index, &frame).ok()?;
    geometry_of(&g)
}

/// The kernel's `_key`: a projection rounded to 1e-5, so the same one from
/// several elements comes once (a line either way round).
fn key(g: &Geometry) -> Vec<i64> {
    let r = |v: f64| (v * 1e5).round() as i64;
    let turn = |a: f64| r(a.rem_euclid(std::f64::consts::TAU));
    match g {
        Geometry::Point { at } => vec![0, r(at[0]), r(at[1])],
        Geometry::Line { start, end } => {
            let (a, b) = ((r(start[0]), r(start[1])), (r(end[0]), r(end[1])));
            let (a, b) = if a <= b { (a, b) } else { (b, a) };
            vec![1, a.0, a.1, b.0, b.1]
        }
        Geometry::Circle { center, radius } => vec![2, r(center[0]), r(center[1]), r(*radius)],
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => vec![
            3,
            r(center[0]),
            r(center[1]),
            r(*radius),
            turn(*start_angle),
            turn(*end_angle),
        ],
        Geometry::Ellipse {
            center,
            major_radius,
            minor_radius,
            angle,
        } => vec![
            4,
            r(center[0]),
            r(center[1]),
            r(*major_radius),
            r(*minor_radius),
            r(angle.rem_euclid(std::f64::consts::PI)),
        ],
        Geometry::EllipticalArc {
            center,
            major_radius,
            minor_radius,
            angle,
            start_angle,
            end_angle,
        } => vec![
            5,
            r(center[0]),
            r(center[1]),
            r(*major_radius),
            r(*minor_radius),
            r(angle.rem_euclid(std::f64::consts::PI)),
            turn(*start_angle),
            turn(*end_angle),
        ],
        Geometry::BSpline { poles, degree, .. } => {
            let mut k = vec![6, *degree as i64];
            k.extend(poles.iter().flat_map(|p| [r(p[0]), r(p[1])]));
            k
        }
    }
}

/// One item found, with what orders it: off the plane, how far, a
/// sketch's (0) before a body's (1).
struct Found {
    off: bool,
    far: i64,
    rank: u8,
    object: ObjectName,
    element: ElementName,
    geometry: Geometry,
    /// A line seen end-on: the point it is seen as stands for the line,
    /// never merged with a vertex there.
    end_on: bool,
    /// A curve off the plane with points of it on both sides ([`crosses`]).
    crosses: bool,
}

impl Found {
    /// What it is merged by ([`key`]): a line seen end-on apart from the
    /// points at the same place.
    fn key(&self) -> Vec<i64> {
        let mut k = key(&self.geometry);
        if self.end_on {
            k[0] = 7;
        }
        k
    }
}

/// Whether edge `e`, its ends `za` and `zb` from the plane, crosses the
/// plane: points of it on both sides, past what counts as in it. What Pierce
/// holds a point to, so it is offered only where it can be;
/// one that only ends on the plane or touches it does not (Pierce there held the point to the wrong place). Worked out from what
/// projecting it gave: a line by its ends, a circle by how far it reaches
/// from its centre, an arc or another curve sampled only where its ends do
/// not settle it, so the underlay of a big part costs next to nothing more.
/// A curve that dips through the plane between samples and back is missed.
fn crosses(to: &To, e: &EdgeSeen<'_>, za: f64, zb: f64) -> bool {
    let apart = |a: f64, b: f64| (a > FLAT && b < -FLAT) || (a < -FLAT && b > FLAT);
    if apart(za, zb) {
        return true;
    }
    let sampled = || {
        let Ok(pts) = e.shape.edge_points(e.index, 17) else {
            return false;
        };
        let z: Vec<f64> = pts.iter().map(|p| to.at(*p)[2]).collect();
        z.iter().any(|v| *v > FLAT) && z.iter().any(|v| *v < -FLAT)
    };
    match e.curve {
        0 => false,
        1 => {
            // how far from its centre's distance the circle reaches across
            // the plane's normal
            let axis = to.turned(e.axis);
            let reach = e.radius * (1.0 - axis[2] * axis[2]).max(0.0).sqrt();
            let c = to.at(e.centre)[2];
            if c.abs() + FLAT >= reach {
                false
            } else {
                e.closed || sampled()
            }
        }
        _ => sampled(),
    }
}

/// A line `e` seen end-on (its projection nothing) as the point it is seen
/// as, where it crosses or meets the plane's normal through it.
fn end_on(to: &To, e: &EdgeSeen<'_>) -> Option<Geometry> {
    (e.curve == 0).then(|| {
        let a = to.at(e.start);
        Geometry::Point { at: [a[0], a[1]] }
    })
}

/// How far from the plane, to 1e-6 (the kernel's `round(abs(z), 6)`).
fn far(z: f64) -> i64 {
    (z.abs() * 1e6).round() as i64
}

/// A body's seams, and the vertices only seams and closed edges meet (the
/// kernel's `_seams`): what nobody means to pick or snap to. A body whose
/// faces are all planes has none (its seams asked of OCCT otherwise).
fn seams(shape: &Shape, t: &cad_occt::Topology) -> (HashSet<u32>, HashSet<u32>) {
    if t.faces.iter().all(|f| f.surface == 0) {
        return (HashSet::new(), HashSet::new());
    }
    let seams: HashSet<u32> = cad_occt::sketch::seam_edges(shape)
        .unwrap_or_default()
        .into_iter()
        .collect();
    let list: Vec<u32> = seams.iter().copied().collect();
    let reads_as = cad_occt::sketch::seam_split_edges(shape).unwrap_or_default();
    let points = cad_features::seam_vertices(t, &list, &reads_as);
    (seams, points)
}

/// A body's vertices and edges, each named on the part as the feature that
/// last changed it before the sketch leaves it (`KindN` there, what
/// `add_external` reads back).
fn body_items(
    to: &To,
    body: &cad_features::Body,
    object: &ObjectName,
    offsets: [u32; 3],
    found: &mut Vec<Found>,
) {
    let shape = &body.shape.shape;
    let t = &body.shape.topology;
    let (seam_edges, seam_points) = seams(shape, t);
    let name = |kind: Kind, i: u32| {
        let k = match kind {
            Kind::Vertex => ElementKind::Vertex,
            Kind::Edge => ElementKind::Edge,
            Kind::Face => ElementKind::Face,
        };
        ElementName::new(k, offsets[kind as usize] + i)
    };
    for (i, p) in t.vertices.iter().enumerate() {
        let v = i as u32 + 1;
        if seam_points.contains(&v) {
            continue;
        }
        let q = to.at(*p);
        found.push(Found {
            off: q[2].abs() >= FLAT,
            far: far(q[2]),
            rank: 1,
            object: object.clone(),
            element: name(Kind::Vertex, v),
            geometry: Geometry::Point { at: [q[0], q[1]] },
            end_on: false,
            crosses: false,
        });
    }
    for (i, info) in t.edges.iter().enumerate() {
        let e = i as u32 + 1;
        if info.degenerated {
            continue;
        }
        // every edge the view draws, at any angle, as it projects: what
        // the sketch picks to project and relate to (a curved edge off
        // the plane could not be picked). The view draws no seam, but a
        // curved face's in the sketch's plane is that face's outline
        // there (a revolve's profile sketched on it).
        let seen = EdgeSeen::of(info, shape, e);
        let seam = seam_edges.contains(&e);
        let in_plane = |p: [f64; 3]| to.at(p)[2].abs() < FLAT;
        let curved = || {
            t.faces_of_edge(e)
                .iter()
                .any(|f| t.faces[*f as usize - 1].surface != 0)
        };
        if seam && !(in_plane(seen.start) && in_plane(seen.end) && curved()) {
            continue;
        }
        let (g, flat, za, zb) = project(to, &seen, true);
        // seen end-on, the point it is where it crosses the plane: what
        // Pierce takes of an edge square to it; one that
        // only ends on it or stops short is its vertices there, as before
        let crossing = !flat && crosses(to, &seen, za, zb);
        let (g, end_on) = match g {
            Some(g) => (Some(g), false),
            None => (end_on(to, &seen).filter(|_| crossing), true),
        };
        let Some(g) = g.filter(|_| flat || !seam) else {
            continue;
        };
        found.push(Found {
            off: !flat,
            far: far(za.abs().min(zb.abs())),
            rank: 1,
            object: object.clone(),
            element: name(Kind::Edge, e),
            geometry: g,
            end_on,
            crosses: crossing,
        });
    }
}

/// Which of a sketch's curves the app does not draw: what an
/// `internal_alignment` holds to a curve (a spline's control points, an
/// ellipse's foci), but an ellipse's axes, which it draws.
fn internal(s: &Sketch) -> HashSet<i32> {
    let mut out = HashSet::new();
    for c in &s.state.constraints {
        if c.kind != ConstraintKind::InternalAlignment {
            continue;
        }
        let held = c
            .second
            .and_then(|r| s.state.geometry.get(r.geo.0.max(0) as usize))
            .map(|g| &g.geometry);
        let axis = c.first.pos == PointPos::None
            && matches!(
                held,
                Some(Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. })
            );
        if !axis {
            out.insert(c.first.geo.0);
        }
    }
    // a round absorbed into a corner is not there to take: the curves that
    // meet there are
    out.extend(
        s.state
            .geometry
            .iter()
            .filter(|g| g.geometry.is_dot())
            .map(|g| g.id.0),
    );
    out
}

/// Another sketch's curves and points, each named by its geometry
/// (`GeoN`, a point `StartN` or `EndN`), from any angle: its own curves and
/// their ends, and its construction curves (their ends where one is seen
/// edge-on), as the kernel gives a sketch's shape and its construction
/// geometry. Not what the app does not draw (`internal`).
fn sketch_items(to: &To, s: &Sketch, object: &ObjectName, found: &mut Vec<Found>) {
    let skip = internal(s);
    let point = |found: &mut Vec<Found>, element: String, p: [f64; 3]| {
        let q = to.at(p);
        found.push(Found {
            off: q[2].abs() >= FLAT,
            far: far(q[2]),
            rank: 0,
            object: object.clone(),
            element: ElementName(element),
            geometry: Geometry::Point { at: [q[0], q[1]] },
            end_on: false,
            crosses: false,
        });
    };
    for (i, item) in s.state.geometry.iter().enumerate() {
        if skip.contains(&(i as i32)) {
            continue;
        }
        let tag = s.tags.get(i).copied().unwrap_or(0);
        if let Geometry::Point { .. } = item.geometry {
            if let Some(p) = cad_features::placed::sketch_point(s, tag, 0) {
                point(found, format!("Start{i}"), p);
            }
            continue;
        }
        // a 3D sketch's where it is: placed as a plane's, it was read as seen
        // from the top
        let Some((curve, _, _)) = cad_features::sketch_curve(s, i) else {
            continue;
        };
        let Some(edge) = curve
            .to_occt()
            .ok()
            .and_then(|h| h.range().ok().and_then(|(f, l, _, _)| h.edge(f, l).ok()))
        else {
            continue;
        };
        let Ok(t) = edge.describe() else {
            continue;
        };
        let Some(info) = t.edges.first() else {
            continue;
        };
        let seen = EdgeSeen::of(info, &edge, 1);
        let (g, flat, za, zb) = project(to, &seen, true);
        let is_line = matches!(item.geometry, Geometry::Line { .. });
        let seen_as_line = matches!(g, Some(Geometry::Line { .. }));
        let nothing = g.is_none();
        // a line seen end-on, the point it is seen as: picked where its
        // sketch draws it and pierced
        let (g, end_on) = match g {
            Some(g) => (Some(g), false),
            None => (end_on(to, &seen), true),
        };
        if let Some(g) = g {
            found.push(Found {
                off: !flat,
                far: far(za.abs().min(zb.abs())),
                rank: 0,
                object: object.clone(),
                element: ElementName(format!("Geo{i}")),
                geometry: g,
                end_on,
                crosses: !flat && crosses(to, &seen, za, zb),
            });
        }
        // its ends: a curve's of the sketch's shape; a construction one's
        // only where it is seen edge-on, as the line over its extent. Where
        // the shape's edge ends (the kernel's `_elements_of`: the shape's
        // vertices), the end its projection has to the last bit: a
        // projected copy's end and this point are one place, so a snap
        // there takes the sketch's own copy, as on FreeCAD; the sketch's point itself if the edge runs
        // the other way
        let ends = !item.construction || nothing || (!is_line && seen_as_line);
        if ends && !seen.closed {
            for (at, prefix, edge_end) in [(0u8, "Start", seen.start), (1, "End", seen.end)] {
                if let Some(p) = cad_features::placed::sketch_point(s, tag, at) {
                    let d = (0..3).map(|k| (edge_end[k] - p[k]).powi(2)).sum::<f64>();
                    let p = if d.sqrt() < 1e-9 { edge_end } else { p };
                    point(found, format!("{prefix}{i}"), p);
                }
            }
        }
    }
}

/// The sketches before `id` that no feature before it uses (a feature's
/// profile shows only when shown).
fn unused(d: &Doc, id: ObjectId) -> Vec<ObjectId> {
    use cad_model::Data;
    let order = d.model.doc.order();
    let Some(at) = order.iter().position(|o| *o == id) else {
        return vec![];
    };
    let mut used = HashSet::new();
    for o in &order[..at] {
        if let Some(obj) = d.model.doc.get(*o)
            && !obj.data.is_sketch()
        {
            used.extend(obj.data.links());
        }
    }
    order[..at]
        .iter()
        .copied()
        .filter(|o| !used.contains(o) && d.model.doc.get(*o).is_some_and(|x| x.data.is_sketch()))
        .collect()
}

/// The underlay of sketch `id` on `plane`, the other sketches named in
/// `shown` (none: those before it that no feature uses).
pub(crate) fn items(
    d: &Doc,
    id: ObjectId,
    plane: &Plane,
    shown: Option<&[ObjectName]>,
    hidden: &[ObjectName],
    offered: &[(ObjectName, Sketch)],
) -> Vec<UnderlayItem> {
    let to = To::of(plane);
    let order = d.model.doc.order();
    let at = order.iter().position(|o| *o == id).unwrap_or(order.len());
    let sketches: Vec<ObjectId> = match shown {
        None => unused(d, id),
        Some(names) => order[..at]
            .iter()
            .copied()
            .filter(|o| {
                d.model.doc.get(*o).is_some_and(|x| x.data.is_sketch())
                    && names.contains(&d.name_of(*o))
            })
            .collect(),
    };
    let mut found: Vec<Found> = vec![];
    let before: PartBodies<'_> = d.bodies(Upto::Before(id));
    // each body named on the part as the feature that last changed it
    // leaves it: its elements' numbers there start after the bodies before
    // it (one fold per such feature)
    let mut folds: HashMap<ObjectId, PartBodies<'_>> = HashMap::new();
    for body in before.iter() {
        if hidden.contains(&crate::part::body_id_name(&d.model.doc, body.id)) {
            continue;
        }
        let through = folds
            .entry(body.changed_by)
            .or_insert_with(|| d.bodies(Upto::Through(body.changed_by)));
        let offsets = [Kind::Vertex, Kind::Edge, Kind::Face]
            .map(|k| through.index_in_all(body.id, k, 0).unwrap_or(0));
        body_items(&to, body, &d.name_of(body.changed_by), offsets, &mut found);
    }
    for s in sketches {
        if let Some(sketch) = current(d, s) {
            sketch_items(&to, &sketch, &d.name_of(s), &mut found);
        }
    }
    for (name, sketch) in offered {
        sketch_items(&to, sketch, name, &mut found);
    }
    // a line seen end-on after everything else: a vertex at the same place
    // (its end, seen there too) is what a click or a snap takes first, Pierce
    // taking the line
    found.sort_by_key(|f| (f.off, f.end_on, f.far, f.rank));
    // a body's element whose projection is there already comes no more; a
    // sketch's curve always does, and its point unless a point of its own
    // sketch is there (merged with another's, a curve the
    // view draws took no click)
    let mut seen = HashSet::new();
    let mut points = HashSet::new();
    found
        .into_iter()
        .filter(|f| {
            let k = f.key();
            let first = seen.insert(k.clone());
            match (f.rank, &f.geometry) {
                (1, _) => first,
                (_, Geometry::Point { .. }) if !f.end_on => points.insert((f.object.clone(), k)),
                _ => true,
            }
        })
        .map(|f| UnderlayItem {
            source: ElementRef {
                object: f.object,
                element: f.element,
            },
            geometry: f.geometry,
            in_plane: !f.off,
            crosses: f.off && f.crosses,
            space: None,
        })
        .collect()
}

/// The model under a 3D sketch, where it is: nothing is projected or merged, as
/// two edges one behind the other are two things to snap to here, whichever way
/// it is looked at.
fn space_items(
    d: &Doc,
    id: ObjectId,
    shown: Option<&[ObjectName]>,
    hidden: &[ObjectName],
    offered: &[(ObjectName, Sketch)],
) -> Vec<UnderlayItem> {
    use cad_protocol::sketch::SpaceShape;
    let item = |object: &ObjectName, element: ElementName, shape: SpaceShape| UnderlayItem {
        source: ElementRef {
            object: object.clone(),
            element,
        },
        geometry: shape.top(),
        in_plane: false,
        crosses: false,
        space: Some(shape),
    };
    let mut out = vec![];
    let before: PartBodies<'_> = d.bodies(Upto::Before(id));
    let mut folds: HashMap<ObjectId, PartBodies<'_>> = HashMap::new();
    for body in before.iter() {
        if hidden.contains(&crate::part::body_id_name(&d.model.doc, body.id)) {
            continue;
        }
        let through = folds
            .entry(body.changed_by)
            .or_insert_with(|| d.bodies(Upto::Through(body.changed_by)));
        let offset = |k: Kind| through.index_in_all(body.id, k, 0).unwrap_or(0);
        let (vertices, edges) = (offset(Kind::Vertex), offset(Kind::Edge));
        let object = d.name_of(body.changed_by);
        let shape = &body.shape.shape;
        let t = &body.shape.topology;
        let (seam_edges, seam_points) = seams(shape, t);
        for (i, p) in t.vertices.iter().enumerate() {
            let v = i as u32 + 1;
            if !seam_points.contains(&v) {
                let name = ElementName::new(ElementKind::Vertex, vertices + v);
                out.push(item(&object, name, SpaceShape::Point { at: *p }));
            }
        }
        for e in 1..=t.edges.len() as u32 {
            if seam_edges.contains(&e) || t.edges[e as usize - 1].degenerated {
                continue;
            }
            if let Some(curve) = cad_features::placed::space_of_edge(shape, e) {
                out.push(item(
                    &object,
                    ElementName::new(ElementKind::Edge, edges + e),
                    curve,
                ));
            }
        }
    }
    let order = d.model.doc.order();
    let at = order.iter().position(|o| *o == id).unwrap_or(order.len());
    let sketches: Vec<ObjectId> = match shown {
        None => unused(d, id),
        Some(names) => order[..at]
            .iter()
            .copied()
            .filter(|o| {
                d.model.doc.get(*o).is_some_and(|x| x.data.is_sketch())
                    && names.contains(&d.name_of(*o))
            })
            .collect(),
    };
    let own = sketches
        .into_iter()
        .filter_map(|o| Some((d.name_of(o), current(d, o)?)));
    for (object, s) in own.chain(offered.iter().cloned()) {
        let skip = internal(&s);
        for (i, g) in s.state.geometry.iter().enumerate() {
            if skip.contains(&(i as i32)) {
                continue;
            }
            let tag = s.tags.get(i).copied().unwrap_or(0);
            if !matches!(g.geometry, Geometry::Point { .. })
                && let Some(curve) = cad_features::placed::space_of_curve(&s, i)
            {
                out.push(item(&object, ElementName(format!("Geo{i}")), curve));
            }
            let is_point = matches!(g.geometry, Geometry::Point { .. });
            for (at, prefix) in [(0u8, "Start"), (1, "End")] {
                if is_point && at == 1 {
                    continue;
                }
                if let Some(p) = cad_features::placed::sketch_point(&s, tag, at) {
                    out.push(item(
                        &object,
                        ElementName(format!("{prefix}{i}")),
                        SpaceShape::Point { at: p },
                    ));
                }
            }
        }
    }
    out
}

/// `sketch.underlay`.
pub fn underlay(e: &mut Engine, p: ps::UnderlayParams) -> Answer {
    let d = e.doc(p.doc)?;
    let id = d.object_id(&p.sketch)?;
    let Some(s) = current(d, id) else {
        return Err(crate::refuse(words::sketch_is_not_a_sketch(
            p.sketch.as_str(),
        )));
    };
    let offered = crate::interface::sketches(&p.offered);
    if s.state.space.is_some() {
        return plain(ps::UnderlayResult {
            items: space_items(d, id, p.sketches.as_deref(), &p.hidden, &offered),
        });
    }
    plain(ps::UnderlayResult {
        items: items(d, id, &s.plane, p.sketches.as_deref(), &p.hidden, &offered),
    })
}
