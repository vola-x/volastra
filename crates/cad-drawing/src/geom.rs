//! Plane geometry for drawings: points, bounds, curve flattening, distances
//! and clipping. Two frames meet here: a view's frame (millimetres of the
//! model, y up, what `drawing.project` returns) and the sheet (paper
//! millimetres, y down, what the display list and every export use).
//! [`ViewXform`] maps one to the other.

use cad_protocol::methods::drawing::Curve2;
use std::f64::consts::{PI, TAU};

pub type P2 = [f64; 2];

pub fn add(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}

pub fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

pub fn mul(a: P2, k: f64) -> P2 {
    [a[0] * k, a[1] * k]
}

pub fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// The z of the 3D cross product: positive when `b` is counter-clockwise
/// of `a` (in a y-up frame).
pub fn cross(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

pub fn len(a: P2) -> f64 {
    a[0].hypot(a[1])
}

pub fn dist(a: P2, b: P2) -> f64 {
    len(sub(a, b))
}

/// `a` scaled to unit length; `[1, 0]` for a zero vector.
pub fn norm(a: P2) -> P2 {
    let l = len(a);
    if l < 1e-12 {
        [1.0, 0.0]
    } else {
        mul(a, 1.0 / l)
    }
}

/// `a` turned a quarter counter-clockwise (in a y-up frame).
pub fn perp(a: P2) -> P2 {
    [-a[1], a[0]]
}

pub fn lerp(a: P2, b: P2, t: f64) -> P2 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

pub fn mid(a: P2, b: P2) -> P2 {
    lerp(a, b, 0.5)
}

pub fn rotate(a: P2, angle: f64) -> P2 {
    let (s, c) = angle.sin_cos();
    [a[0] * c - a[1] * s, a[0] * s + a[1] * c]
}

pub fn polar(center: P2, radius: f64, angle: f64) -> P2 {
    [
        center[0] + radius * angle.cos(),
        center[1] + radius * angle.sin(),
    ]
}

/// An angle brought into `[0, 2π)`.
pub fn wrap(a: f64) -> f64 {
    let r = a.rem_euclid(TAU);
    if r >= TAU { 0.0 } else { r }
}

/// An angle brought into `[-π, π)`: how far round, either way.
pub fn wrap_pi(a: f64) -> f64 {
    wrap(a + std::f64::consts::PI) - std::f64::consts::PI
}

/// The counter-clockwise sweep from `start` to `end`, in `(0, 2π]`.
pub fn sweep(start: f64, end: f64) -> f64 {
    let s = wrap(end - start);
    if s < 1e-12 { TAU } else { s }
}

/// Whether `angle` lies on the counter-clockwise arc from `start` to `end`.
pub fn angle_on_arc(angle: f64, start: f64, end: f64) -> bool {
    wrap(angle - start) <= sweep(start, end) + 1e-9
}

/// Axis-aligned bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: P2,
    pub max: P2,
}

impl Bounds {
    pub const EMPTY: Bounds = Bounds {
        min: [f64::INFINITY, f64::INFINITY],
        max: [f64::NEG_INFINITY, f64::NEG_INFINITY],
    };

    pub fn new(a: P2, b: P2) -> Self {
        Bounds {
            min: [a[0].min(b[0]), a[1].min(b[1])],
            max: [a[0].max(b[0]), a[1].max(b[1])],
        }
    }

    pub fn of(points: impl IntoIterator<Item = P2>) -> Self {
        let mut b = Bounds::EMPTY;
        for p in points {
            b.add(p);
        }
        b
    }

    pub fn is_empty(&self) -> bool {
        self.min[0] > self.max[0] || self.min[1] > self.max[1]
    }

    pub fn add(&mut self, p: P2) {
        self.min = [self.min[0].min(p[0]), self.min[1].min(p[1])];
        self.max = [self.max[0].max(p[0]), self.max[1].max(p[1])];
    }

    pub fn union(&self, o: &Bounds) -> Bounds {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        Bounds {
            min: [self.min[0].min(o.min[0]), self.min[1].min(o.min[1])],
            max: [self.max[0].max(o.max[0]), self.max[1].max(o.max[1])],
        }
    }

    pub fn inflate(&self, d: f64) -> Bounds {
        Bounds {
            min: [self.min[0] - d, self.min[1] - d],
            max: [self.max[0] + d, self.max[1] + d],
        }
    }

    pub fn contains(&self, p: P2) -> bool {
        p[0] >= self.min[0] && p[0] <= self.max[0] && p[1] >= self.min[1] && p[1] <= self.max[1]
    }

    pub fn intersects(&self, o: &Bounds) -> bool {
        !(o.min[0] > self.max[0]
            || o.max[0] < self.min[0]
            || o.min[1] > self.max[1]
            || o.max[1] < self.min[1])
    }

    pub fn center(&self) -> P2 {
        mid(self.min, self.max)
    }

    pub fn size(&self) -> P2 {
        if self.is_empty() {
            [0.0, 0.0]
        } else {
            sub(self.max, self.min)
        }
    }

    pub fn corners(&self) -> [P2; 4] {
        [
            self.min,
            [self.max[0], self.min[1]],
            self.max,
            [self.min[0], self.max[1]],
        ]
    }
}

/// Where a view's frame sits on the sheet: the model origin's place in
/// sheet millimetres, the view's scale, and how far it is turned on the
/// sheet, radians counter-clockwise: what is drawn in it,
/// its sketch, its annotations and the lines of the views cut from it, all
/// in its frame, turn with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewXform {
    pub origin: P2,
    pub scale: f64,
    pub turn: f64,
}

impl ViewXform {
    /// A point of the view's frame turned as the view is.
    fn turned(&self, p: P2, turn: f64) -> P2 {
        if turn == 0.0 {
            return p;
        }
        let (s, c) = turn.sin_cos();
        [c * p[0] - s * p[1], s * p[0] + c * p[1]]
    }

    pub fn to_sheet(&self, p: P2) -> P2 {
        let q = self.turned(p, self.turn);
        [
            self.origin[0] + q[0] * self.scale,
            self.origin[1] - q[1] * self.scale,
        ]
    }

    pub fn to_view(&self, s: P2) -> P2 {
        let q = [
            (s[0] - self.origin[0]) / self.scale,
            (self.origin[1] - s[1]) / self.scale,
        ];
        self.turned(q, -self.turn)
    }

    /// A view direction on the sheet (turned, y flips).
    pub fn dir_to_sheet(&self, d: P2) -> P2 {
        let q = self.turned(d, self.turn);
        [q[0], -q[1]]
    }

    /// An angle in the view (counter-clockwise from its x) as one on the
    /// sheet, where y runs down: turned, then negated.
    pub fn angle_to_sheet(&self, a: f64) -> f64 {
        -(a + self.turn)
    }

    pub fn bounds_to_sheet(&self, b: &Bounds) -> Bounds {
        if b.is_empty() {
            return *b;
        }
        let corners =
            [b.min, [b.max[0], b.min[1]], b.max, [b.min[0], b.max[1]]].map(|p| self.to_sheet(p));
        corners
            .iter()
            .fold(Bounds::EMPTY, |acc, p| acc.union(&Bounds::new(*p, *p)))
    }
}

/// How many segments an arc of `radius` sweeping `angle` needs so its
/// chords stay within `tol` of it.
pub fn arc_segments(radius: f64, angle: f64, tol: f64) -> usize {
    if radius <= tol {
        return 4.max((angle / (PI / 4.0)).ceil() as usize);
    }
    let step = 2.0 * (1.0 - tol / radius).clamp(-1.0, 1.0).acos();
    let n = (angle.abs() / step.max(1e-3)).ceil() as usize;
    n.clamp(2, 4096)
}

/// Points along an arc, both ends included.
pub fn arc_points(center: P2, radius: f64, start: f64, sweep: f64, tol: f64) -> Vec<P2> {
    let n = arc_segments(radius, sweep, tol);
    (0..=n)
        .map(|i| polar(center, radius, start + sweep * i as f64 / n as f64))
        .collect()
}

fn ellipse_point(center: P2, major: f64, minor: f64, rotation: f64, t: f64) -> P2 {
    add(center, rotate([major * t.cos(), minor * t.sin()], rotation))
}

/// A curve as a polyline within `tol` (millimetres of whatever frame the
/// curve is in). Closed curves repeat their first point at the end.
pub fn flatten(curve: &Curve2, tol: f64) -> Vec<P2> {
    match curve {
        Curve2::Line { start, end } => vec![*start, *end],
        Curve2::Circle { center, radius } => arc_points(*center, *radius, 0.0, TAU, tol),
        Curve2::Arc {
            center,
            radius,
            start,
            end,
        } => arc_points(*center, *radius, *start, sweep(*start, *end), tol),
        Curve2::Ellipse {
            center,
            major,
            minor,
            rotation,
        } => {
            let n = arc_segments(*major, TAU, tol);
            (0..=n)
                .map(|i| {
                    ellipse_point(
                        *center,
                        *major,
                        *minor,
                        *rotation,
                        TAU * i as f64 / n as f64,
                    )
                })
                .collect()
        }
        Curve2::EllipticArc {
            center,
            major,
            minor,
            rotation,
            start,
            end,
        } => {
            let s = sweep(*start, *end);
            let n = arc_segments(*major, s, tol);
            (0..=n)
                .map(|i| {
                    ellipse_point(
                        *center,
                        *major,
                        *minor,
                        *rotation,
                        start + s * i as f64 / n as f64,
                    )
                })
                .collect()
        }
        Curve2::Polyline { points } => points.clone(),
    }
}

/// A loop of curves as one closed ring, to `tol`: each piece turned to run
/// on from the one before it. A section region's arcs keep their own
/// counter-clockwise direction, whichever way the loop goes round;
/// joined as they come, the ring jumps to an arc's far
/// end and back, and its hatching strays outside the cut.
pub fn ring(curves: &[Curve2], tol: f64) -> Vec<P2> {
    let mut pieces: Vec<Vec<P2>> = curves
        .iter()
        .map(|c| flatten(c, tol))
        .filter(|p| !p.is_empty())
        .collect();
    // how far a piece's end is from the nearer end of another
    let reach = |p: P2, to: &[P2]| dist(p, to[0]).min(dist(p, to[to.len() - 1]));
    if pieces.len() > 1 {
        let (a, b) = (pieces[0][0], pieces[0][pieces[0].len() - 1]);
        if reach(a, &pieces[1]) < reach(b, &pieces[1]) {
            pieces[0].reverse();
        }
    }
    let mut out: Vec<P2> = Vec::new();
    for mut p in pieces {
        if let Some(&end) = out.last()
            && dist(end, p[p.len() - 1]) < dist(end, p[0])
        {
            p.reverse();
        }
        out.extend(p);
    }
    out
}

/// The bounds of a curve (from its polyline, to `tol`).
pub fn curve_bounds(curve: &Curve2) -> Bounds {
    match curve {
        Curve2::Circle { center, radius } => Bounds::new(
            [center[0] - radius, center[1] - radius],
            [center[0] + radius, center[1] + radius],
        ),
        _ => Bounds::of(flatten(curve, 0.05)),
    }
}

/// The curve's two ends (a closed curve: its start twice).
pub fn curve_ends(curve: &Curve2) -> (P2, P2) {
    match curve {
        Curve2::Line { start, end } => (*start, *end),
        Curve2::Arc {
            center,
            radius,
            start,
            end,
        } => (
            polar(*center, *radius, *start),
            polar(*center, *radius, *end),
        ),
        Curve2::Circle { center, radius } => {
            let p = polar(*center, *radius, 0.0);
            (p, p)
        }
        Curve2::Ellipse {
            center,
            major,
            minor,
            rotation,
        } => {
            let p = ellipse_point(*center, *major, *minor, *rotation, 0.0);
            (p, p)
        }
        Curve2::EllipticArc {
            center,
            major,
            minor,
            rotation,
            start,
            end,
        } => (
            ellipse_point(*center, *major, *minor, *rotation, *start),
            ellipse_point(*center, *major, *minor, *rotation, *end),
        ),
        Curve2::Polyline { points } => (
            points.first().copied().unwrap_or([0.0, 0.0]),
            points.last().copied().unwrap_or([0.0, 0.0]),
        ),
    }
}

/// The closest point of segment `a`-`b` to `p`, and its parameter.
pub fn closest_on_segment(p: P2, a: P2, b: P2) -> (P2, f64) {
    let ab = sub(b, a);
    let l2 = dot(ab, ab);
    if l2 < 1e-24 {
        return (a, 0.0);
    }
    let t = (dot(sub(p, a), ab) / l2).clamp(0.0, 1.0);
    (lerp(a, b, t), t)
}

pub fn dist_to_segment(p: P2, a: P2, b: P2) -> f64 {
    dist(p, closest_on_segment(p, a, b).0)
}

pub fn dist_to_polyline(p: P2, pts: &[P2]) -> f64 {
    match pts {
        [] => f64::INFINITY,
        [only] => dist(p, *only),
        _ => pts
            .windows(2)
            .map(|w| dist_to_segment(p, w[0], w[1]))
            .fold(f64::INFINITY, f64::min),
    }
}

/// Where segments `a`-`b` and `c`-`d` cross, if they do.
pub fn segment_intersection(a: P2, b: P2, c: P2, d: P2) -> Option<P2> {
    let r = sub(b, a);
    let s = sub(d, c);
    let den = cross(r, s);
    if den.abs() < 1e-15 {
        return None;
    }
    let t = cross(sub(c, a), s) / den;
    let u = cross(sub(c, a), r) / den;
    ((-1e-12..=1.0 + 1e-12).contains(&t) && (-1e-12..=1.0 + 1e-12).contains(&u))
        .then(|| lerp(a, b, t))
}

/// Where the infinite lines through `a`-`b` and `c`-`d` meet.
pub fn line_intersection(a: P2, b: P2, c: P2, d: P2) -> Option<P2> {
    let r = sub(b, a);
    let s = sub(d, c);
    let den = cross(r, s);
    if den.abs() < 1e-15 {
        return None;
    }
    let t = cross(sub(c, a), s) / den;
    Some(add(a, mul(r, t)))
}

/// A closed ring cut to a circle, itself drawn to `tol`: what a detail view
/// shows of a cut region. Where the circle leaves several pieces they stay
/// one ring, joined along the circle there and back, which even-odd filling
/// and hatching pass over. Empty where the ring is outside.
pub fn clip_ring_to_circle(ring: &[P2], center: P2, radius: f64, tol: f64) -> Vec<P2> {
    let around = Bounds::new(center, center).inflate(radius);
    if ring.len() < 3 || !Bounds::of(ring.iter().copied()).intersects(&around) {
        return Vec::new();
    }
    if ring.iter().all(|p| dist(*p, center) <= radius) {
        return ring.to_vec();
    }
    // against each side of the circle's polygon in turn
    let circle = arc_points(center, radius, 0.0, TAU, tol);
    let mut out = ring.to_vec();
    for side in circle.windows(2) {
        let along = sub(side[1], side[0]);
        // how far inside the side, the circle being counter-clockwise
        let within = |p: P2| {
            let q = sub(p, side[0]);
            along[0] * q[1] - along[1] * q[0]
        };
        if out.iter().all(|p| within(*p) >= 0.0) {
            continue;
        }
        let mut kept = Vec::with_capacity(out.len() + 2);
        for (i, &b) in out.iter().enumerate() {
            let a = out[(i + out.len() - 1) % out.len()];
            let (ia, ib) = (within(a), within(b));
            if (ia >= 0.0) != (ib >= 0.0) {
                kept.push(lerp(a, b, ia / (ia - ib)));
            }
            if ib >= 0.0 {
                kept.push(b);
            }
        }
        out = kept;
        if out.len() < 3 {
            return Vec::new();
        }
    }
    out
}

/// The pieces of a polyline inside a circle (a detail view's crop).
pub fn clip_to_circle(pts: &[P2], center: P2, radius: f64) -> Vec<Vec<P2>> {
    let inside = |p: P2| dist(p, center) <= radius;
    let mut out: Vec<Vec<P2>> = Vec::new();
    let mut cur: Vec<P2> = Vec::new();
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (ia, ib) = (inside(a), inside(b));
        // Parameters where the segment crosses the circle.
        let d = sub(b, a);
        let f = sub(a, center);
        let qa = dot(d, d);
        let qb = 2.0 * dot(f, d);
        let qc = dot(f, f) - radius * radius;
        let disc = qb * qb - 4.0 * qa * qc;
        let mut ts: Vec<f64> = Vec::new();
        if qa > 1e-24 && disc > 0.0 {
            let sq = disc.sqrt();
            for t in [(-qb - sq) / (2.0 * qa), (-qb + sq) / (2.0 * qa)] {
                if t > 0.0 && t < 1.0 {
                    ts.push(t);
                }
            }
        }
        match (ia, ib) {
            (true, true) => {
                if cur.is_empty() {
                    cur.push(a);
                }
                cur.push(b);
            }
            (true, false) => {
                if cur.is_empty() {
                    cur.push(a);
                }
                let t = ts.first().copied().unwrap_or(1.0);
                cur.push(lerp(a, b, t));
                out.push(std::mem::take(&mut cur));
            }
            (false, true) => {
                let t = ts.first().copied().unwrap_or(0.0);
                cur = vec![lerp(a, b, t), b];
            }
            (false, false) => {
                if ts.len() == 2 {
                    out.push(vec![lerp(a, b, ts[0]), lerp(a, b, ts[1])]);
                }
            }
        }
    }
    if cur.len() >= 2 {
        out.push(cur);
    }
    out
}

/// The pieces of a polyline outside a set of keep-out boxes, for gapping
/// lines round text.
pub fn clip_outside_box(pts: &[P2], b: &Bounds) -> Vec<Vec<P2>> {
    let mut out = Vec::new();
    let mut cur: Vec<P2> = Vec::new();
    for w in pts.windows(2) {
        let (a, c) = (w[0], w[1]);
        // Liang-Barsky for the part inside; keep what is outside.
        let d = sub(c, a);
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        let mut hit = true;
        for (p, q) in [
            (-d[0], a[0] - b.min[0]),
            (d[0], b.max[0] - a[0]),
            (-d[1], a[1] - b.min[1]),
            (d[1], b.max[1] - a[1]),
        ] {
            if p.abs() < 1e-15 {
                if q < 0.0 {
                    hit = false;
                }
            } else {
                let r = q / p;
                if p < 0.0 {
                    t0 = t0.max(r);
                } else {
                    t1 = t1.min(r);
                }
            }
        }
        if !hit || t0 >= t1 {
            if cur.is_empty() {
                cur.push(a);
            }
            cur.push(c);
            continue;
        }
        if t0 > 0.0 {
            if cur.is_empty() {
                cur.push(a);
            }
            cur.push(lerp(a, c, t0));
        }
        if cur.len() >= 2 {
            out.push(std::mem::take(&mut cur));
        }
        cur.clear();
        if t1 < 1.0 {
            cur.push(lerp(a, c, t1));
            cur.push(c);
        }
    }
    if cur.len() >= 2 {
        out.push(cur);
    }
    out
}

/// The polyline's length.
pub fn polyline_length(pts: &[P2]) -> f64 {
    pts.windows(2).map(|w| dist(w[0], w[1])).sum()
}

/// Even-odd point-in-polygon over several closed rings.
pub fn inside_rings(p: P2, rings: &[Vec<P2>]) -> bool {
    let mut inside = false;
    for ring in rings {
        let n = ring.len();
        if n < 3 {
            continue;
        }
        let mut j = n - 1;
        for i in 0..n {
            let (a, b) = (ring[i], ring[j]);
            if (a[1] > p[1]) != (b[1] > p[1])
                && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
            {
                inside = !inside;
            }
            j = i;
        }
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_map_to_the_sheet_with_y_down() {
        let x = ViewXform {
            origin: [100.0, 50.0],
            scale: 2.0,
            turn: 0.0,
        };
        assert_eq!(x.to_sheet([10.0, 5.0]), [120.0, 40.0]);
        assert_eq!(x.to_view([120.0, 40.0]), [10.0, 5.0]);
    }

    /// A view turned a quarter turn counter-clockwise: its x runs up the
    /// sheet, its y to the left; back again to the view, and its directions,
    /// angles and boxes with it.
    #[test]
    fn a_turned_view_maps_to_the_sheet_turned() {
        let x = ViewXform {
            origin: [100.0, 50.0],
            scale: 2.0,
            turn: std::f64::consts::FRAC_PI_2,
        };
        let near = |a: P2, b: P2| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9;
        // view x along +10: up the sheet (y runs down) by 20
        assert!(near(x.to_sheet([10.0, 0.0]), [100.0, 30.0]));
        // view y along +5: left by 10
        assert!(near(x.to_sheet([0.0, 5.0]), [90.0, 50.0]));
        assert!(near(x.to_view(x.to_sheet([7.0, -3.0])), [7.0, -3.0]));
        assert!(near(x.dir_to_sheet([1.0, 0.0]), [0.0, -1.0]));
        assert!((x.angle_to_sheet(0.0) + std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        let b = x.bounds_to_sheet(&Bounds::new([0.0, 0.0], [10.0, 5.0]));
        assert!(
            near(b.min, [90.0, 30.0]) && near(b.max, [100.0, 50.0]),
            "{b:?}"
        );
    }

    #[test]
    fn arcs_flatten_within_tolerance() {
        let c = Curve2::Arc {
            center: [0.0, 0.0],
            radius: 10.0,
            start: 0.0,
            end: PI / 2.0,
        };
        let pts = flatten(&c, 0.01);
        assert!(dist(pts[0], [10.0, 0.0]) < 1e-9);
        assert!(dist(*pts.last().unwrap(), [0.0, 10.0]) < 1e-9);
        for w in pts.windows(2) {
            let m = mid(w[0], w[1]);
            assert!((10.0 - len(m)) <= 0.0101);
        }
        // a clockwise-looking arc runs the long way round
        assert!((sweep(PI / 2.0, 0.0) - 1.5 * PI).abs() < 1e-12);
        assert!(angle_on_arc(PI, PI / 2.0, 0.0));
        assert!(!angle_on_arc(PI / 4.0, PI / 2.0, 0.0));
    }

    #[test]
    fn clipping_keeps_what_is_inside_a_circle() {
        let pieces = clip_to_circle(&[[-20.0, 0.0], [20.0, 0.0]], [0.0, 0.0], 5.0);
        assert_eq!(pieces.len(), 1);
        assert!(dist(pieces[0][0], [-5.0, 0.0]) < 1e-9);
        assert!(dist(pieces[0][1], [5.0, 0.0]) < 1e-9);
        let pieces = clip_to_circle(&[[-20.0, 0.0], [0.0, 0.0], [0.0, 20.0]], [0.0, 0.0], 5.0);
        assert_eq!(pieces.len(), 1);
        assert_eq!(pieces[0].len(), 3);
    }

    #[test]
    fn lines_gap_round_a_box() {
        let b = Bounds::new([-1.0, -1.0], [1.0, 1.0]);
        let pieces = clip_outside_box(&[[-5.0, 0.0], [5.0, 0.0]], &b);
        assert_eq!(pieces.len(), 2);
        assert!(dist(pieces[0][1], [-1.0, 0.0]) < 1e-9);
        assert!(dist(pieces[1][0], [1.0, 0.0]) < 1e-9);
        let miss = clip_outside_box(&[[-5.0, 3.0], [5.0, 3.0]], &b);
        assert_eq!(miss, vec![vec![[-5.0, 3.0], [5.0, 3.0]]]);
    }

    #[test]
    fn a_ring_turns_the_arcs_its_loop_runs_backwards() {
        // a quarter of a pipe's wall, 9 to 10 out: the inner arc is run
        // backwards, though it is given counter-clockwise like the outer
        let arc = |radius| Curve2::Arc {
            center: [0.0, 0.0],
            radius,
            start: 0.0,
            end: TAU / 4.0,
        };
        let line = |start, end| Curve2::Line { start, end };
        let wall = [
            arc(10.0),
            line([0.0, 10.0], [0.0, 9.0]),
            arc(9.0),
            line([9.0, 0.0], [10.0, 0.0]),
        ];
        // from any of its pieces, the same region
        for first in 0..wall.len() {
            let mut turned = wall.clone();
            turned.rotate_left(first);
            let rings = [ring(&turned, 1e-3)];
            for a in [0.1, 0.8, 1.5] {
                let at = |r: f64| [r * f64::cos(a), r * f64::sin(a)];
                assert!(inside_rings(at(9.5), &rings), "from {first}, at {a}");
                assert!(!inside_rings(at(8.9), &rings), "from {first}, at {a}");
                assert!(!inside_rings(at(10.1), &rings), "from {first}, at {a}");
            }
        }
    }

    #[test]
    fn a_ring_is_cut_to_a_details_circle() {
        let square = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let cut = clip_ring_to_circle(&square, [0.0, 5.0], 3.0, 1e-3);
        // half of the circle's area is in the square
        let area: f64 = (0..cut.len())
            .map(|i| {
                let (a, b) = (cut[i], cut[(i + 1) % cut.len()]);
                (a[0] * b[1] - a[1] * b[0]) / 2.0
            })
            .sum();
        assert!((area.abs() - TAU * 9.0 / 4.0).abs() < 0.02, "{area}");
        assert!(clip_ring_to_circle(&square, [20.0, 5.0], 3.0, 1e-3).is_empty());
        // all inside, as it was; the circle all inside it, the circle
        assert_eq!(
            clip_ring_to_circle(&square, [5.0, 5.0], 30.0, 1e-3),
            square.to_vec()
        );
        let whole = clip_ring_to_circle(&square, [5.0, 5.0], 2.0, 1e-3);
        assert!(whole.len() > 8 && whole.iter().all(|p| dist(*p, [5.0, 5.0]) < 2.01));
    }

    #[test]
    fn rings_hold_points_even_odd() {
        let outer = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let hole = vec![[4.0, 4.0], [6.0, 4.0], [6.0, 6.0], [4.0, 6.0]];
        let rings = vec![outer, hole];
        assert!(inside_rings([1.0, 1.0], &rings));
        assert!(!inside_rings([5.0, 5.0], &rings));
        assert!(!inside_rings([11.0, 5.0], &rings));
    }
}
