//! 2D helpers over `Point2`. Kept tiny and dependency-free.

use cad_protocol::sketch::{Geometry, Point2, PointPos};
use cad_words::sketch::geometry as words;

pub fn sub(a: Point2, b: Point2) -> Point2 {
    [a[0] - b[0], a[1] - b[1]]
}

pub fn add(a: Point2, b: Point2) -> Point2 {
    [a[0] + b[0], a[1] + b[1]]
}

pub fn scale(a: Point2, s: f64) -> Point2 {
    [a[0] * s, a[1] * s]
}

pub fn dot(a: Point2, b: Point2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub fn length(a: Point2) -> f64 {
    dot(a, a).sqrt()
}

pub fn distance(a: Point2, b: Point2) -> f64 {
    length(sub(a, b))
}

pub fn midpoint(a: Point2, b: Point2) -> Point2 {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}

/// z of the 3D cross product.
pub fn cross(a: Point2, b: Point2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// `a` turned a quarter counter-clockwise.
pub fn perp(a: Point2) -> Point2 {
    [-a[1], a[0]]
}

/// Unit vector along `a`, or `None` for a zero vector.
pub fn normalize(a: Point2) -> Option<Point2> {
    let l = length(a);
    (l > 1e-12).then(|| scale(a, 1.0 / l))
}

/// Distance from `p` to the infinite line through `a` and `b`.
pub fn distance_to_line(p: Point2, a: Point2, b: Point2) -> f64 {
    match normalize(sub(b, a)) {
        Some(d) => cross(d, sub(p, a)).abs(),
        None => distance(p, a),
    }
}

/// Foot of the perpendicular from `p` on the infinite line through `a`, `b`.
pub fn project_on_line(p: Point2, a: Point2, b: Point2) -> Point2 {
    match normalize(sub(b, a)) {
        Some(d) => add(a, scale(d, dot(sub(p, a), d))),
        None => a,
    }
}

/// Signed angle from direction `a` to direction `b`, radians, `-pi..=pi`.
pub fn signed_angle(a: Point2, b: Point2) -> f64 {
    cross(a, b).atan2(dot(a, b))
}

/// Intersection of the infinite lines `a1-a2` and `b1-b2`, if not parallel.
pub fn intersect_lines(a1: Point2, a2: Point2, b1: Point2, b2: Point2) -> Option<Point2> {
    let r = sub(a2, a1);
    let s = sub(b2, b1);
    let den = cross(r, s);
    if den.abs() < 1e-12 * length(r).max(1e-12) * length(s).max(1e-12) {
        return None;
    }
    let t = cross(sub(b1, a1), s) / den;
    Some(add(a1, scale(r, t)))
}

/// Whether segments `a1-a2` and `b1-b2` cross or touch.
pub fn segments_intersect(a1: Point2, a2: Point2, b1: Point2, b2: Point2) -> bool {
    let d1 = cross(sub(b2, b1), sub(a1, b1));
    let d2 = cross(sub(b2, b1), sub(a2, b1));
    let d3 = cross(sub(a2, a1), sub(b1, a1));
    let d4 = cross(sub(a2, a1), sub(b2, a1));
    if ((d1 > 0.0) != (d2 > 0.0)) && ((d3 > 0.0) != (d4 > 0.0)) {
        return true;
    }
    let on = |p: Point2, a: Point2, b: Point2| distance(closest_on_segment(p, a, b).0, p) < 1e-12;
    on(a1, b1, b2) || on(a2, b1, b2) || on(b1, a1, a2) || on(b2, a1, a2)
}

/// Whether `p` is inside the polygon (even-odd rule).
pub fn point_in_polygon(p: Point2, poly: &[Point2]) -> bool {
    let mut inside = false;
    let n = poly.len();
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if p[0] < x {
                inside = !inside;
            }
        }
    }
    inside
}

/// Angle of the vector `a -> b` in radians, `-pi..=pi`.
pub fn angle(a: Point2, b: Point2) -> f64 {
    let d = sub(b, a);
    d[1].atan2(d[0])
}

/// The box round `points`, lowest corner then highest; `None` for none.
pub fn bounds_of(points: &[Point2]) -> Option<[Point2; 2]> {
    let first = *points.first()?;
    Some(points.iter().fold([first, first], |[lo, hi], p| {
        [
            [lo[0].min(p[0]), lo[1].min(p[1])],
            [hi[0].max(p[0]), hi[1].max(p[1])],
        ]
    }))
}

/// Closest point on segment `a-b` to `p`, and the parameter `t` in `0..=1`.
pub fn closest_on_segment(p: Point2, a: Point2, b: Point2) -> (Point2, f64) {
    let ab = sub(b, a);
    let len2 = dot(ab, ab);
    if len2 == 0.0 {
        return (a, 0.0);
    }
    let t = (dot(sub(p, a), ab) / len2).clamp(0.0, 1.0);
    (add(a, scale(ab, t)), t)
}

/// Point on a circle/arc closest to `p` (ignores arc extents).
pub fn closest_on_circle(p: Point2, center: Point2, radius: f64) -> Point2 {
    let d = sub(p, center);
    let len = length(d);
    if len == 0.0 {
        return add(center, [radius, 0.0]);
    }
    add(center, scale(d, radius / len))
}

/// A named point of a geometry, or `None` if that geometry has no such point.
pub fn point_of(geometry: &Geometry, pos: PointPos) -> Option<Point2> {
    match (geometry, pos) {
        (Geometry::Point { at }, PointPos::Start | PointPos::Mid | PointPos::None) => Some(*at),
        (Geometry::Line { start, .. }, PointPos::Start) => Some(*start),
        (Geometry::Line { end, .. }, PointPos::End) => Some(*end),
        (Geometry::Line { start, end }, PointPos::Mid) => Some(midpoint(*start, *end)),
        (Geometry::Circle { center, .. }, PointPos::Mid) => Some(*center),
        (Geometry::Arc { center, .. }, PointPos::Mid) => Some(*center),
        (
            Geometry::Arc {
                center,
                radius,
                start_angle,
                ..
            },
            PointPos::Start,
        ) => Some(add(
            *center,
            [radius * start_angle.cos(), radius * start_angle.sin()],
        )),
        (
            Geometry::Arc {
                center,
                radius,
                end_angle,
                ..
            },
            PointPos::End,
        ) => Some(add(
            *center,
            [radius * end_angle.cos(), radius * end_angle.sin()],
        )),
        (
            Geometry::Ellipse { center, .. } | Geometry::EllipticalArc { center, .. },
            PointPos::Mid,
        ) => Some(*center),
        (Geometry::EllipticalArc { .. }, PointPos::Start | PointPos::End) => {
            let (frame, t0, t1) = crate::ellipse::Frame::of(geometry)?;
            Some(frame.point(if pos == PointPos::Start { t0 } else { t1 }))
        }
        (Geometry::BSpline { poles, .. }, PointPos::Start) => poles.first().copied(),
        (Geometry::BSpline { poles, .. }, PointPos::End) => poles.last().copied(),
        _ => None,
    }
}

/// Lengths and radii below this (mm) are a point, not a curve.
pub const DEGENERATE: f64 = 1e-6;

/// The furthest a curve's ends, centre, control points or radii went between
/// `a` and `b`, the same curve at two times; infinite where they are not two
/// states of one curve.
pub fn moved(a: &Geometry, b: &Geometry) -> f64 {
    let far = |p: &[Point2], q: &[Point2]| {
        if p.len() != q.len() {
            return f64::INFINITY;
        }
        p.iter()
            .zip(q)
            .map(|(p, q)| distance(*p, *q))
            .fold(0.0, f64::max)
    };
    match (a, b) {
        (Geometry::BSpline { poles: p, .. }, Geometry::BSpline { poles: q, .. }) => far(p, q),
        (
            Geometry::Circle {
                center: c,
                radius: r,
            },
            Geometry::Circle {
                center: d,
                radius: s,
            },
        ) => distance(*c, *d).max((r - s).abs()),
        (
            Geometry::Ellipse {
                center: c,
                major_radius: a1,
                minor_radius: b1,
                angle: t1,
            },
            Geometry::Ellipse {
                center: d,
                major_radius: a2,
                minor_radius: b2,
                angle: t2,
            },
        ) => distance(*c, *d)
            .max((a1 - a2).abs())
            .max((b1 - b2).abs())
            .max(a1 * (t1 - t2).sin().abs()),
        _ if std::mem::discriminant(a) == std::mem::discriminant(b) => {
            [PointPos::Start, PointPos::End, PointPos::Mid]
                .into_iter()
                .filter_map(|pos| Some(distance(point_of(a, pos)?, point_of(b, pos)?)))
                .fold(0.0, f64::max)
        }
        _ => f64::INFINITY,
    }
}

/// What kind of curve `geometry` is when it has shrunk to a point (a line
/// with equal ends, a circle or arc with no radius), for a message.
/// Whether `a` and `b` are the same curve (or point), whichever way round
/// they run, to within `tol`. An arc runs counter-clockwise from its start
/// to its end, so two arcs are the same only start to start: with their
/// ends swapped they are the two halves of a circle.
pub fn same_curve(a: &Geometry, b: &Geometry, tol: f64) -> bool {
    let near = |p: Point2, q: Point2| distance(p, q) <= tol;
    let ends = |g: &Geometry| (point_of(g, PointPos::Start), point_of(g, PointPos::End));
    let same_ends = || match (ends(a), ends(b)) {
        ((Some(a0), Some(a1)), (Some(b0), Some(b1))) => {
            (near(a0, b0) && near(a1, b1)) || (near(a0, b1) && near(a1, b0))
        }
        _ => false,
    };
    let same_run = || match (ends(a), ends(b)) {
        ((Some(a0), Some(a1)), (Some(b0), Some(b1))) => near(a0, b0) && near(a1, b1),
        _ => false,
    };
    match (a, b) {
        (Geometry::Point { at: p }, Geometry::Point { at: q }) => near(*p, *q),
        (Geometry::Line { .. }, Geometry::Line { .. }) => same_ends(),
        (
            Geometry::Circle {
                center: c,
                radius: r,
            },
            Geometry::Circle {
                center: d,
                radius: s,
            },
        ) => near(*c, *d) && (r - s).abs() <= tol,
        (
            Geometry::Arc {
                center: c,
                radius: r,
                ..
            },
            Geometry::Arc {
                center: d,
                radius: s,
                ..
            },
        ) => near(*c, *d) && (r - s).abs() <= tol && same_run(),
        // an ellipse's axis either way round
        (
            Geometry::Ellipse {
                center: c,
                major_radius: a0,
                minor_radius: b0,
                angle: t0,
            }
            | Geometry::EllipticalArc {
                center: c,
                major_radius: a0,
                minor_radius: b0,
                angle: t0,
                ..
            },
            Geometry::Ellipse {
                center: d,
                major_radius: a1,
                minor_radius: b1,
                angle: t1,
            }
            | Geometry::EllipticalArc {
                center: d,
                major_radius: a1,
                minor_radius: b1,
                angle: t1,
                ..
            },
        ) if std::mem::discriminant(a) == std::mem::discriminant(b) => {
            let turn = (t0 - t1) / std::f64::consts::PI;
            near(*c, *d)
                && (a0 - a1).abs() <= tol
                && (b0 - b1).abs() <= tol
                && (turn - turn.round()).abs() * a0.max(*a1) <= tol
                && (matches!(a, Geometry::Ellipse { .. }) || same_run())
        }
        // the same control points and weights, either way round
        (
            Geometry::BSpline {
                poles: p,
                weights: w,
                degree: m,
                ..
            },
            Geometry::BSpline {
                poles: q,
                weights: v,
                degree: n,
                ..
            },
        ) if m == n && p.len() == q.len() => {
            let weight = |w: &[f64], i: usize| w.get(i).copied().unwrap_or(1.0);
            let along = |rev: bool| {
                (0..p.len()).all(|i| {
                    let j = if rev { p.len() - 1 - i } else { i };
                    near(p[i], q[j]) && (weight(w, i) - weight(v, j)).abs() <= tol
                })
            };
            along(false) || along(true)
        }
        _ => false,
    }
}

pub fn degenerate(geometry: &Geometry) -> Option<&'static str> {
    match geometry {
        Geometry::Line { start, end } => {
            (distance(*start, *end) < DEGENERATE).then_some(words::LINE.text())
        }
        Geometry::Circle { radius, .. } => {
            (radius.abs() < DEGENERATE).then_some(words::CIRCLE.text())
        }
        Geometry::Arc { radius, .. } => (radius.abs() < DEGENERATE).then_some(words::ARC.text()),
        Geometry::Ellipse { minor_radius, .. } | Geometry::EllipticalArc { minor_radius, .. } => {
            (minor_radius.abs() < DEGENERATE).then_some(words::ELLIPSE.text())
        }
        _ => None,
    }
}

/// Distance from `p` to the curve (not its control points).
pub fn distance_to_curve(p: Point2, geometry: &Geometry) -> f64 {
    match geometry {
        Geometry::Point { at } => distance(p, *at),
        Geometry::Line { start, end } => distance(p, closest_on_segment(p, *start, *end).0),
        Geometry::Circle { center, radius } => (distance(p, *center) - radius).abs(),
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            let a = angle(*center, p);
            if angle_in_arc(a, *start_angle, *end_angle) {
                (distance(p, *center) - radius).abs()
            } else {
                // an arc has both ends
                let s = point_of(geometry, PointPos::Start).expect("an arc's start");
                let e = point_of(geometry, PointPos::End).expect("an arc's end");
                distance(p, s).min(distance(p, e))
            }
        }
        Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. } => {
            crate::ellipse::distance_to(p, geometry)
        }
        Geometry::BSpline { .. } => {
            distance(p, closest_on_polyline(p, &crate::spline::points(geometry)))
        }
    }
}

/// Points along a curve, fine enough to light it in the view (a sketch's
/// overlapping curves on its card); a point is itself.
pub fn polyline(geometry: &Geometry) -> Vec<Point2> {
    let round = |center: Point2, radius: f64, from: f64, sweep: f64| {
        let n = ((sweep.abs() / (std::f64::consts::TAU / 96.0)).ceil() as usize).max(2);
        (0..=n)
            .map(|i| {
                let a = from + sweep * i as f64 / n as f64;
                [center[0] + radius * a.cos(), center[1] + radius * a.sin()]
            })
            .collect()
    };
    match geometry {
        Geometry::Point { at } => vec![*at],
        Geometry::Line { start, end } => vec![*start, *end],
        Geometry::Circle { center, radius } => round(*center, *radius, 0.0, std::f64::consts::TAU),
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => round(
            *center,
            *radius,
            *start_angle,
            (end_angle - start_angle).rem_euclid(std::f64::consts::TAU),
        ),
        Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. } => {
            crate::ellipse::points(geometry, std::f64::consts::TAU / 96.0)
        }
        Geometry::BSpline { .. } => crate::spline::points(geometry),
    }
}

/// Distance from `p` to the curve when within `reach`, else None. A
/// B-spline lies in the box of its control points (its weights
/// positive), so one whose box is out of reach is not sampled: every
/// pointer move asks this of every curve under a sketch, a part's splines
/// too.
pub fn distance_within(p: Point2, geometry: &Geometry, reach: f64) -> Option<f64> {
    if let Geometry::BSpline { poles, .. } = geometry {
        let far = |axis: usize| {
            let (lo, hi) = poles
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| {
                    (lo.min(q[axis]), hi.max(q[axis]))
                });
            p[axis] < lo - reach || p[axis] > hi + reach
        };
        if far(0) || far(1) {
            return None;
        }
    }
    let d = distance_to_curve(p, geometry);
    (d <= reach).then_some(d)
}

/// The point of the polyline through `points` closest to `p` (`p` itself
/// when there are no points).
pub fn closest_on_polyline(p: Point2, points: &[Point2]) -> Point2 {
    match points {
        [] => p,
        [only] => *only,
        _ => points
            .windows(2)
            .map(|w| closest_on_segment(p, w[0], w[1]).0)
            .min_by(|a, b| distance(p, *a).total_cmp(&distance(p, *b)))
            .unwrap_or(points[0]),
    }
}

/// The circle through three points, as centre and radius; `None` when
/// they are in line (or two coincide).
pub fn circle_through(a: Point2, b: Point2, c: Point2) -> Option<(Point2, f64)> {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let d = 2.0 * cross(ab, ac);
    // In line when the third point is this close to the line through the
    // other two, relative to how far apart they are.
    let scale = length(ab).max(length(ac)).max(1e-12);
    if d.abs() <= 1e-9 * scale * scale {
        return None;
    }
    let (ab2, ac2) = (dot(ab, ab), dot(ac, ac));
    let center = [
        a[0] + (ac[1] * ab2 - ab[1] * ac2) / d,
        a[1] + (ab[0] * ac2 - ac[0] * ab2) / d,
    ];
    Some((center, distance(center, a)))
}

/// The arc from `start` to `end` through `through`, counter-clockwise as
/// the protocol has arcs, and whether it runs from `end` to `start` (the
/// clicks went clockwise). `None` when the points are in line.
pub fn arc_through(start: Point2, end: Point2, through: Point2) -> Option<(Geometry, bool)> {
    if distance(start, end) < DEGENERATE {
        return None;
    }
    let (center, radius) = circle_through(start, end, through)?;
    let (a0, a1, am) = (
        angle(center, start),
        angle(center, end),
        angle(center, through),
    );
    let reversed = !angle_in_arc(am, a0, a1);
    let (from, to) = if reversed { (a1, a0) } else { (a0, a1) };
    Some((ccw_arc(center, radius, from, to), reversed))
}

/// The arc of radius `radius` from `start` to `end` (either way round)
/// that passes nearest `near`, as [`arc_through`] returns it. A radius
/// under half the chord is taken as half the chord (a half circle).
pub fn arc_with_radius(
    start: Point2,
    end: Point2,
    radius: f64,
    near: Point2,
) -> Option<(Geometry, bool)> {
    let chord = distance(start, end);
    if chord < DEGENERATE {
        return None;
    }
    let r = radius.max(chord / 2.0);
    let h = (r * r - chord * chord / 4.0).max(0.0).sqrt();
    let mid = midpoint(start, end);
    let n = perp(normalize(sub(end, start))?);
    [add(mid, scale(n, h)), sub(mid, scale(n, h))]
        .into_iter()
        .flat_map(|c| {
            let (a0, a1) = (angle(c, start), angle(c, end));
            [
                (ccw_arc(c, r, a0, a1), false),
                (ccw_arc(c, r, a1, a0), true),
            ]
        })
        .min_by(|x, y| distance_to_curve(near, &x.0).total_cmp(&distance_to_curve(near, &y.0)))
}

/// A counter-clockwise arc with `end_angle` after `start_angle`.
fn ccw_arc(center: Point2, radius: f64, from: f64, to: f64) -> Geometry {
    let tau = std::f64::consts::TAU;
    let mut end = to;
    while end <= from {
        end += tau;
    }
    while end - from > tau {
        end -= tau;
    }
    Geometry::Arc {
        center,
        radius,
        start_angle: from,
        end_angle: end,
    }
}

/// Whether angle `a` lies on the CCW arc from `start` to `end` (radians).
pub fn angle_in_arc(a: f64, start: f64, end: f64) -> bool {
    let tau = std::f64::consts::TAU;
    let norm = |x: f64| ((x % tau) + tau) % tau;
    let a = norm(a - start);
    let span = norm(end - start);
    a <= span || span == 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_curve_either_way_round() {
        let l = |a, b| Geometry::Line { start: a, end: b };
        assert!(same_curve(
            &l([0.0, 0.0], [1.0, 0.0]),
            &l([1.0, 0.0], [0.0, 0.0]),
            1e-9
        ));
        assert!(!same_curve(
            &l([0.0, 0.0], [1.0, 0.0]),
            &l([0.0, 0.0], [2.0, 0.0]),
            1e-9
        ));
        let arc = |s: f64, e: f64| Geometry::Arc {
            center: [0.0, 0.0],
            radius: 1.0,
            start_angle: s,
            end_angle: e,
        };
        assert!(same_curve(&arc(0.0, 1.0), &arc(0.0, 1.0), 1e-9));
        assert!(!same_curve(&arc(0.0, 1.0), &arc(1.0, 2.0), 1e-9));
        // the two halves of a circle share their ends, swapped
        let pi = std::f64::consts::PI;
        assert!(!same_curve(&arc(0.0, pi), &arc(pi, 2.0 * pi), 1e-9));
        // an ellipse's axis is the same line pointing the other way
        let ellipse = |angle: f64| Geometry::Ellipse {
            center: [1.0, 2.0],
            major_radius: 6.0,
            minor_radius: 3.0,
            angle,
        };
        assert!(same_curve(&ellipse(0.3), &ellipse(0.3 + pi), 1e-9));
        assert!(!same_curve(&ellipse(0.3), &ellipse(0.3 + pi / 2.0), 1e-9));
        let spline = |poles: Vec<Point2>| Geometry::BSpline {
            poles,
            weights: vec![],
            knots: vec![0.0, 1.0],
            multiplicities: vec![3, 3],
            degree: 2,
            periodic: false,
        };
        let poles = vec![[0.0, 0.0], [5.0, 9.0], [10.0, 0.0]];
        let back: Vec<Point2> = poles.iter().rev().copied().collect();
        assert!(same_curve(&spline(poles.clone()), &spline(back), 1e-9));
        assert!(!same_curve(
            &spline(poles),
            &spline(vec![[0.0, 0.0], [5.0, 8.0], [10.0, 0.0]]),
            1e-9
        ));
        assert!(!same_curve(&ellipse(0.0), &spline(vec![]), 1e-9));
    }

    #[test]
    fn a_spline_out_of_reach_is_not_sampled_and_one_in_reach_is_exact() {
        let spline = Geometry::BSpline {
            poles: vec![[0.0, 0.0], [5.0, 10.0], [10.0, 0.0]],
            weights: vec![],
            knots: vec![0.0, 1.0],
            multiplicities: vec![3, 3],
            degree: 2,
            periodic: false,
        };
        assert_eq!(distance_within([30.0, 5.0], &spline, 1.0), None);
        let near = [5.0, 5.4];
        let d = distance_to_curve(near, &spline);
        assert!(d < 1.0);
        assert_eq!(distance_within(near, &spline, 1.0), Some(d));
        // in its box, but out of reach of the curve
        assert_eq!(distance_within([5.0, 9.0], &spline, 1.0), None);
    }

    #[test]
    fn three_points_make_the_arc_through_them_either_way_round() {
        let near = |p: Point2, q: Point2| distance(p, q) < 1e-9;
        // Counter-clockwise clicks: start stays the start.
        let (arc, reversed) = arc_through([10.0, 0.0], [-10.0, 0.0], [0.0, 10.0]).unwrap();
        assert!(!reversed);
        assert!(near(point_of(&arc, PointPos::Mid).unwrap(), [0.0, 0.0]));
        assert!(near(point_of(&arc, PointPos::Start).unwrap(), [10.0, 0.0]));
        assert!(near(point_of(&arc, PointPos::End).unwrap(), [-10.0, 0.0]));
        assert!(distance_to_curve([0.0, 10.0], &arc) < 1e-9);
        assert!(
            distance_to_curve([0.0, -10.0], &arc) > 1.0,
            "not the lower half"
        );
        // The same ends through the bottom: drawn the other way round.
        let (arc, reversed) = arc_through([10.0, 0.0], [-10.0, 0.0], [0.0, -10.0]).unwrap();
        assert!(reversed);
        assert!(near(point_of(&arc, PointPos::Start).unwrap(), [-10.0, 0.0]));
        assert!(distance_to_curve([0.0, -10.0], &arc) < 1e-9);
        // A major arc: the through point beyond the centre.
        let (arc, _) = arc_through([10.0, 0.0], [0.0, 10.0], [-10.0, 0.0]).unwrap();
        let Geometry::Arc {
            start_angle,
            end_angle,
            ..
        } = arc
        else {
            panic!()
        };
        assert!(end_angle - start_angle > std::f64::consts::PI);
        assert!(end_angle > start_angle);
        // In line: none.
        assert!(arc_through([0.0, 0.0], [10.0, 0.0], [5.0, 0.0]).is_none());
        assert!(arc_through([0.0, 0.0], [0.0, 0.0], [5.0, 3.0]).is_none());
        assert!(circle_through([0.0, 0.0], [10.0, 0.0], [20.0, 0.0]).is_none());
    }

    #[test]
    fn a_radius_and_a_cursor_pick_one_of_four_arcs() {
        let (s, e) = ([-6.0, 0.0], [6.0, 0.0]);
        let check = |near: Point2, minor: bool| {
            let (arc, _) = arc_with_radius(s, e, 10.0, near).unwrap();
            let Geometry::Arc {
                radius,
                start_angle,
                end_angle,
                ..
            } = arc
            else {
                panic!()
            };
            assert!((radius - 10.0).abs() < 1e-9);
            assert_eq!(
                end_angle - start_angle < std::f64::consts::PI,
                minor,
                "{near:?}"
            );
            let ends = [
                point_of(&arc, PointPos::Start).unwrap(),
                point_of(&arc, PointPos::End).unwrap(),
            ];
            assert!(ends.iter().any(|p| distance(*p, s) < 1e-9));
            assert!(ends.iter().any(|p| distance(*p, e) < 1e-9));
            arc
        };
        // A shallow bulge up, a shallow bulge down, and the big ones.
        let up = check([0.0, 2.0], true);
        assert!(distance_to_curve([0.0, 2.0], &up) < 0.1);
        check([0.0, -2.0], true);
        let big = check([0.0, 18.0], false);
        assert!(distance_to_curve([0.0, 18.0], &big) < 0.1);
        // Too small a radius: a half circle.
        let (half, _) = arc_with_radius(s, e, 1.0, [0.0, 5.0]).unwrap();
        assert!(matches!(half, Geometry::Arc { radius, .. } if (radius - 6.0).abs() < 1e-9));
    }

    #[test]
    fn segment_distance() {
        let line = Geometry::Line {
            start: [0.0, 0.0],
            end: [10.0, 0.0],
        };
        assert!((distance_to_curve([5.0, 3.0], &line) - 3.0).abs() < 1e-9);
        assert!((distance_to_curve([-4.0, 3.0], &line) - 5.0).abs() < 1e-9);
    }

    #[test]
    fn arc_points_and_membership() {
        let arc = Geometry::Arc {
            center: [0.0, 0.0],
            radius: 2.0,
            start_angle: 0.0,
            end_angle: std::f64::consts::FRAC_PI_2,
        };
        let e = point_of(&arc, PointPos::End).unwrap();
        assert!((e[0]).abs() < 1e-9 && (e[1] - 2.0).abs() < 1e-9);
        assert!(angle_in_arc(0.5, 0.0, 1.0));
        assert!(!angle_in_arc(2.0, 0.0, 1.0));
        assert!(angle_in_arc(-0.1, -0.5, 0.5));
    }

    #[test]
    fn lines_and_polygons() {
        assert!((distance_to_line([3.0, 4.0], [0.0, 0.0], [1.0, 0.0]) - 4.0).abs() < 1e-12);
        assert_eq!(
            project_on_line([3.0, 4.0], [0.0, 0.0], [2.0, 0.0]),
            [3.0, 0.0]
        );
        let x = intersect_lines([0.0, 0.0], [1.0, 1.0], [0.0, 2.0], [2.0, 0.0]).unwrap();
        assert!((x[0] - 1.0).abs() < 1e-12 && (x[1] - 1.0).abs() < 1e-12);
        assert!(intersect_lines([0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]).is_none());
        assert!(segments_intersect(
            [0.0, 0.0],
            [2.0, 2.0],
            [0.0, 2.0],
            [2.0, 0.0]
        ));
        assert!(!segments_intersect(
            [0.0, 0.0],
            [1.0, 0.0],
            [0.0, 1.0],
            [1.0, 1.0]
        ));
        let square = [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]];
        assert!(point_in_polygon([1.0, 1.0], &square));
        assert!(!point_in_polygon([3.0, 1.0], &square));
        assert!((signed_angle([1.0, 0.0], [0.0, 1.0]) - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    }
}
