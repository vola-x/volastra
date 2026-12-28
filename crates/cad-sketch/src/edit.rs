//! The geometry of the sketch's editing tools: where curves cross, what Trim takes away, how far
//! Extend reaches, a fillet's or chamfer's corner, offsets, mirror images
//! and moves, turns and scalings. The tools preview with it, and the mock
//! kernel trims, extends and fillets with it, so both agree with what the
//! tools show; FreeCAD does its own (`sketch.trim`, `extend`, `fillet`).
//!
//! Every curve is cut here and every curve cuts: lines, arcs and circles
//! exactly, ellipses and their pieces and splines where they change side of a
//! line's or circle's carrier or cross another's polyline, refined. What a
//! curve keeps for itself (a control point's circle, a leg of its polygon, an
//! ellipse's axis) neither cuts nor is cut.

use crate::ellipse::Frame;
use crate::geometry as g;
use crate::model::SketchModel;
use crate::spline::Nurbs;
use cad_protocol::sketch::{GeoId, GeoRef, Geometry, Point2, PointPos};
use std::f64::consts::{PI, TAU};

const EPS: f64 = 1e-9;

fn wrap(a: f64) -> f64 {
    a.rem_euclid(TAU)
}

/// A curve's parameter at a point on it: a line's 0..1 from its start, an
/// arc's angle from its start (0..sweep), a circle's angle (0..2π).
pub fn param(geometry: &Geometry, p: Point2) -> Option<f64> {
    match geometry {
        Geometry::Ellipse { .. } => {
            let (f, _, _) = Frame::of(geometry)?;
            Some(wrap(f.closest(p)))
        }
        Geometry::EllipticalArc { .. } => {
            let (f, t0, _) = Frame::of(geometry)?;
            Some(wrap(f.closest(p) - t0))
        }
        Geometry::BSpline { .. } => {
            let n = Nurbs::of(geometry)?;
            Some(n.closest(p).0 - n.domain().0)
        }
        Geometry::Line { start, end } => {
            let d = g::sub(*end, *start);
            let l2 = g::dot(d, d);
            (l2 > EPS).then(|| g::dot(g::sub(p, *start), d) / l2)
        }
        Geometry::Arc {
            center,
            start_angle,
            ..
        } => Some(wrap(g::angle(*center, p) - start_angle)),
        Geometry::Circle { center, .. } => Some(wrap(g::angle(*center, p))),
        _ => None,
    }
}

/// The point at a parameter ([`param`]).
pub fn point_at(geometry: &Geometry, t: f64) -> Option<Point2> {
    match geometry {
        Geometry::Ellipse { .. } => Some(Frame::of(geometry)?.0.point(t)),
        Geometry::EllipticalArc { .. } => {
            let (f, t0, _) = Frame::of(geometry)?;
            Some(f.point(t0 + t))
        }
        Geometry::BSpline { .. } => {
            let n = Nurbs::of(geometry)?;
            Some(n.point(n.domain().0 + t))
        }
        Geometry::Line { start, end } => Some(g::add(*start, g::scale(g::sub(*end, *start), t))),
        Geometry::Arc {
            center,
            radius,
            start_angle,
            ..
        } => {
            let a = start_angle + t;
            Some(g::add(*center, [radius * a.cos(), radius * a.sin()]))
        }
        Geometry::Circle { center, radius } => {
            Some(g::add(*center, [radius * t.cos(), radius * t.sin()]))
        }
        _ => None,
    }
}

/// How far a curve runs in parameter: 1 for a line, the sweep for an arc,
/// a whole turn for a circle.
pub fn span(geometry: &Geometry) -> f64 {
    match geometry {
        Geometry::Line { .. } => 1.0,
        Geometry::Arc {
            start_angle,
            end_angle,
            ..
        } => end_angle - start_angle,
        Geometry::EllipticalArc { .. } => Frame::of(geometry).map_or(TAU, |(_, t0, t1)| t1 - t0),
        Geometry::BSpline { .. } => Nurbs::of(geometry).map_or(TAU, |n| {
            let (a, b) = n.domain();
            b - a
        }),
        _ => TAU,
    }
}

/// A curve's point and its way at a parameter ([`param`]).
pub fn frame_at(geometry: &Geometry, t: f64) -> Option<(Point2, Point2)> {
    match geometry {
        Geometry::Line { start, end } => Some((point_at(geometry, t)?, g::sub(*end, *start))),
        Geometry::Arc {
            center,
            radius,
            start_angle,
            ..
        } => {
            let a = start_angle + t;
            Some((
                g::add(*center, [radius * a.cos(), radius * a.sin()]),
                [-radius * a.sin(), radius * a.cos()],
            ))
        }
        Geometry::Circle { center, radius } => Some((
            g::add(*center, [radius * t.cos(), radius * t.sin()]),
            [-radius * t.sin(), radius * t.cos()],
        )),
        Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. } => {
            let (f, t0, _) = Frame::of(geometry)?;
            let u = t0 + t;
            Some((f.point(u), f.tangent(u)))
        }
        Geometry::BSpline { .. } => {
            let n = Nurbs::of(geometry)?;
            let d = n.derivatives(n.domain().0 + t);
            Some((d[0], d[1]))
        }
        Geometry::Point { .. } => None,
    }
}

/// A curve with two ends of its own that tools can move: a line, an arc, a
/// piece of an ellipse, an open spline.
pub fn has_ends(geometry: &Geometry) -> bool {
    match geometry {
        Geometry::Line { .. } | Geometry::Arc { .. } | Geometry::EllipticalArc { .. } => true,
        Geometry::BSpline { periodic, .. } => !*periodic,
        _ => false,
    }
}

/// Whether a curve's own two ends lie in one place (a spline drawn closed).
fn closes_on_itself(geometry: &Geometry) -> bool {
    matches!(geometry, Geometry::BSpline { .. })
        && g::point_of(geometry, PointPos::Start)
            .zip(g::point_of(geometry, PointPos::End))
            .is_some_and(|(a, b)| g::distance(a, b) < 1e-6)
}

/// An arc's angles with its end `pos` moved to angle `a`, the other end where
/// it is and the sweep counter-clockwise, up to a whole turn.
fn moved_angles(start: f64, end: f64, pos: PointPos, a: f64) -> (f64, f64) {
    let round = |d: f64| if d < 1e-12 { TAU } else { d };
    if pos == PointPos::Start {
        (end - round(wrap(end - a)), end)
    } else {
        (start, start + round(wrap(a - start)))
    }
}

/// `curve` with its end `pos` moved to `to`, which lies on it or on its way
/// on: a line's or an arc's as ever, a piece of an ellipse's round its ellipse,
/// a spline's cut there or carried on (its last span's polynomial, exactly).
pub fn with_end_at(curve: &Geometry, pos: PointPos, to: Point2) -> Option<Geometry> {
    match curve {
        Geometry::Line { start, end } => Some(match pos {
            PointPos::Start => Geometry::Line {
                start: to,
                end: *end,
            },
            _ => Geometry::Line {
                start: *start,
                end: to,
            },
        }),
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            let a = g::angle(*center, to);
            let (s, e) = moved_angles(*start_angle, *end_angle, pos, a);
            Some(Geometry::Arc {
                center: *center,
                radius: *radius,
                start_angle: s,
                end_angle: e,
            })
        }
        Geometry::EllipticalArc {
            center,
            major_radius,
            minor_radius,
            angle,
            ..
        } => {
            let (f, t0, t1) = Frame::of(curve)?;
            let (s, e) = moved_angles(t0, t1, pos, f.closest(to));
            Some(Geometry::EllipticalArc {
                center: *center,
                major_radius: *major_radius,
                minor_radius: *minor_radius,
                angle: *angle,
                start_angle: s,
                end_angle: e,
            })
        }
        Geometry::BSpline { .. } => {
            let n = Nurbs::of(curve)?;
            let (a, b) = n.domain();
            let at_end = pos != PointPos::Start;
            let (u, d) = n.closest(to);
            let cut = |u: f64| -> Option<Geometry> {
                let (first, second) = n.split(u)?;
                Some(if at_end { first } else { second }.geometry())
            };
            if d < 1e-4 && u > a + 1e-9 && u < b - 1e-9 {
                return cut(u);
            }
            // on past that end, as far as it goes to reach `to`; a place that
            // is on it after all is cut there
            let long = carried(&n, at_end)?;
            let (u, _) = long.closest(to);
            if u > a + 1e-9 && u < b - 1e-9 {
                return cut(u);
            }
            let made = if at_end {
                n.carried_past_end(u)?
            } else {
                n.carried_past_start(u)?
            };
            Some(made.geometry())
        }
        _ => None,
    }
}

/// How far on past an end a spline may be carried, in lengths of itself.
/// A polynomial carried on far enough goes where it will, so never further
/// than its own run of parameter again.
const CARRIED: f64 = 2.0;

/// How far in parameter a spline may be carried past an end.
fn reach_past(n: &Nurbs, at_end: bool) -> f64 {
    let (a, b) = n.domain();
    let length: f64 = crate::spline::points(&n.geometry())
        .windows(2)
        .map(|w| g::distance(w[0], w[1]))
        .sum();
    let d = n.derivatives(if at_end { b } else { a })[1];
    let speed = g::length(d).max(1e-9);
    (CARRIED * length / speed).min(b - a)
}

/// A spline carried on past one end as far as [`CARRIED`] takes it, to find
/// where it goes.
fn carried(n: &Nurbs, at_end: bool) -> Option<Nurbs> {
    let (a, b) = n.domain();
    let by = reach_past(n, at_end);
    if at_end {
        n.carried_past_end(b + by)
    } else {
        n.carried_past_start(a - by)
    }
}

/// A curve carried on past its end `pos` as far as it may be, the same curve
/// where it was: a piece of an ellipse round to where it would meet itself, a
/// spline as its last span goes on.
pub fn carried_on(curve: &Geometry, pos: PointPos) -> Option<Geometry> {
    let at_end = pos != PointPos::Start;
    match curve {
        Geometry::EllipticalArc {
            center,
            major_radius,
            minor_radius,
            angle,
            ..
        } => {
            let (_, t0, t1) = Frame::of(curve)?;
            let room = TAU - (t1 - t0) - 1e-6;
            let (s, e) = if at_end {
                (t0, t1 + room)
            } else {
                (t0 - room, t1)
            };
            Some(Geometry::EllipticalArc {
                center: *center,
                major_radius: *major_radius,
                minor_radius: *minor_radius,
                angle: *angle,
                start_angle: s,
                end_angle: e,
            })
        }
        Geometry::BSpline {
            periodic: false, ..
        } => Some(carried(&Nurbs::of(curve)?, at_end)?.geometry()),
        _ => None,
    }
}

/// Where `curve` carried on past its end `pos` comes nearest `p`, past that
/// end, and the piece it adds to get there.
pub fn on_past_end(curve: &Geometry, pos: PointPos, p: Point2) -> Option<(Point2, Geometry)> {
    let long = carried_on(curve, pos)?;
    let here = param(&long, g::point_of(curve, pos)?)?;
    let t = param(&long, p)?;
    let to = point_at(&long, t)?;
    let added = if pos == PointPos::Start {
        (t < here - 1e-6).then(|| piece(&long, t, here))
    } else {
        (t > here + 1e-6).then(|| piece(&long, here, t))
    };
    Some((to, added.flatten()?))
}

/// A curve as far as it goes: a piece of an ellipse its whole ellipse, a
/// spline carried on past both ends; a line and an arc are taken on their
/// carriers by the sums that use them.
fn carrier_of(geometry: &Geometry) -> Option<Geometry> {
    match geometry {
        Geometry::EllipticalArc {
            center,
            major_radius,
            minor_radius,
            angle,
            ..
        } => Some(Geometry::Ellipse {
            center: *center,
            major_radius: *major_radius,
            minor_radius: *minor_radius,
            angle: *angle,
        }),
        Geometry::BSpline { .. } => {
            let n = Nurbs::of(geometry)?;
            let (a, _) = n.domain();
            let by = reach_past(&n, false);
            Some(carried(&n, true)?.carried_past_start(a - by)?.geometry())
        }
        other => Some(other.clone()),
    }
}

/// Where two curves meet carried on as far as they go.
pub(crate) fn meeting_points(a: &Geometry, b: &Geometry) -> Vec<Point2> {
    match (exact(a), exact(b)) {
        (true, true) => carrier_crossings(a, b),
        (true, false) => carrier_of(b).map_or(vec![], |c| along(&c, a)),
        (false, true) => carrier_of(a).map_or(vec![], |c| along(&c, b)),
        (false, false) => {
            // where they cross as they are; only then carried on
            let there = crossings(a, b);
            if !there.is_empty() {
                return there;
            }
            let (Some(ca), Some(cb)) = (carrier_of(a), carrier_of(b)) else {
                return vec![];
            };
            let mut out: Vec<Point2> = vec![];
            for x in segments(&ca) {
                for y in segments(&cb) {
                    for p in crossings(&x, &y) {
                        let p = refine_crossing(&ca, &cb, p).unwrap_or(p);
                        if !out.iter().any(|q| g::distance(*q, p) < 1e-6) {
                            out.push(p);
                        }
                    }
                }
            }
            out
        }
    }
}

/// Newton's method on where two curves cross, from a place near it.
fn refine_crossing(a: &Geometry, b: &Geometry, near: Point2) -> Option<Point2> {
    let (mut s, mut t) = (param(a, near)?, param(b, near)?);
    for _ in 0..12 {
        let ((p, u), (q, v)) = (frame_at(a, s)?, frame_at(b, t)?);
        let r = g::sub(p, q);
        if g::length(r) < 1e-11 {
            break;
        }
        let det = g::cross(v, u);
        if det.abs() < 1e-12 {
            return None;
        }
        s += g::cross(r, v) / det;
        t += g::cross(r, u) / det;
    }
    let p = frame_at(a, s)?.0;
    (g::distance(p, near) < 1.0).then_some(p)
}

/// Whether a point found on a curve's carrier (the infinite line, the full
/// circle) lies on the curve itself.
fn within(geometry: &Geometry, p: Point2) -> bool {
    match (geometry, param(geometry, p)) {
        (Geometry::Line { .. }, Some(t)) => (-1e-7..=1.0 + 1e-7).contains(&t),
        (Geometry::Arc { .. }, Some(t)) => {
            let s = span(geometry);
            t <= s + 1e-7 || t >= TAU - 1e-7
        }
        (Geometry::Circle { .. }, Some(_)) => true,
        _ => false,
    }
}

/// The carrier's points both curves' carriers share (lines infinite,
/// arcs as their circles).
pub(crate) fn carrier_crossings(a: &Geometry, b: &Geometry) -> Vec<Point2> {
    let round = |x: &Geometry| match x {
        Geometry::Circle { center, radius } | Geometry::Arc { center, radius, .. } => {
            Some((*center, *radius))
        }
        _ => None,
    };
    let straight = |x: &Geometry| match x {
        Geometry::Line { start, end } => Some((*start, *end)),
        _ => None,
    };
    match (straight(a), straight(b), round(a), round(b)) {
        (Some((a1, a2)), Some((b1, b2)), _, _) => {
            g::intersect_lines(a1, a2, b1, b2).into_iter().collect()
        }
        (Some((s, e)), _, _, Some((c, r))) | (_, Some((s, e)), Some((c, r)), _) => {
            line_circle(s, e, c, r)
        }
        (_, _, Some((c1, r1)), Some((c2, r2))) => circle_circle(c1, r1, c2, r2),
        _ => vec![],
    }
}

fn line_circle(s: Point2, e: Point2, c: Point2, r: f64) -> Vec<Point2> {
    let Some(d) = g::normalize(g::sub(e, s)) else {
        return vec![];
    };
    let foot = g::project_on_line(c, s, e);
    let h2 = r * r - g::distance(foot, c).powi(2);
    if h2 < -1e-9 {
        return vec![];
    }
    let h = h2.max(0.0).sqrt();
    if h < 1e-9 {
        return vec![foot];
    }
    vec![g::sub(foot, g::scale(d, h)), g::add(foot, g::scale(d, h))]
}

fn circle_circle(c1: Point2, r1: f64, c2: Point2, r2: f64) -> Vec<Point2> {
    let d = g::distance(c1, c2);
    if d < EPS || d > r1 + r2 + 1e-9 || d < (r1 - r2).abs() - 1e-9 {
        return vec![];
    }
    let a = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
    let h = (r1 * r1 - a * a).max(0.0).sqrt();
    let u = g::scale(g::sub(c2, c1), 1.0 / d);
    let m = g::add(c1, g::scale(u, a));
    if h < 1e-9 {
        return vec![m];
    }
    let n = g::perp(u);
    vec![g::add(m, g::scale(n, h)), g::sub(m, g::scale(n, h))]
}

/// Where two curves cross (or touch). Lines, arcs and circles exactly; an
/// ellipse or a spline where it changes side of a line's or circle's
/// carrier, found along it and refined (a touch that does not cross is
/// missed), or, against another such, where their polylines cross.
pub fn crossings(a: &Geometry, b: &Geometry) -> Vec<Point2> {
    if !bounds_meet(a, b) {
        return vec![];
    }
    let found = match (exact(a), exact(b)) {
        (true, true) => carrier_crossings(a, b),
        (true, false) => along(b, a),
        (false, true) => along(a, b),
        (false, false) => segments(a)
            .iter()
            .flat_map(|x| segments(b).into_iter().flat_map(|y| crossings(x, &y)))
            .map(|p| refine_crossing(a, b, p).unwrap_or(p))
            .collect(),
    };
    let on = |x: &Geometry, p: Point2| !exact(x) || within(x, p);
    let mut out: Vec<Point2> = vec![];
    for p in found {
        if on(a, p) && on(b, p) && !out.iter().any(|q| g::distance(*q, p) < 1e-9) {
            out.push(p);
        }
    }
    out
}

/// A line, arc or circle: what the crossing maths takes exactly.
fn exact(geometry: &Geometry) -> bool {
    matches!(
        geometry,
        Geometry::Line { .. } | Geometry::Arc { .. } | Geometry::Circle { .. }
    )
}

/// A box a curve lies in (a spline in its poles', an ellipse in its major
/// circle's): curves whose boxes do not meet cannot cross.
pub(crate) fn bounds(geometry: &Geometry) -> Option<[Point2; 2]> {
    let round = |c: Point2, r: f64| Some([g::sub(c, [r, r]), g::add(c, [r, r])]);
    match geometry {
        Geometry::Point { at } => Some([*at, *at]),
        Geometry::Line { start, end } => g::bounds_of(&[*start, *end]),
        Geometry::Arc { center, radius, .. } | Geometry::Circle { center, radius } => {
            round(*center, *radius)
        }
        Geometry::Ellipse {
            center,
            major_radius,
            ..
        }
        | Geometry::EllipticalArc {
            center,
            major_radius,
            ..
        } => round(*center, *major_radius),
        Geometry::BSpline { poles, .. } => g::bounds_of(poles),
    }
}

fn bounds_meet(a: &Geometry, b: &Geometry) -> bool {
    let (Some([a0, a1]), Some([b0, b1])) = (bounds(a), bounds(b)) else {
        return false;
    };
    let gap = 1e-7;
    (0..2).all(|i| a0[i] <= b1[i] + gap && b0[i] <= a1[i] + gap)
}

/// A line's or circle's carrier as a signed distance: zero on it, its
/// sign the side.
fn side(carrier: &Geometry) -> Option<Box<dyn Fn(Point2) -> f64>> {
    match *carrier {
        Geometry::Line { start, end } => {
            let d = g::normalize(g::sub(end, start))?;
            Some(Box::new(move |p| g::cross(d, g::sub(p, start))))
        }
        Geometry::Arc { center, radius, .. } | Geometry::Circle { center, radius } => {
            Some(Box::new(move |p| g::distance(p, center) - radius))
        }
        _ => None,
    }
}

/// An ellipse, a piece of one or a spline as its point at its own
/// parameter, the parameter's range, and how many samples to look along
/// it for a change of side: fine enough that a crossing shows as one.
type Trace = (Box<dyn Fn(f64) -> Point2>, f64, f64, usize);

fn trace(curve: &Geometry) -> Option<Trace> {
    match curve {
        Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. } => {
            let (frame, t0, t1) = crate::ellipse::Frame::of(curve)?;
            let n = ((t1 - t0) / TAU * 256.0).ceil() as usize;
            Some((Box::new(move |t| frame.point(t)), t0, t1, n.max(8)))
        }
        Geometry::BSpline { .. } => {
            let nurbs = crate::spline::Nurbs::of(curve)?;
            let (u0, u1) = nurbs.domain();
            let spans = nurbs.knots().windows(2).filter(|k| k[1] > k[0]).count();
            Some((Box::new(move |u| nurbs.point(u)), u0, u1, spans.max(1) * 64))
        }
        _ => None,
    }
}

/// A curve as the lines between the points it is drawn by.
fn segments(curve: &Geometry) -> Vec<Geometry> {
    let points = match curve {
        Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. } => {
            crate::ellipse::points(curve, TAU / 256.0)
        }
        Geometry::BSpline { .. } => crate::spline::points(curve),
        _ => vec![],
    };
    points
        .windows(2)
        .filter(|w| g::distance(w[0], w[1]) > EPS)
        .map(|w| Geometry::Line {
            start: w[0],
            end: w[1],
        })
        .collect()
}

/// Where `curve` (an ellipse or a spline) crosses `carrier`'s line or
/// circle: each change of side between its samples, refined by halving.
/// One it cannot evaluate (a periodic spline) goes by its polyline.
fn along(curve: &Geometry, carrier: &Geometry) -> Vec<Point2> {
    let Some(f) = side(carrier) else {
        return vec![];
    };
    let Some((at, t0, t1, n)) = trace(curve) else {
        return segments(curve)
            .iter()
            .flat_map(|s| crossings(s, carrier))
            .collect();
    };
    let mut out = vec![];
    let mut last: Option<(f64, f64)> = None;
    for i in 0..=n {
        let t = t0 + (t1 - t0) * i as f64 / n as f64;
        let v = f(at(t));
        if v == 0.0 {
            out.push(at(t));
        } else if let Some((s, w)) = last
            && w != 0.0
            && (w < 0.0) != (v < 0.0)
        {
            let (mut lo, mut hi, mut f_lo) = (s, t, w);
            for _ in 0..60 {
                let mid = 0.5 * (lo + hi);
                let f_mid = f(at(mid));
                if (f_mid < 0.0) == (f_lo < 0.0) {
                    (lo, f_lo) = (mid, f_mid);
                } else {
                    hi = mid;
                }
            }
            out.push(at(0.5 * (lo + hi)));
        }
        last = Some((t, v));
    }
    out
}

/// The curves of a sketch that cut others: every curve of its own and the
/// external ones, with their ids; not what a curve keeps for itself (a control
/// point's circle, a leg of its polygon, an ellipse's axes), which draw as
/// handles and are in no one's way (a curve by control points would be cut by
/// its own).
fn cutters(model: &SketchModel) -> Vec<(GeoId, Geometry)> {
    let parts = model.curve_parts();
    model
        .state
        .geometry
        .iter()
        .filter(|item| !parts.contains(&item.id))
        .chain(model.state.external.iter())
        .filter(|item| !matches!(item.geometry, Geometry::Point { .. }))
        .map(|item| (item.id, item.geometry.clone()))
        .collect()
}

/// What Trim does to a curve clicked at a point.
#[derive(Clone, Debug, PartialEq)]
pub enum TrimPlan {
    /// Nothing crosses it: it goes.
    Delete,
    /// The piece at one end goes: that end (`end`) moves to `to`, where
    /// `by` crosses it.
    Shorten {
        end: PointPos,
        to: Point2,
        by: GeoId,
    },
    /// A piece in the middle goes: the curve ends at `first` (crossed by
    /// `first_by`); a new piece runs from `second` (crossed by
    /// `second_by`) to its old end.
    Split {
        first: Point2,
        first_by: GeoId,
        second: Point2,
        second_by: GeoId,
    },
    /// A circle or an ellipse loses the piece between two crossings: it
    /// becomes the arc counter-clockwise from `from` to `to` (radians, an
    /// ellipse's its own parameter), cut by `by`.
    Open {
        from: f64,
        to: f64,
        by: (GeoId, GeoId),
    },
    /// A spline closed on itself loses the piece across where it closes:
    /// each end moves, its start to `start` and its end to `end`.
    Seam {
        start: Point2,
        start_by: GeoId,
        end: Point2,
        end_by: GeoId,
    },
}

/// A trim: which curve, what happens to it, and the piece that goes
/// (to show before the click).
#[derive(Clone, Debug, PartialEq)]
pub struct Trim {
    pub geo: GeoId,
    pub plan: TrimPlan,
    pub removed: Geometry,
    /// The other side of what goes across where a closed spline closes.
    pub removed_too: Option<Geometry>,
}

/// The piece of a curve between two parameters, as geometry.
fn piece(geometry: &Geometry, t0: f64, t1: f64) -> Option<Geometry> {
    Some(match geometry {
        Geometry::Line { .. } => Geometry::Line {
            start: point_at(geometry, t0)?,
            end: point_at(geometry, t1)?,
        },
        Geometry::Arc {
            center,
            radius,
            start_angle,
            ..
        } => Geometry::Arc {
            center: *center,
            radius: *radius,
            start_angle: start_angle + t0,
            end_angle: start_angle + t1,
        },
        Geometry::Circle { center, radius } => Geometry::Arc {
            center: *center,
            radius: *radius,
            start_angle: t0,
            end_angle: if t1 > t0 { t1 } else { t1 + TAU },
        },
        Geometry::Ellipse {
            center,
            major_radius,
            minor_radius,
            angle,
        } => Geometry::EllipticalArc {
            center: *center,
            major_radius: *major_radius,
            minor_radius: *minor_radius,
            angle: *angle,
            start_angle: t0,
            end_angle: if t1 > t0 { t1 } else { t1 + TAU },
        },
        Geometry::EllipticalArc {
            center,
            major_radius,
            minor_radius,
            angle,
            ..
        } => {
            let (_, s, _) = Frame::of(geometry)?;
            Geometry::EllipticalArc {
                center: *center,
                major_radius: *major_radius,
                minor_radius: *minor_radius,
                angle: *angle,
                start_angle: s + t0,
                end_angle: s + t1,
            }
        }
        Geometry::BSpline { .. } => {
            let n = Nurbs::of(geometry)?;
            let a = n.domain().0;
            n.between(a + t0, a + t1)?.geometry()
        }
        Geometry::Point { .. } => return None,
    })
}

/// A cut along a curve: its parameter there, the point, and the curve
/// that cuts it.
pub type Cut = (f64, Point2, GeoId);

/// Where the other curves cut curve `geo`, in the order of its parameter
/// ([`param`]), each with what cuts it there: not at its ends (a crossing
/// there cuts nothing off). Any curve but a point or a periodic spline.
pub fn cuts_along(model: &SketchModel, geo: GeoId) -> Option<(Geometry, Vec<Cut>)> {
    let me = model.geometry(geo)?.geometry.clone();
    if matches!(me, Geometry::Point { .. })
        || matches!(me, Geometry::BSpline { periodic: true, .. })
    {
        return None;
    }
    let mut cuts: Vec<Cut> = vec![];
    for (other, curve) in cutters(model) {
        if other == geo {
            continue;
        }
        for p in crossings(&me, &curve) {
            if let Some(t) = param(&me, p) {
                cuts.push((t, p, other));
            }
        }
    }
    let span = span(&me);
    let ends_eps = 1e-7;
    cuts.retain(|(t, ..)| match me {
        Geometry::Circle { .. } | Geometry::Ellipse { .. } => true,
        _ => *t > ends_eps && *t < span - ends_eps,
    });
    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
    cuts.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-7);
    Some((me, cuts))
}

/// What Trim does to curve `geo` clicked at `at`: the piece between the
/// crossings round the click goes (trim to closest).
pub fn trim_at(model: &SketchModel, geo: GeoId, at: Point2) -> Option<Trim> {
    let (me, cuts) = cuts_along(model, geo)?;
    let span = span(&me);
    let t = param(&me, at)?;
    if matches!(me, Geometry::Circle { .. } | Geometry::Ellipse { .. }) {
        if cuts.len() < 2 {
            return Some(Trim {
                geo,
                plan: TrimPlan::Delete,
                removed: me,
                removed_too: None,
            });
        }
        // the crossings either side of the click, going round
        let after = cuts.iter().find(|c| c.0 > t).unwrap_or(&cuts[0]);
        let before = cuts
            .iter()
            .rev()
            .find(|c| c.0 < t)
            .unwrap_or(&cuts[cuts.len() - 1]);
        return Some(Trim {
            geo,
            plan: TrimPlan::Open {
                from: after.0,
                to: if before.0 > after.0 {
                    before.0
                } else {
                    before.0 + TAU
                },
                by: (after.2, before.2),
            },
            removed: piece(&me, before.0, after.0)?,
            removed_too: None,
        });
    }
    // not `clamp`, which panics on a NaN span from a curve with no length
    let t = t.max(0.0).min(span);
    let lo = cuts.iter().rev().find(|c| c.0 < t);
    let hi = cuts.iter().find(|c| c.0 > t);
    // closed on itself, what goes runs on across where it closes
    if closes_on_itself(&me) {
        if cuts.len() < 2 {
            return Some(Trim {
                geo,
                plan: TrimPlan::Delete,
                removed: me,
                removed_too: None,
            });
        }
        let (first, last) = (&cuts[0], &cuts[cuts.len() - 1]);
        if lo.is_none() || hi.is_none() {
            return Some(Trim {
                geo,
                plan: TrimPlan::Seam {
                    start: first.1,
                    start_by: first.2,
                    end: last.1,
                    end_by: last.2,
                },
                removed: piece(&me, 0.0, first.0)?,
                removed_too: piece(&me, last.0, span),
            });
        }
    }
    let (plan, t0, t1) = match (lo, hi) {
        (None, None) => (TrimPlan::Delete, 0.0, span),
        (None, Some(h)) => (
            TrimPlan::Shorten {
                end: PointPos::Start,
                to: h.1,
                by: h.2,
            },
            0.0,
            h.0,
        ),
        (Some(l), None) => (
            TrimPlan::Shorten {
                end: PointPos::End,
                to: l.1,
                by: l.2,
            },
            l.0,
            span,
        ),
        (Some(l), Some(h)) => (
            TrimPlan::Split {
                first: l.1,
                first_by: l.2,
                second: h.1,
                second_by: h.2,
            },
            l.0,
            h.0,
        ),
    };
    Some(Trim {
        geo,
        plan,
        removed: piece(&me, t0, t1)?,
        removed_too: None,
    })
}

/// The curves crossed going from `a` to `b` (a power trim's stroke), each
/// once, with where.
pub fn stroke_crossings(model: &SketchModel, a: Point2, b: Point2) -> Vec<(GeoId, Point2)> {
    if g::distance(a, b) < EPS {
        return vec![];
    }
    let path = Geometry::Line { start: a, end: b };
    let mut out: Vec<(GeoId, Point2)> = vec![];
    for item in &model.state.geometry {
        if model.is_curve_part(item.id) {
            continue;
        }
        if let Some(p) = crossings(&path, &item.geometry).first()
            && !out.iter().any(|(geo, _)| *geo == item.id)
        {
            out.push((item.id, *p));
        }
    }
    out
}

/// An extension: which end of which curve reaches where, and the piece it
/// adds (to show).
#[derive(Clone, Debug, PartialEq)]
pub struct Extension {
    pub geo: GeoId,
    pub pos: PointPos,
    pub to: Point2,
    pub added: Geometry,
}

/// Extend (Extend Entities): the end of `geo` nearer `near`
/// carried on to the first curve it meets.
pub fn extend_near(model: &SketchModel, geo: GeoId, near: Point2) -> Option<Extension> {
    let me = model.geometry(geo)?.geometry.clone();
    let others: Vec<Geometry> = cutters(model)
        .into_iter()
        .filter(|(id, _)| *id != geo)
        .map(|(_, c)| c)
        .collect();
    match me {
        Geometry::Line { start, end } => {
            let (pos, from, dir) = if g::distance(near, start) < g::distance(near, end) {
                (PointPos::Start, start, g::normalize(g::sub(start, end))?)
            } else {
                (PointPos::End, end, g::normalize(g::sub(end, start))?)
            };
            let far = g::add(from, g::scale(dir, 1e6));
            let ray = Geometry::Line {
                start: from,
                end: far,
            };
            let to = others
                .iter()
                .flat_map(|o| crossings(&ray, o))
                .filter(|p| g::distance(*p, from) > 1e-6)
                .min_by(|a, b| g::distance(*a, from).total_cmp(&g::distance(*b, from)))?;
            Some(Extension {
                geo,
                pos,
                to,
                added: Geometry::Line {
                    start: from,
                    end: to,
                },
            })
        }
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            let (ps, pe) = (point_at(&me, 0.0)?, point_at(&me, end_angle - start_angle)?);
            let at_end = g::distance(near, pe) <= g::distance(near, ps);
            let circle = Geometry::Circle { center, radius };
            // the first crossing beyond that end, going on round
            let beyond = |p: Point2| {
                let a = g::angle(center, p);
                if at_end {
                    wrap(a - end_angle)
                } else {
                    wrap(start_angle - a)
                }
            };
            let to = others
                .iter()
                .flat_map(|o| crossings(&circle, o))
                .filter(|p| {
                    let b = beyond(*p);
                    b > 1e-6 && b < TAU - (end_angle - start_angle) - 1e-6
                })
                .min_by(|a, b| beyond(*a).total_cmp(&beyond(*b)))?;
            let gone = beyond(to);
            let added = if at_end {
                Geometry::Arc {
                    center,
                    radius,
                    start_angle: end_angle,
                    end_angle: end_angle + gone,
                }
            } else {
                Geometry::Arc {
                    center,
                    radius,
                    start_angle: start_angle - gone,
                    end_angle: start_angle,
                }
            };
            Some(Extension {
                geo,
                pos: if at_end {
                    PointPos::End
                } else {
                    PointPos::Start
                },
                to,
                added,
            })
        }
        Geometry::EllipticalArc { .. } => {
            let (f, t0, t1) = Frame::of(&me)?;
            let (ps, pe) = (f.point(t0), f.point(t1));
            let at_end = g::distance(near, pe) <= g::distance(near, ps);
            let whole = carrier_of(&me)?;
            let beyond = |p: Point2| {
                let a = f.closest(p);
                if at_end { wrap(a - t1) } else { wrap(t0 - a) }
            };
            let to = others
                .iter()
                .flat_map(|o| crossings(&whole, o))
                .filter(|p| {
                    let b = beyond(*p);
                    b > 1e-6 && b < TAU - (t1 - t0) - 1e-6
                })
                .min_by(|a, b| beyond(*a).total_cmp(&beyond(*b)))?;
            let gone = beyond(to);
            let added = if at_end {
                piece(&whole, t1, t1 + gone)?
            } else {
                piece(&whole, t0 - gone, t0)?
            };
            Some(Extension {
                geo,
                pos: if at_end {
                    PointPos::End
                } else {
                    PointPos::Start
                },
                to,
                added,
            })
        }
        Geometry::BSpline {
            periodic: false, ..
        } => {
            let n = Nurbs::of(&me)?;
            let (a, b) = n.domain();
            let (ps, pe) = (n.point(a), n.point(b));
            let at_end = g::distance(near, pe) <= g::distance(near, ps);
            let long = carried(&n, at_end)?;
            let long_g = long.geometry();
            // the first it meets on past that end
            let past = |p: Point2| -> f64 {
                let u = long.closest(p).0;
                if at_end { u - b } else { a - u }
            };
            let to = others
                .iter()
                .flat_map(|o| crossings(&long_g, o))
                .filter(|p| past(*p) > 1e-6)
                .min_by(|x, y| past(*x).total_cmp(&past(*y)))?;
            let u = long.closest(to).0;
            let added = if at_end {
                long.between(b, u)?
            } else {
                long.between(u, a)?
            };
            Some(Extension {
                geo,
                pos: if at_end {
                    PointPos::End
                } else {
                    PointPos::Start
                },
                to,
                added: added.geometry(),
            })
        }
        _ => None,
    }
}

/// Trim Away Inside and Outside (Trim modes): of curve `geo` clicked at `at`, the piece between
/// where the two `bounds` cut it goes (`inside`), or the pieces beyond
/// them (outside); on a circle, the arc between the bounds the click is on,
/// or the other one. Where they cut it, the cuts nearest the click. The
/// points to send a [`Trim`](cad_protocol::sketch::SketchOp::Trim)
/// at, in the order to send them (each trims what the one before left: a
/// piece in the middle splits the curve, the rest then trims from an end
/// inwards), and the pieces that go, to show. `None` where a bound does
/// not cut it.
pub fn trim_bounded(
    model: &SketchModel,
    geo: GeoId,
    at: Point2,
    bounds: [GeoId; 2],
    inside: bool,
) -> Option<(Vec<Point2>, Vec<Geometry>)> {
    let (me, cuts) = cuts_along(model, geo)?;
    if bounds.contains(&geo) || bounds[0] == bounds[1] {
        return None;
    }
    let span = span(&me);
    let t = param(&me, at)?;
    let closed = matches!(me, Geometry::Circle { .. } | Geometry::Ellipse { .. });
    let gap = |a: f64, b: f64| {
        if closed {
            let d = wrap(a - b);
            d.min(TAU - d)
        } else {
            (a - b).abs()
        }
    };
    let nearest = |bound: GeoId| {
        cuts.iter()
            .filter(|c| c.2 == bound)
            .min_by(|a, b| gap(a.0, t).total_cmp(&gap(b.0, t)))
            .map(|c| c.0)
    };
    let (ta, tb) = (nearest(bounds[0])?, nearest(bounds[1])?);
    if (ta - tb).abs() < 1e-9 {
        return None;
    }
    // the stretches to remove, each as (from, to) in parameter, in the
    // order to trim them
    let mut cut_at: Vec<f64> = cuts.iter().map(|c| c.0).collect();
    let stretches: Vec<(f64, f64)> = if closed {
        // counter-clockwise from one bound to the other, through the click
        // (inside) or not (outside)
        let through = |from: f64, to: f64| wrap(t - from) < wrap(to - from);
        let (from, to) = if through(ta, tb) == inside {
            (ta, tb)
        } else {
            (tb, ta)
        };
        let length = wrap(to - from);
        let mut inner: Vec<f64> = cut_at
            .iter()
            .map(|c| wrap(c - from))
            .filter(|d| *d > 1e-9 && *d < length - 1e-9)
            .collect();
        inner.sort_by(f64::total_cmp);
        let mut marks = vec![0.0];
        marks.extend(inner);
        marks.push(length);
        marks
            .windows(2)
            .map(|w| (from + w[0], from + w[1]))
            .collect()
    } else {
        let (lo, hi) = (ta.min(tb), ta.max(tb));
        cut_at.push(0.0);
        cut_at.push(span);
        cut_at.sort_by(f64::total_cmp);
        cut_at.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        let pieces: Vec<(f64, f64)> = cut_at.windows(2).map(|w| (w[0], w[1])).collect();
        if inside {
            // from the bound further along back to the nearer
            pieces
                .iter()
                .rev()
                .filter(|(a, b)| *a >= lo - 1e-9 && *b <= hi + 1e-9)
                .copied()
                .collect()
        } else {
            // from each end inwards to its bound
            let mut out: Vec<(f64, f64)> = pieces
                .iter()
                .filter(|(_, b)| *b <= lo + 1e-9)
                .copied()
                .collect();
            out.extend(
                pieces
                    .iter()
                    .rev()
                    .filter(|(a, _)| *a >= hi - 1e-9)
                    .copied(),
            );
            // a spline closed on itself: what goes first takes on across
            // where it closes, so the piece there goes with it
            if closes_on_itself(&me) && out.len() > 1 {
                out.retain(|(_, b)| *b < span - 1e-9);
            }
            out
        }
    };
    if stretches.is_empty() {
        return None;
    }
    let mut points = vec![];
    let mut removed = vec![];
    for (a, b) in stretches {
        points.push(point_at(&me, (a + b) / 2.0)?);
        removed.push(piece(&me, a, b)?);
    }
    Some((points, removed))
}

/// A corner made of two curves picked (Trim, Corner): each
/// carried on or cut back to where they meet, keeping the side it was
/// picked on.
#[derive(Clone, Debug, PartialEq)]
pub struct CornerPlan {
    /// The ends that move to the corner.
    pub a: GeoRef,
    pub b: GeoRef,
    pub a_new: Geometry,
    pub b_new: Geometry,
    pub at: Point2,
}

/// Where `geo` would end at `x` on its way, keeping the side of `pick`:
/// which end moves, and the curve after.
fn reach(geo: &Geometry, x: Point2, pick: Point2) -> Option<(PointPos, Geometry)> {
    let keep = |pos: PointPos| -> Option<(PointPos, Geometry)> {
        let made = with_end_at(geo, pos, x)?;
        (g::degenerate(&made).is_none() && span(&made) > 1e-6).then_some((pos, made))
    };
    match *geo {
        Geometry::Line { .. } => {
            let (tx, tp) = (param(geo, x)?, param(geo, pick)?);
            keep(if tx > tp {
                PointPos::End
            } else {
                PointPos::Start
            })
        }
        Geometry::Arc { .. } | Geometry::EllipticalArc { .. } => {
            let sweep = span(geo);
            let (tx, tp) = (param(geo, x)?, param(geo, pick)?);
            let move_end = if tx <= sweep + 1e-9 {
                tx > tp
            } else {
                tx - sweep <= TAU - tx
            };
            keep(if move_end {
                PointPos::End
            } else {
                PointPos::Start
            })
        }
        Geometry::BSpline {
            periodic: false, ..
        } => {
            let n = Nurbs::of(geo)?;
            let (a, b) = n.domain();
            let (ux, d) = n.closest(x);
            let up = n.closest(pick).0;
            // on it, the side away from the pick goes; past an end, that end
            // is carried on
            let move_end = if d < 1e-4 {
                ux > up
            } else {
                g::distance(x, n.point(b)) <= g::distance(x, n.point(a))
            };
            keep(if move_end {
                PointPos::End
            } else {
                PointPos::Start
            })
        }
        _ => None,
    }
}

/// The corner of curves `a` and `b`, picked at `pick_a` and `pick_b`: where
/// they meet carried on as far as they go, nearest the picks, each moved to
/// it from the end away from its pick. `None` when they never meet (parallel
/// lines, circles apart).
pub fn corner(
    model: &SketchModel,
    a: GeoId,
    pick_a: Point2,
    b: GeoId,
    pick_b: Point2,
) -> Option<CornerPlan> {
    if a == b {
        return None;
    }
    let ga = model.geometry(a)?.geometry.clone();
    let gb = model.geometry(b)?.geometry.clone();
    // where they cross as drawn, before anywhere they would carried on
    let as_drawn = crossings(&ga, &gb);
    let places = if as_drawn.is_empty() {
        meeting_points(&ga, &gb)
    } else {
        as_drawn
    };
    let at = places.into_iter().min_by(|x, y| {
        (g::distance(*x, pick_a) + g::distance(*x, pick_b))
            .total_cmp(&(g::distance(*y, pick_a) + g::distance(*y, pick_b)))
    })?;
    let (pa, a_new) = reach(&ga, at, pick_a)?;
    let (pb, b_new) = reach(&gb, at, pick_b)?;
    Some(CornerPlan {
        a: GeoRef { geo: a, pos: pa },
        b: GeoRef { geo: b, pos: pb },
        a_new,
        b_new,
        at,
    })
}

/// The ops that make corner `c`: what held the ends that move goes, and a
/// moved line's length (they would pull it back, as FreeCAD's corner
/// fillet drops them), both curves take their new shape, and a coincident
/// joins them at the corner.
pub fn corner_ops(model: &SketchModel, c: &CornerPlan) -> Vec<cad_protocol::sketch::SketchOp> {
    use cad_protocol::sketch::{ConstraintKind as K, SketchOp};
    let moved = [c.a, c.b];
    let edge_of = |r: GeoRef| GeoRef {
        geo: r.geo,
        pos: PointPos::None,
    };
    let mut gone: Vec<_> = model
        .state
        .constraints
        .iter()
        .filter(|k| {
            let refs = [Some(k.first), k.second, k.third];
            let on_end = refs.iter().flatten().any(|r| moved.contains(r));
            let length = matches!(k.kind, K::Distance | K::DistanceX | K::DistanceY | K::Equal)
                && moved.iter().any(|m| {
                    matches!(
                        model.geometry(m.geo).map(|i| &i.geometry),
                        Some(Geometry::Line { .. })
                    ) && refs.iter().flatten().any(|r| *r == edge_of(*m))
                });
            on_end || length
        })
        .map(|k| k.id)
        .collect();
    gone.sort_by(|x, y| y.cmp(x));
    gone.dedup();
    let mut ops: Vec<SketchOp> = gone
        .into_iter()
        .map(|constraint| SketchOp::DeleteConstraint { constraint })
        .collect();
    ops.push(SketchOp::SetGeometry {
        geo: c.a.geo,
        geometry: c.a_new.clone(),
    });
    ops.push(SketchOp::SetGeometry {
        geo: c.b.geo,
        geometry: c.b_new.clone(),
    });
    ops.push(SketchOp::AddConstraint {
        kind: K::Coincident,
        first: c.a,
        second: Some(c.b),
        third: None,
        value: None,
        driving: true,
        picked_first: None,
    });
    ops
}

/// Split Entities: curve `geo` cut in two at
/// the point of it nearest `at`: the piece up to it keeps the curve's id,
/// the piece from it is new; a circle or ellipse opens there into one arc.
#[derive(Clone, Debug, PartialEq)]
pub enum SplitPlan {
    Two {
        first: Geometry,
        second: Geometry,
        at: Point2,
    },
    Open {
        arc: Geometry,
        at: Point2,
    },
}

/// What [`SplitPlan`] curve `geo` takes at `at`; `None` at or past an end,
/// or for a curve this does not split (a point, a periodic spline).
pub fn split_at(model: &SketchModel, geo: GeoId, at: Point2) -> Option<SplitPlan> {
    let me = model.geometry(geo)?.geometry.clone();
    match me {
        Geometry::Line { start, end } => {
            let t = param(&me, at)?;
            let p = point_at(&me, t)?;
            (t > 1e-6 && t < 1.0 - 1e-6).then_some(SplitPlan::Two {
                first: Geometry::Line { start, end: p },
                second: Geometry::Line { start: p, end },
                at: p,
            })
        }
        Geometry::Arc { .. } => {
            let t = param(&me, at)?;
            let sweep = span(&me);
            if t <= 1e-6 || t >= sweep - 1e-6 {
                return None;
            }
            Some(SplitPlan::Two {
                first: piece(&me, 0.0, t)?,
                second: piece(&me, t, sweep)?,
                at: point_at(&me, t)?,
            })
        }
        Geometry::Circle { .. } => {
            let t = param(&me, at)?;
            Some(SplitPlan::Open {
                arc: piece(&me, t, t + TAU)?,
                at: point_at(&me, t)?,
            })
        }
        Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. } => {
            let (f, t0, t1) = crate::ellipse::Frame::of(&me)?;
            let t = f.closest(at);
            let arc = |s: f64, e: f64| Geometry::EllipticalArc {
                center: f.center,
                major_radius: f.a,
                minor_radius: f.b,
                angle: f.angle(),
                start_angle: s,
                end_angle: e,
            };
            if matches!(me, Geometry::Ellipse { .. }) {
                return Some(SplitPlan::Open {
                    arc: arc(t, t + TAU),
                    at: f.point(t),
                });
            }
            let along = wrap(t - t0);
            (along > 1e-6 && along < t1 - t0 - 1e-6).then(|| SplitPlan::Two {
                first: arc(t0, t0 + along),
                second: arc(t0 + along, t1),
                at: f.point(t),
            })
        }
        Geometry::BSpline { .. } => {
            let nurbs = crate::spline::Nurbs::of(&me)?;
            let (u, _) = nurbs.closest(at);
            let (a, b) = nurbs.domain();
            if u - a < 1e-6 || b - u < 1e-6 {
                return None;
            }
            let (first, second) = nurbs.split(u)?;
            Some(SplitPlan::Two {
                first: first.geometry(),
                second: second.geometry(),
                at: nurbs.point(u),
            })
        }
        Geometry::Point { .. } => None,
    }
}

/// A corner: two curves' ends at one place (Sketch Fillet
/// picks the vertex).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub a: GeoRef,
    pub b: GeoRef,
    pub at: Point2,
}

/// The corner nearest `p` within `tolerance`: two curves' ends in one place.
/// Those a coincident relation joins first, as FreeCAD's fillet at a point
/// takes them.
pub fn corner_near(model: &SketchModel, p: Point2, tolerance: f64) -> Option<Corner> {
    let joined = |a: GeoRef, b: GeoRef| corner_joined(model, a, b);
    // the ends near the pointer (every pointer move asks), each curve's own
    let mut ends: Vec<(GeoRef, Point2, f64)> = vec![];
    for item in &model.state.geometry {
        if !has_ends(&item.geometry) || closes_on_itself(&item.geometry) {
            continue;
        }
        for pos in [PointPos::Start, PointPos::End] {
            let Some(q) = g::point_of(&item.geometry, pos) else {
                continue;
            };
            let d = g::distance(p, q);
            if d <= tolerance {
                ends.push((GeoRef { geo: item.id, pos }, q, d));
            }
        }
    }
    if ends.len() < 2 {
        return None;
    }
    let parts = model.curve_parts();
    ends.retain(|e| !parts.contains(&e.0.geo));
    let mut best: Option<(bool, f64, Corner)> = None;
    for (i, a) in ends.iter().enumerate() {
        for b in &ends[i + 1..] {
            if a.0.geo == b.0.geo || g::distance(a.1, b.1) >= 1e-6 {
                continue;
            }
            let held = joined(a.0, b.0);
            let better = best
                .as_ref()
                .is_none_or(|x| (held && !x.0) || (held == x.0 && a.2 < x.1));
            if better {
                best = Some((
                    held,
                    a.2,
                    Corner {
                        a: a.0,
                        b: b.0,
                        at: a.1,
                    },
                ));
            }
        }
    }
    best.map(|b| b.2)
}

/// Whether a coincident relation joins two ends.
pub fn corner_joined(model: &SketchModel, a: GeoRef, b: GeoRef) -> bool {
    model.state.constraints.iter().any(|c| {
        c.kind == cad_protocol::sketch::ConstraintKind::Coincident
            && ((c.first == a && c.second == Some(b)) || (c.first == b && c.second == Some(a)))
    })
}

/// The far end of a line from one of its ends.
fn other_end(model: &SketchModel, r: GeoRef) -> Option<Point2> {
    let pos = match r.pos {
        PointPos::Start => PointPos::End,
        _ => PointPos::Start,
    };
    model.point(r.geo, pos)
}

/// `curve`'s parameter at its end `pos`.
fn end_param(curve: &Geometry, pos: PointPos) -> f64 {
    if pos == PointPos::Start {
        0.0
    } else {
        span(curve)
    }
}

/// The way along `curve` from its end `pos`, in from the end, a unit.
fn way_in(curve: &Geometry, pos: PointPos, t: f64) -> Option<Point2> {
    let d = g::normalize(frame_at(curve, t)?.1)?;
    Some(if pos == PointPos::Start {
        d
    } else {
        g::scale(d, -1.0)
    })
}

/// A round of radius `r` between two curves that meet at `at`, by the two
/// places on them it touches: the place on each `r` from one centre, on the
/// corner's inner side, found by Newton's method on the two curves carried in
/// from a small round at the corner up to this one. Each stays on its curve,
/// not past its far end. `None` where they run on together or it is too big.
fn round_between(
    ga: &Geometry,
    pa: PointPos,
    gb: &Geometry,
    pb: PointPos,
    at: Point2,
    r: f64,
) -> Option<(Point2, Point2, Point2)> {
    let (t0a, t0b) = (end_param(ga, pa), end_param(gb, pb));
    let (ua, ub) = (way_in(ga, pa, t0a)?, way_in(gb, pb, t0b)?);
    let theta = g::dot(ua, ub).clamp(-1.0, 1.0).acos();
    if theta < 1e-3 || PI - theta < 1e-3 {
        return None;
    }
    let side = if g::cross(ua, ub) > 0.0 { 1.0 } else { -1.0 };
    // the place on each curve, in from its end by `s`, and the centre `r`
    // from it to the inner side
    let centre_of = |curve: &Geometry, pos: PointPos, t0: f64, s: f64, r: f64, turn: f64| {
        let t = if pos == PointPos::Start {
            t0 + s
        } else {
            t0 - s
        };
        let (p, _) = frame_at(curve, t)?;
        let u = way_in(curve, pos, t)?;
        Some((g::add(p, g::scale(g::perp(u), turn * r)), p))
    };
    let speed = |curve: &Geometry, t: f64| frame_at(curve, t).map(|f| g::length(f.1).max(1e-9));
    let (va, vb) = (speed(ga, t0a)?, speed(gb, t0b)?);
    let (span_a, span_b) = (span(ga), span(gb));
    let steps = 16;
    let (mut s, mut t) = (0.0_f64, 0.0_f64);
    for k in 1..=steps {
        let rk = r * k as f64 / steps as f64;
        if k == 1 {
            let back = rk / (theta / 2.0).tan();
            s = back / va;
            t = back / vb;
        }
        for _ in 0..24 {
            let ca = centre_of(ga, pa, t0a, s, rk, side)?.0;
            let cb = centre_of(gb, pb, t0b, t, rk, -side)?.0;
            let f = g::sub(ca, cb);
            if g::length(f) < 1e-10 {
                break;
            }
            let hs = 1e-6 * span_a;
            let ht = 1e-6 * span_b;
            let da = g::scale(
                g::sub(centre_of(ga, pa, t0a, s + hs, rk, side)?.0, ca),
                1.0 / hs,
            );
            let db = g::scale(
                g::sub(cb, centre_of(gb, pb, t0b, t + ht, rk, -side)?.0),
                1.0 / ht,
            );
            let det = g::cross(da, db);
            if det.abs() < 1e-14 {
                return None;
            }
            s -= g::cross(f, db) / det;
            t -= g::cross(da, f) / det;
            if !(s > 0.0 && t > 0.0 && s < span_a && t < span_b) {
                return None;
            }
        }
    }
    let (ca, ta) = centre_of(ga, pa, t0a, s, r, side)?;
    let (cb, tb) = centre_of(gb, pb, t0b, t, r, -side)?;
    if g::distance(ca, cb) > 1e-7 {
        return None;
    }
    // no further round than the corner would have it
    (g::distance(ta, at) < span_a * 1e6).then_some((ca, ta, tb))
}

/// A fillet of radius `r` at a corner: the arc, and where each curve now
/// ends. `None` when they run on together or are too short for it.
pub fn fillet(model: &SketchModel, c: &Corner, r: f64) -> Option<(Geometry, Point2, Point2)> {
    if r <= 0.0 {
        return None;
    }
    let (ga, gb) = (
        &model.geometry(c.a.geo)?.geometry,
        &model.geometry(c.b.geo)?.geometry,
    );
    let lines = matches!(ga, Geometry::Line { .. }) && matches!(gb, Geometry::Line { .. });
    let (centre, ta, tb) = if lines {
        let (fa, fb) = (other_end(model, c.a)?, other_end(model, c.b)?);
        let ua = g::normalize(g::sub(fa, c.at))?;
        let ub = g::normalize(g::sub(fb, c.at))?;
        let cos = g::dot(ua, ub).clamp(-1.0, 1.0);
        let theta = cos.acos();
        if theta < 1e-6 || (PI - theta) < 1e-6 {
            return None;
        }
        let back = r / (theta / 2.0).tan();
        if back > g::distance(fa, c.at) - 1e-9 || back > g::distance(fb, c.at) - 1e-9 {
            return None;
        }
        let ta = g::add(c.at, g::scale(ua, back));
        let tb = g::add(c.at, g::scale(ub, back));
        let bis = g::normalize(g::add(ua, ub))?;
        (g::add(c.at, g::scale(bis, r / (theta / 2.0).sin())), ta, tb)
    } else {
        round_between(ga, c.a.pos, gb, c.b.pos, c.at, r)?
    };
    let (a0, a1) = (g::angle(centre, ta), g::angle(centre, tb));
    // the short way round, counter-clockwise
    let (from, to) = if wrap(a1 - a0) <= PI {
        (a0, a1)
    } else {
        (a1, a0)
    };
    let to = if to <= from { to + TAU } else { to };
    Some((
        Geometry::Arc {
            center: centre,
            radius: r,
            start_angle: from,
            end_angle: to,
        },
        ta,
        tb,
    ))
}

/// Where `curve`, in from its end `pos`, first comes `d` from `at`: where a
/// chamfer `d` back along it starts.
fn back_along(curve: &Geometry, pos: PointPos, at: Point2, d: f64) -> Option<Point2> {
    let (t0, whole) = (end_param(curve, pos), span(curve));
    let at_s = |s: f64| {
        let t = if pos == PointPos::Start {
            t0 + s
        } else {
            t0 - s
        };
        frame_at(curve, t).map(|f| f.0)
    };
    let n = 256;
    let (mut lo, mut hi) = (0.0, None);
    for i in 1..=n {
        let s = whole * i as f64 / n as f64;
        if g::distance(at_s(s)?, at) >= d {
            hi = Some(s);
            break;
        }
        lo = s;
    }
    let mut hi = hi?;
    for _ in 0..50 {
        let mid = 0.5 * (lo + hi);
        if g::distance(at_s(mid)?, at) >= d {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    at_s(hi)
}

/// A chamfer at a corner, `d` back along each curve: the line across, and
/// where each curve now ends.
pub fn chamfer(model: &SketchModel, c: &Corner, d: f64) -> Option<(Geometry, Point2, Point2)> {
    if d <= 0.0 {
        return None;
    }
    let (ga, gb) = (
        &model.geometry(c.a.geo)?.geometry,
        &model.geometry(c.b.geo)?.geometry,
    );
    let ta = back_along(ga, c.a.pos, c.at, d)?;
    let tb = back_along(gb, c.b.pos, c.at, d)?;
    let ua = way_in(ga, c.a.pos, end_param(ga, c.a.pos))?;
    let ub = way_in(gb, c.b.pos, end_param(gb, c.b.pos))?;
    if g::cross(ua, ub).abs() < 1e-9 || g::distance(ta, tb) < 1e-9 {
        return None;
    }
    // past a line's far end there is no line there
    if let Geometry::Line { .. } = ga
        && d > g::distance(other_end(model, c.a)?, c.at) - 1e-9
    {
        return None;
    }
    if let Geometry::Line { .. } = gb
        && d > g::distance(other_end(model, c.b)?, c.at) - 1e-9
    {
        return None;
    }
    Some((Geometry::Line { start: ta, end: tb }, ta, tb))
}

/// `curve`'s parameter where `f` of its point and way comes to nothing, from
/// `near`: Newton's method on the slopes by small steps, staying on it.
fn solved_along(curve: &Geometry, near: Point2, f: impl Fn(Point2, Point2) -> f64) -> Option<f64> {
    let whole = span(curve);
    let closed = matches!(curve, Geometry::Circle { .. } | Geometry::Ellipse { .. });
    let mut t = param(curve, near)?;
    let at = |t: f64| frame_at(curve, t).map(|(p, d)| f(p, d));
    for _ in 0..24 {
        let v = at(t)?;
        if v.abs() < 1e-11 {
            return Some(t);
        }
        let h = 1e-6 * whole;
        let slope = (at(t + h)? - at(t - h)?) / (2.0 * h);
        if slope.abs() < 1e-14 {
            return None;
        }
        t -= v / slope;
        if !closed && !(0.0..=whole).contains(&t) {
            return None;
        }
    }
    (at(t)?.abs() < 1e-7).then_some(t)
}

/// The place on `curve` near `near` that a line from `from` touches: where
/// the way there runs along the curve.
pub fn touched_from(curve: &Geometry, from: Point2, near: Point2) -> Option<Point2> {
    let t = solved_along(curve, near, |p, d| {
        g::cross(g::sub(p, from), g::normalize(d).unwrap_or(d))
    })?;
    point_at(curve, t)
}

/// The place on `curve` near `near` nearest `from` (the foot of the normal):
/// where a circle about `from` touches it.
pub fn foot_from(curve: &Geometry, from: Point2, near: Point2) -> Option<Point2> {
    let t = solved_along(curve, near, |p, d| {
        g::dot(g::sub(p, from), g::normalize(d).unwrap_or(d))
    })?;
    point_at(curve, t)
}

/// The way `curve` runs at its end `pos`, a unit: on out of the end.
pub fn way_out(curve: &Geometry, pos: PointPos) -> Option<Point2> {
    if !has_ends(curve) {
        return None;
    }
    way_in(curve, pos, end_param(curve, pos)).map(|d| g::scale(d, -1.0))
}

/// Where two curves come to touch: the place along them nearest each other.
pub fn touch_between(a: &Geometry, b: &Geometry) -> Option<Point2> {
    // what it is drawn by (every frame asks, of each relation of this form)
    let samples = |c: &Geometry| -> Vec<Point2> {
        match c {
            Geometry::BSpline { .. } => crate::spline::points(c),
            Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. } => {
                crate::ellipse::points(c, TAU / 64.0)
            }
            _ => {
                let whole = span(c);
                (0..=64)
                    .filter_map(|i| point_at(c, whole * i as f64 / 64.0))
                    .collect()
            }
        }
    };
    let (sa, sb) = (samples(a), samples(b));
    let mut best: Option<(f64, Point2)> = None;
    for p in &sa {
        for q in &sb {
            let d = g::distance(*p, *q);
            if best.as_ref().is_none_or(|x| d < x.0) {
                best = Some((d, g::midpoint(*p, *q)));
            }
        }
    }
    best.map(|b| b.1)
}

/// What goes of `curve` when its end `pos` moves in to `to`: the piece between
/// the two, to show struck out.
pub fn cut_off(curve: &Geometry, pos: PointPos, to: Point2) -> Option<Geometry> {
    let t = param(curve, to)?;
    if pos == PointPos::Start {
        piece(curve, 0.0, t)
    } else {
        piece(curve, t, span(curve))
    }
}

/// `p` mirrored about the line through `a` and `b`.
pub fn mirror_point(p: Point2, a: Point2, b: Point2) -> Point2 {
    let foot = g::project_on_line(p, a, b);
    g::sub(g::scale(foot, 2.0), p)
}

/// A curve mirrored about the line through `a` and `b`. An arc comes back
/// counter-clockwise still, so its ends swap: its start is the mirror of
/// the old end.
pub fn mirror(geometry: &Geometry, a: Point2, b: Point2) -> Option<Geometry> {
    let m = |p| mirror_point(p, a, b);
    Some(match geometry {
        Geometry::Point { at } => Geometry::Point { at: m(*at) },
        Geometry::Line { start, end } => Geometry::Line {
            start: m(*start),
            end: m(*end),
        },
        Geometry::Circle { center, radius } => Geometry::Circle {
            center: m(*center),
            radius: *radius,
        },
        Geometry::Arc { center, radius, .. } => {
            let c = m(*center);
            let s = m(point_at(geometry, span(geometry))?);
            let e = m(point_at(geometry, 0.0)?);
            let (a0, mut a1) = (g::angle(c, s), g::angle(c, e));
            while a1 <= a0 {
                a1 += TAU;
            }
            Geometry::Arc {
                center: c,
                radius: *radius,
                start_angle: a0,
                end_angle: a1,
            }
        }
        Geometry::BSpline {
            poles,
            weights,
            knots,
            multiplicities,
            degree,
            periodic,
        } => Geometry::BSpline {
            poles: poles.iter().map(|p| m(*p)).collect(),
            weights: weights.clone(),
            knots: knots.clone(),
            multiplicities: multiplicities.clone(),
            degree: *degree,
            periodic: *periodic,
        },
        Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. } => {
            // A reflection turns it the other way round: the major axis
            // reflected, the parameter t is -t about the new axes.
            let (frame, t0, t1) = crate::ellipse::Frame::of(geometry)?;
            let c = m(frame.center);
            let along = g::sub(m(g::add(frame.center, frame.u)), c);
            let angle = along[1].atan2(along[0]);
            match geometry {
                Geometry::Ellipse { .. } => Geometry::Ellipse {
                    center: c,
                    major_radius: frame.a,
                    minor_radius: frame.b,
                    angle,
                },
                _ => Geometry::EllipticalArc {
                    center: c,
                    major_radius: frame.a,
                    minor_radius: frame.b,
                    angle,
                    start_angle: (-t1).rem_euclid(TAU),
                    end_angle: (-t1).rem_euclid(TAU) + (t1 - t0),
                },
            }
        }
    })
}

/// A move, turn or scaling of the sketch's plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Transform {
    Move(Point2),
    /// About a point, radians counter-clockwise.
    Rotate {
        about: Point2,
        angle: f64,
    },
    Scale {
        about: Point2,
        factor: f64,
    },
}

impl Transform {
    pub fn point(&self, p: Point2) -> Point2 {
        match *self {
            Transform::Move(d) => g::add(p, d),
            Transform::Rotate { about, angle } => {
                let v = g::sub(p, about);
                let (s, c) = angle.sin_cos();
                g::add(about, [v[0] * c - v[1] * s, v[0] * s + v[1] * c])
            }
            Transform::Scale { about, factor } => g::add(about, g::scale(g::sub(p, about), factor)),
        }
    }

    pub fn apply(&self, geometry: &Geometry) -> Geometry {
        let t = |p| self.point(p);
        let (turn, factor) = match *self {
            Transform::Rotate { angle, .. } => (angle, 1.0),
            Transform::Scale { factor, .. } => (0.0, factor),
            Transform::Move(_) => (0.0, 1.0),
        };
        match geometry {
            Geometry::Point { at } => Geometry::Point { at: t(*at) },
            Geometry::Line { start, end } => Geometry::Line {
                start: t(*start),
                end: t(*end),
            },
            Geometry::Circle { center, radius } => Geometry::Circle {
                center: t(*center),
                radius: radius * factor,
            },
            Geometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => Geometry::Arc {
                center: t(*center),
                radius: radius * factor,
                start_angle: start_angle + turn,
                end_angle: end_angle + turn,
            },
            Geometry::Ellipse {
                center,
                major_radius,
                minor_radius,
                angle,
            } => Geometry::Ellipse {
                center: t(*center),
                major_radius: major_radius * factor,
                minor_radius: minor_radius * factor,
                angle: angle + turn,
            },
            Geometry::EllipticalArc {
                center,
                major_radius,
                minor_radius,
                angle,
                start_angle,
                end_angle,
            } => Geometry::EllipticalArc {
                center: t(*center),
                major_radius: major_radius * factor,
                minor_radius: minor_radius * factor,
                angle: angle + turn,
                start_angle: *start_angle,
                end_angle: *end_angle,
            },
            Geometry::BSpline {
                poles,
                weights,
                knots,
                multiplicities,
                degree,
                periodic,
            } => Geometry::BSpline {
                poles: poles.iter().map(|p| t(*p)).collect(),
                weights: weights.clone(),
                knots: knots.clone(),
                multiplicities: multiplicities.clone(),
                degree: *degree,
                periodic: *periodic,
            },
        }
    }
}

/// A curve a chain runs through: one with two ends apart (a line, an arc,
/// a piece of an ellipse, a spline that does not close on itself).
fn open_curve(c: &Geometry) -> bool {
    matches!(
        c,
        Geometry::Line { .. }
            | Geometry::Arc { .. }
            | Geometry::EllipticalArc { .. }
            | Geometry::BSpline { .. }
    ) && g::point_of(c, PointPos::Start)
        .zip(g::point_of(c, PointPos::End))
        .is_some_and(|(a, b)| g::distance(a, b) >= 1e-6)
}

/// A chain of curves through `start` (curves meeting end to end), in
/// order of travel: each with whether it is travelled from its end to its
/// start. A curve closed on itself (a circle, an ellipse, a closed spline)
/// is a chain of its own.
pub fn chain(model: &SketchModel, start: GeoId) -> Vec<(GeoId, bool)> {
    let open: Vec<GeoId> = model
        .state
        .geometry
        .iter()
        .filter(|i| open_curve(&i.geometry))
        .filter(|i| !model.is_curve_part(i.id))
        .map(|i| i.id)
        .collect();
    chain_among(model, start, &open)
}

/// [`chain`] through `start` along the curves `among` only (the model's
/// edges picked to offset). A curve drawn twice is run once: one the same
/// as a curve already in the chain is not taken, so a chain
/// over a copy of itself (a projection made twice, a face's edges and those
/// behind it seen edge on) goes round once, never twice over.
pub fn chain_among(model: &SketchModel, start: GeoId, among: &[GeoId]) -> Vec<(GeoId, bool)> {
    let curve = |geo: GeoId| model.geometry(geo).map(|g| g.geometry.clone());
    let ends = |geo: GeoId, reversed: bool| -> Option<(Point2, Point2)> {
        let c = curve(geo)?;
        let (a, b) = (
            g::point_of(&c, PointPos::Start)?,
            g::point_of(&c, PointPos::End)?,
        );
        Some(if reversed { (b, a) } else { (a, b) })
    };
    if !curve(start).is_some_and(|c| open_curve(&c)) {
        return vec![(start, false)];
    }
    let open: Vec<GeoId> = among
        .iter()
        .copied()
        .filter(|g| curve(*g).is_some_and(|c| open_curve(&c)))
        .collect();
    let mut out = vec![(start, false)];
    let near = |a: Point2, b: Point2| g::distance(a, b) < 1e-6;
    // the same curve as one in the chain: asked only of a curve that meets
    // its end, so a long chain costs no more than before
    let copy = |out: &[(GeoId, bool)], geo: GeoId| {
        model.geometry(geo).is_some_and(|c| {
            out.iter().any(|o| {
                model
                    .geometry(o.0)
                    .is_some_and(|d| g::same_curve(&d.geometry, &c.geometry, 1e-6))
            })
        })
    };
    // forward from its end, then backward from its start
    loop {
        let (last, rev) = *out.last().expect("not empty");
        let Some((_, tail)) = ends(last, rev) else {
            break;
        };
        let next = open
            .iter()
            .filter(|g| !out.iter().any(|o| o.0 == **g))
            .filter_map(|geo| {
                let (a, b) = ends(*geo, false)?;
                if near(a, tail) {
                    Some((*geo, false))
                } else if near(b, tail) {
                    Some((*geo, true))
                } else {
                    None
                }
            })
            .find(|(geo, _)| !copy(&out, *geo));
        match next {
            Some(n) => out.push(n),
            None => break,
        }
    }
    loop {
        let (first, rev) = out[0];
        let Some((head, _)) = ends(first, rev) else {
            break;
        };
        let prev = open
            .iter()
            .filter(|g| !out.iter().any(|o| o.0 == **g))
            .filter_map(|geo| {
                let (a, b) = ends(*geo, false)?;
                if near(b, head) {
                    Some((*geo, false))
                } else if near(a, head) {
                    Some((*geo, true))
                } else {
                    None
                }
            })
            .find(|(geo, _)| !copy(&out, *geo));
        match prev {
            Some(p) => out.insert(0, p),
            None => break,
        }
    }
    out
}

/// A chain of curves ([`chain`]'s order and directions) offset by `d` to
/// the side `side` lies on (that of the curve nearest it), as
/// [`crate::offset::offset_chain`] makes it: each curve kind, the corners
/// met; refused, saying why.
pub fn offset(
    model: &SketchModel,
    chain: &[(GeoId, bool)],
    d: f64,
    side: Point2,
) -> Result<crate::offset::Offset, crate::offset::Refused> {
    use crate::offset::{NO_CURVE, Run, offset_chain, side_of};
    let runs: Vec<Run> = chain
        .iter()
        .map(|(geo, rev)| {
            model.geometry(*geo).map(|g| Run {
                geometry: g.geometry.clone(),
                reversed: *rev,
            })
        })
        .collect::<Option<_>>()
        .ok_or(NO_CURVE)?;
    let nearest = runs
        .iter()
        .min_by(|a, b| {
            g::distance_to_curve(side, &a.geometry)
                .total_cmp(&g::distance_to_curve(side, &b.geometry))
        })
        .ok_or(NO_CURVE)?;
    let k = side_of(nearest, side).unwrap_or(1.0);
    // closed: the chain ends where it starts
    let travel = |r: &Run, end: bool| {
        let pos = if end != r.reversed {
            PointPos::End
        } else {
            PointPos::Start
        };
        g::point_of(&r.geometry, pos)
    };
    let closed = match (runs.first(), runs.last()) {
        (Some(first), Some(last)) => travel(first, false)
            .zip(travel(last, true))
            .is_some_and(|(a, b)| g::distance(a, b) < 1e-6),
        _ => false,
    };
    offset_chain(&runs, closed, k * d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::sketch::{GeometryItem, SketchState};

    fn model(curves: Vec<Geometry>) -> SketchModel {
        SketchModel::new(SketchState {
            geometry: curves
                .into_iter()
                .enumerate()
                .map(|(i, geometry)| GeometryItem {
                    id: GeoId(i as i32),
                    geometry,
                    construction: false,
                })
                .collect(),
            ..Default::default()
        })
    }

    fn line(a: Point2, b: Point2) -> Geometry {
        Geometry::Line { start: a, end: b }
    }

    /// A long horizontal line, crossed by three upright ones at x = 10, 20
    /// and 30.
    fn ladder() -> SketchModel {
        model(vec![
            line([0.0, 0.0], [40.0, 0.0]),
            line([10.0, -5.0], [10.0, 5.0]),
            line([20.0, -5.0], [20.0, 5.0]),
            line([30.0, -5.0], [30.0, 5.0]),
        ])
    }

    /// A rectangle drawn twice over chains once round, from
    /// either copy, and two halves of a circle (their ends shared, swapped)
    /// are still a chain of two.
    #[test]
    fn a_chain_over_a_copy_of_itself_goes_round_once() {
        let r = [
            line([0.0, 0.0], [30.0, 0.0]),
            line([30.0, 0.0], [30.0, 12.0]),
            line([30.0, 12.0], [0.0, 12.0]),
            line([0.0, 12.0], [0.0, 0.0]),
        ];
        let m = model(r.iter().chain(&r).cloned().collect());
        for start in [0, 5] {
            let ch = chain(&m, GeoId(start));
            assert_eq!(ch.len(), 4, "from {start}: {ch:?}");
        }
        let pi = std::f64::consts::PI;
        let half = |s: f64, e: f64| Geometry::Arc {
            center: [0.0, 0.0],
            radius: 5.0,
            start_angle: s,
            end_angle: e,
        };
        let m = model(vec![half(0.0, pi), half(pi, 2.0 * pi)]);
        assert_eq!(chain(&m, GeoId(0)).len(), 2);
    }

    #[test]
    fn trim_away_inside_takes_all_between_the_bounds_from_the_far_side_in() {
        let m = ladder();
        let (points, removed) =
            trim_bounded(&m, GeoId(0), [15.0, 0.0], [GeoId(1), GeoId(3)], true).unwrap();
        // two pieces between 10 and 30 (20 cuts it too): the far one first
        assert_eq!(points, vec![[25.0, 0.0], [15.0, 0.0]]);
        assert_eq!(removed[0], line([20.0, 0.0], [30.0, 0.0]));
        let (points, _) =
            trim_bounded(&m, GeoId(0), [15.0, 0.0], [GeoId(1), GeoId(3)], false).unwrap();
        // outside: from each end in
        assert_eq!(points, vec![[5.0, 0.0], [35.0, 0.0]]);
        assert!(trim_bounded(&m, GeoId(0), [15.0, 0.0], [GeoId(1), GeoId(1)], true).is_none());
        assert!(
            trim_bounded(&m, GeoId(1), [10.0, 0.0], [GeoId(2), GeoId(3)], true).is_none(),
            "not cut by both"
        );
    }

    #[test]
    fn trim_away_inside_a_circle_takes_the_arc_the_click_is_on() {
        let m = model(vec![
            Geometry::Circle {
                center: [0.0, 0.0],
                radius: 10.0,
            },
            line([-20.0, 5.0], [20.0, 5.0]),
            line([-20.0, -5.0], [20.0, -5.0]),
        ]);
        // clicked on the right, between the two lines: the right arc goes
        let (points, removed) =
            trim_bounded(&m, GeoId(0), [10.0, 0.0], [GeoId(1), GeoId(2)], true).unwrap();
        assert_eq!(points.len(), 1);
        assert!(points[0][0] > 9.0, "{points:?}");
        assert!(matches!(removed[0], Geometry::Arc { .. }));
        let (points, _) =
            trim_bounded(&m, GeoId(0), [10.0, 0.0], [GeoId(1), GeoId(2)], false).unwrap();
        // outside: the top, the left and the bottom, in turn round
        assert_eq!(points.len(), 3, "{points:?}");
    }

    #[test]
    fn a_corner_carries_on_or_cuts_back_each_to_meet() {
        // apart: both carried on to (30, 0)
        let m = model(vec![
            line([0.0, 0.0], [20.0, 0.0]),
            line([30.0, 5.0], [30.0, 30.0]),
        ]);
        let c = corner(&m, GeoId(0), [5.0, 0.0], GeoId(1), [30.0, 20.0]).unwrap();
        assert_eq!(c.at, [30.0, 0.0]);
        assert_eq!(c.a.pos, PointPos::End);
        assert_eq!(c.a_new, line([0.0, 0.0], [30.0, 0.0]));
        assert_eq!(c.b.pos, PointPos::Start);
        assert_eq!(c.b_new, line([30.0, 0.0], [30.0, 30.0]));
        // crossing: each cut back, keeping the side picked
        let m = model(vec![
            line([0.0, 0.0], [40.0, 0.0]),
            line([20.0, -10.0], [20.0, 10.0]),
        ]);
        let c = corner(&m, GeoId(0), [5.0, 0.0], GeoId(1), [20.0, 8.0]).unwrap();
        assert_eq!(c.a_new, line([0.0, 0.0], [20.0, 0.0]));
        assert_eq!(c.b_new, line([20.0, 0.0], [20.0, 10.0]));
        // parallel lines never meet
        let m = model(vec![
            line([0.0, 0.0], [10.0, 0.0]),
            line([0.0, 5.0], [10.0, 5.0]),
        ]);
        assert!(corner(&m, GeoId(0), [5.0, 0.0], GeoId(1), [5.0, 5.0]).is_none());
    }

    #[test]
    fn splits_keep_the_first_piece_in_place() {
        let m = model(vec![
            line([0.0, 0.0], [20.0, 0.0]),
            Geometry::Circle {
                center: [50.0, 0.0],
                radius: 10.0,
            },
            Geometry::Arc {
                center: [0.0, 50.0],
                radius: 10.0,
                start_angle: 0.0,
                end_angle: PI,
            },
        ]);
        assert_eq!(
            split_at(&m, GeoId(0), [8.0, 1.0]),
            Some(SplitPlan::Two {
                first: line([0.0, 0.0], [8.0, 0.0]),
                second: line([8.0, 0.0], [20.0, 0.0]),
                at: [8.0, 0.0],
            })
        );
        assert!(
            split_at(&m, GeoId(0), [0.0, 0.0]).is_none(),
            "not at an end"
        );
        assert!(matches!(
            split_at(&m, GeoId(1), [60.0, 0.0]),
            Some(SplitPlan::Open { at, .. }) if g::distance(at, [60.0, 0.0]) < 1e-9
        ));
        match split_at(&m, GeoId(2), [0.0, 70.0]) {
            Some(SplitPlan::Two { first, second, .. }) => {
                assert!((span(&first) - PI / 2.0).abs() < 1e-9);
                assert!((span(&second) - PI / 2.0).abs() < 1e-9);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn crossings_of_lines_and_circles() {
        let l = line([0.0, 0.0], [10.0, 0.0]);
        let c = Geometry::Circle {
            center: [5.0, 0.0],
            radius: 2.0,
        };
        let mut x = crossings(&l, &c);
        x.sort_by(|a, b| a[0].total_cmp(&b[0]));
        assert_eq!(x, vec![[3.0, 0.0], [7.0, 0.0]]);
        assert!(
            crossings(&l, &line([20.0, -1.0], [20.0, 1.0])).is_empty(),
            "past its end"
        );
        let half = Geometry::Arc {
            center: [5.0, 0.0],
            radius: 2.0,
            start_angle: PI / 2.0,
            end_angle: 3.0 * PI / 2.0,
        };
        assert_eq!(crossings(&l, &half).len(), 1, "the left half only");
    }

    #[test]
    fn ellipses_and_splines_cross_lines_and_circles_where_they_are() {
        let l = line([-20.0, 2.5], [20.0, 2.5]);
        let e = Geometry::Ellipse {
            center: [0.0, 0.0],
            major_radius: 10.0,
            minor_radius: 5.0,
            angle: 0.0,
        };
        let x = 10.0 * (1.0f64 - 0.25).sqrt();
        let mut found = crossings(&l, &e);
        found.sort_by(|a, b| a[0].total_cmp(&b[0]));
        assert_eq!(found.len(), 2);
        assert!(g::distance(found[0], [-x, 2.5]) < 1e-9 && g::distance(found[1], [x, 2.5]) < 1e-9);
        // a piece of it: the right half only
        let arc = Geometry::EllipticalArc {
            center: [0.0, 0.0],
            major_radius: 10.0,
            minor_radius: 5.0,
            angle: 0.0,
            start_angle: -PI / 2.0,
            end_angle: PI / 2.0,
        };
        let right = crossings(&arc, &l);
        assert!(
            right.len() == 1 && g::distance(right[0], found[1]) < 1e-9,
            "{right:?}"
        );
        // a circle round the origin and a spline through it
        let s = crate::spline::by_poles(&[[-20.0, -5.0], [-5.0, 15.0], [5.0, -15.0], [20.0, 5.0]])
            .unwrap();
        let c = Geometry::Circle {
            center: [0.0, 0.0],
            radius: 3.0,
        };
        let on = crossings(&c, &s);
        assert!(!on.is_empty());
        for p in on {
            assert!((g::length(p) - 3.0).abs() < 1e-9, "{p:?} on the circle");
            let along = crate::spline::Nurbs::of(&s).unwrap().closest(p).1;
            assert!(along < 1e-9, "{p:?} on the spline");
        }
        assert!(
            crossings(&line([50.0, 0.0], [60.0, 0.0]), &s).is_empty(),
            "too far"
        );
    }

    #[test]
    fn trim_stops_at_an_ellipse_and_a_spline_as_the_engine_does() {
        // uprights at 10 and 30, an ellipse crossing at 15: inside the
        // uprights, a click at 20 takes 15 to 30
        let m = model(vec![
            line([0.0, 0.0], [40.0, 0.0]),
            line([10.0, -5.0], [10.0, 5.0]),
            line([30.0, -5.0], [30.0, 5.0]),
            Geometry::Ellipse {
                center: [12.0, 0.0],
                major_radius: 3.0,
                minor_radius: 1.0,
                angle: 0.0,
            },
        ]);
        let t = trim_at(&m, GeoId(0), [20.0, 0.0]).unwrap();
        assert!(g::distance(point_of_removed(&t, PointPos::Start), [15.0, 0.0]) < 1e-9);
        assert!(g::distance(point_of_removed(&t, PointPos::End), [30.0, 0.0]) < 1e-9);
        let m = model(vec![
            line([0.0, 0.0], [40.0, 0.0]),
            crate::spline::by_poles(&[[20.0, -5.0], [22.0, -1.0], [24.0, 1.0], [26.0, 5.0]])
                .unwrap(),
        ]);
        let t = trim_at(&m, GeoId(0), [30.0, 0.0]).unwrap();
        assert!(g::distance(point_of_removed(&t, PointPos::Start), [23.0, 0.0]) < 1e-9);
    }

    fn point_of_removed(t: &Trim, pos: PointPos) -> Point2 {
        g::point_of(&t.removed, pos).unwrap()
    }

    #[test]
    fn the_tools_leave_an_ellipse_s_axes_alone() {
        let mut m = model(vec![
            Geometry::Ellipse {
                center: [0.0, 0.0],
                major_radius: 10.0,
                minor_radius: 5.0,
                angle: 0.0,
            },
            line([10.0, 0.0], [-10.0, 0.0]),
            line([0.0, -20.0], [0.0, 20.0]),
        ]);
        m.state.constraints.push(cad_protocol::sketch::Constraint {
            id: cad_protocol::sketch::ConstraintId(0),
            kind: cad_protocol::sketch::ConstraintKind::InternalAlignment,
            first: GeoRef {
                geo: GeoId(1),
                pos: PointPos::None,
            },
            second: Some(GeoRef {
                geo: GeoId(0),
                pos: PointPos::None,
            }),
            third: None,
            value: None,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        });
        assert!(m.is_curve_part(GeoId(1)) && !m.is_internal(GeoId(1)));
        // a power trim's stroke across both takes the upright, not the axis
        let crossed: Vec<GeoId> = stroke_crossings(&m, [5.0, -1.0], [-5.0, 1.0])
            .into_iter()
            .map(|(geo, _)| geo)
            .collect();
        assert!(crossed.contains(&GeoId(2)) && !crossed.contains(&GeoId(1)));
        // nor is what crosses it cut by it (what a curve keeps for itself is in
        // no one's way)
        let (_, cuts) = cuts_along(&m, GeoId(2)).unwrap();
        assert!(!cuts.iter().any(|c| c.2 == GeoId(1)));
    }

    #[test]
    fn trim_takes_the_piece_between_crossings() {
        let m = model(vec![
            line([0.0, 0.0], [30.0, 0.0]),
            line([10.0, -5.0], [10.0, 5.0]),
            line([20.0, -5.0], [20.0, 5.0]),
        ]);
        let t = trim_at(&m, GeoId(0), [15.0, 0.0]).unwrap();
        assert_eq!(
            t.plan,
            TrimPlan::Split {
                first: [10.0, 0.0],
                first_by: GeoId(1),
                second: [20.0, 0.0],
                second_by: GeoId(2)
            }
        );
        assert_eq!(t.removed, line([10.0, 0.0], [20.0, 0.0]));
        let t = trim_at(&m, GeoId(0), [25.0, 0.0]).unwrap();
        assert_eq!(
            t.plan,
            TrimPlan::Shorten {
                end: PointPos::End,
                to: [20.0, 0.0],
                by: GeoId(2)
            }
        );
        let t = trim_at(&m, GeoId(1), [10.0, 3.0]).unwrap();
        assert!(matches!(
            t.plan,
            TrimPlan::Shorten {
                end: PointPos::End,
                ..
            }
        ));
        let lone = model(vec![line([0.0, 0.0], [1.0, 0.0])]);
        assert_eq!(
            trim_at(&lone, GeoId(0), [0.5, 0.0]).unwrap().plan,
            TrimPlan::Delete
        );
        // a circle crossed twice opens into an arc
        let m = model(vec![
            Geometry::Circle {
                center: [0.0, 0.0],
                radius: 5.0,
            },
            line([-10.0, 0.0], [10.0, 0.0]),
        ]);
        let t = trim_at(&m, GeoId(0), [0.0, 5.0]).unwrap();
        match t.plan {
            TrimPlan::Open { from, to, .. } => {
                assert!(
                    (from - PI).abs() < 1e-9 && (to - TAU).abs() < 1e-9,
                    "{from} {to}"
                );
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            stroke_crossings(&m, [-3.0, -8.0], [-3.0, 8.0]).len(),
            2,
            "the stroke crosses the circle and the line"
        );
    }

    #[test]
    fn extend_reaches_the_next_curve() {
        let m = model(vec![
            line([0.0, 0.0], [10.0, 0.0]),
            line([20.0, -5.0], [20.0, 5.0]),
        ]);
        let x = extend_near(&m, GeoId(0), [9.0, 0.5]).unwrap();
        assert_eq!((x.pos, x.to), (PointPos::End, [20.0, 0.0]));
        assert!(
            extend_near(&m, GeoId(0), [1.0, 0.5]).is_none(),
            "nothing that way"
        );
    }

    #[test]
    fn fillets_and_chamfers_at_a_corner() {
        let mut m = model(vec![
            line([0.0, 0.0], [20.0, 0.0]),
            line([20.0, 0.0], [20.0, 15.0]),
        ]);
        assert!(
            corner_near(&m, [19.8, 0.1], 0.5).is_some(),
            "not joined, but they meet there"
        );
        assert!(corner_near(&m, [10.0, 0.1], 0.5).is_none(), "no end there");
        let mut state = m.state.clone();
        state.constraints.push(cad_protocol::sketch::Constraint {
            id: cad_protocol::sketch::ConstraintId(0),
            kind: cad_protocol::sketch::ConstraintKind::Coincident,
            first: GeoRef {
                geo: GeoId(0),
                pos: PointPos::End,
            },
            second: Some(GeoRef {
                geo: GeoId(1),
                pos: PointPos::Start,
            }),
            third: None,
            value: None,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        });
        m.set_state(state);
        let c = corner_near(&m, [19.8, 0.1], 0.5).unwrap();
        let (arc, ta, tb) = fillet(&m, &c, 4.0).unwrap();
        assert!(g::distance(ta, [16.0, 0.0]) < 1e-9 && g::distance(tb, [20.0, 4.0]) < 1e-9);
        match arc {
            Geometry::Arc { center, radius, .. } => {
                assert!(g::distance(center, [16.0, 4.0]) < 1e-9 && radius == 4.0)
            }
            other => panic!("{other:?}"),
        }
        assert!(fillet(&m, &c, 40.0).is_none(), "too big");
        let (_, ta, tb) = chamfer(&m, &c, 3.0).unwrap();
        assert!(g::distance(ta, [17.0, 0.0]) < 1e-9 && g::distance(tb, [20.0, 3.0]) < 1e-9);
    }

    #[test]
    fn mirror_move_turn_scale_and_offset() {
        assert_eq!(
            mirror_point([3.0, 1.0], [0.0, 0.0], [0.0, 1.0]),
            [-3.0, 1.0]
        );
        let arc = Geometry::Arc {
            center: [5.0, 0.0],
            radius: 1.0,
            start_angle: 0.0,
            end_angle: PI / 2.0,
        };
        match mirror(&arc, [0.0, 0.0], [0.0, 1.0]).unwrap() {
            Geometry::Arc {
                center,
                start_angle,
                end_angle,
                ..
            } => {
                assert_eq!(center, [-5.0, 0.0]);
                assert!((start_angle - PI / 2.0).abs() < 1e-9 && (end_angle - PI).abs() < 1e-9);
            }
            other => panic!("{other:?}"),
        }
        let turn = Transform::Rotate {
            about: [0.0, 0.0],
            angle: PI / 2.0,
        };
        let p = turn.point([1.0, 0.0]);
        assert!(g::distance(p, [0.0, 1.0]) < 1e-12);
        let big = Transform::Scale {
            about: [1.0, 1.0],
            factor: 2.0,
        };
        assert_eq!(big.point([2.0, 1.0]), [3.0, 1.0]);
        // an L offset outward: the corner carried round
        let m = model(vec![
            line([0.0, 0.0], [10.0, 0.0]),
            line([10.0, 0.0], [10.0, 10.0]),
        ]);
        let ch = chain(&m, GeoId(1));
        assert_eq!(ch, vec![(GeoId(0), false), (GeoId(1), false)]);
        let o: Vec<Geometry> = offset(&m, &ch, 2.0, [5.0, -3.0])
            .unwrap()
            .pieces
            .into_iter()
            .map(|p| p.geometry)
            .collect();
        assert_eq!(o[0], line([0.0, -2.0], [12.0, -2.0]));
        assert_eq!(o[1], line([12.0, -2.0], [12.0, 10.0]));
        // drawn the other way round, the same
        let m = model(vec![
            line([10.0, 0.0], [0.0, 0.0]),
            line([10.0, 0.0], [10.0, 10.0]),
        ]);
        let ch = chain(&m, GeoId(0));
        let o: Vec<Geometry> = offset(&m, &ch, 2.0, [5.0, -3.0])
            .unwrap()
            .pieces
            .into_iter()
            .map(|p| p.geometry)
            .collect();
        assert!(o.contains(&line([12.0, -2.0], [0.0, -2.0])), "{o:?}");
        assert!(o.contains(&line([12.0, -2.0], [12.0, 10.0])), "{o:?}");
    }
}
