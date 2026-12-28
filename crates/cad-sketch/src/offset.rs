//! Offsets of a sketch's curves (Offset Entities): any curve at a distance
//! to one side, alone or as a chain. Lines, arcs and circles offset
//! exactly. A spline offsets to a spline of its own degree (an offset keeps
//! its curve's degree) on its own knots, refined only where the fit needs
//! it to keep within a hundred-thousandth of the curve's size: a knot taken
//! once more where a span beside it strays (the offset's speed changes at a
//! knot, as the curve's bend does), else the span halved. An ellipse or a
//! piece of one offsets to a cubic spline. A spline's offset is its
//! least-squares fit at samples through the offset's two ends, running
//! their ways there, so offsets that met smoothly still do. A curve offset
//! by more than its radius where it bends tightest, on the inside, would
//! fold back on itself: it is refused, saying so.
//!
//! A chain's offsets meet as its curves met. Where two met smoothly their
//! offsets meet already. At a corner on the inside of the turn each is cut
//! back to where they cross. On the outside a line or an arc is carried on
//! to where it meets the other's carried on, and anything else is joined by
//! an arc about the corner as far from it as the offset (which is the
//! offset of the corner's point, exactly).
//!
//! An arc of a chain offset by its radius or more has nothing left of it: the offsets either side of it are cut back to
//! where they cross, and it stays in the offset as a piece of radius 0 there
//! (`Geometry::is_dot`), to be the arc again once the distance leaves it a
//! radius. Where those two do not cross (a slot's sides), or it is the only
//! curve, the distance is refused.

use crate::edit;
use crate::ellipse::Frame;
use crate::geometry::{self as g, DEGENERATE};
use crate::spline::{self, Nurbs};
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind, GeoId, GeoRef, Geometry, Point2, PointPos, SketchOp,
    SketchState,
};
use cad_words::sketch::offset as words;
use std::f64::consts::{PI, TAU};

/// Why an offset cannot be made, in the user's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused(pub cad_words::Msg);

pub const PAST_RADIUS: Refused = Refused(words::THE_DISTANCE_IS_MORE_THAN_AN);
pub const PAST_BEND: Refused = Refused(words::THE_DISTANCE_IS_MORE_THAN_THE);
pub const PAST_CORNER: Refused = Refused(words::THE_DISTANCE_IS_MORE_THAN_A);
pub const NO_CORNER: Refused = Refused(words::AT_THAT_DISTANCE_THE_OFFSETS_DO);
pub const NO_CURVE: Refused = Refused(words::THAT_CANNOT_BE_OFFSET);

/// A curve of a chain as the chain runs it.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub geometry: Geometry,
    /// It runs against its own way (an arc's and a circle's is
    /// counter-clockwise, a spline's and an ellipse's its parameter's).
    pub reversed: bool,
}

/// What a curve of an offset is the offset of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Of the chain's curve `i` (a spline with a corner in it gives a
    /// curve for each side of the corner).
    Curve(usize),
    /// The round about a corner after the chain's curve `i`: its end, or
    /// a corner inside it (`inside`: a spline's sharp knot).
    Corner { after: usize, inside: bool },
}

/// One curve of an offset, in the chain's order.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub geometry: Geometry,
    /// It runs against its own way, as the chain runs.
    pub reversed: bool,
    pub source: Source,
    /// It meets the next piece smoothly: their curves met so.
    pub smooth_after: bool,
}

/// A chain's offset: its pieces in the chain's order, each meeting the
/// next (the last the first, when it is closed).
#[derive(Clone, Debug, PartialEq)]
pub struct Offset {
    pub pieces: Vec<Piece>,
    pub closed: bool,
    /// How far, to the left of the way the chain runs (its right when
    /// less than 0): a piece's own is this, the other way where it runs
    /// against its curve.
    pub distance: f64,
}

/// How near a spline's offset keeps to the true offset: a hundred
/// thousandth of the size of the curve offset (a micrometre on a 100 mm
/// curve), never finer than a millionth of a mm.
pub fn tolerance(size: f64) -> f64 {
    (size * 1e-5).max(1e-6)
}

/// The way a counter-clockwise arc runs at `angle`.
fn ccw(angle: f64) -> Point2 {
    [-angle.sin(), angle.cos()]
}

/// The unit way a curve runs at its start and at its end, its own way;
/// `None` for a curve without ends (a circle, a whole ellipse) or a point.
pub fn directions(c: &Geometry) -> Option<(Point2, Point2)> {
    match c {
        Geometry::Line { start, end } => {
            let d = g::normalize(g::sub(*end, *start))?;
            Some((d, d))
        }
        Geometry::Arc {
            start_angle,
            end_angle,
            ..
        } => Some((ccw(*start_angle), ccw(*end_angle))),
        Geometry::EllipticalArc { .. } => {
            let (f, t0, t1) = Frame::of(c)?;
            Some((g::normalize(f.tangent(t0))?, g::normalize(f.tangent(t1))?))
        }
        Geometry::BSpline { .. } => {
            let n = Nurbs::of(c)?;
            let (a, b) = n.domain();
            Some((way(&n, a)?, way(&n, b)?))
        }
        _ => None,
    }
}

/// A spline's unit way at `u`: its first derivative's, or where that
/// vanishes (control points stacked at an end) the way along the control
/// polygon from the end's point to the next point apart from it.
fn way(n: &Nurbs, u: f64) -> Option<Point2> {
    let [_, d1, _] = n.derivatives(u);
    if let Some(w) = g::normalize(d1) {
        return Some(w);
    }
    let (a, b) = n.domain();
    let poles = &n.poles;
    if (u - a).abs() <= (u - b).abs() {
        let p0 = poles[0];
        let q = poles.iter().find(|q| g::distance(**q, p0) > DEGENERATE)?;
        g::normalize(g::sub(*q, p0))
    } else {
        let pn = *poles.last()?;
        let q = poles
            .iter()
            .rev()
            .find(|q| g::distance(**q, pn) > DEGENERATE)?;
        g::normalize(g::sub(pn, *q))
    }
}

/// Signed curvature from the first two derivatives: positive turning left.
fn bend(d1: Point2, d2: Point2) -> f64 {
    let s = g::length(d1);
    if s < 1e-300 {
        0.0
    } else {
        g::cross(d1, d2) / (s * s * s)
    }
}

/// The curve `d` to the left of its own way (to its right when `d` is
/// negative): a line moved across, an arc or a circle about its centre
/// (left of a counter-clockwise arc is inward), a spline as a spline of its
/// degree, an ellipse or a piece of one as a cubic spline, each within
/// `tol` of the true offset.
pub fn offset_curve(c: &Geometry, d: f64, tol: f64) -> Result<Geometry, Refused> {
    match c {
        Geometry::Point { .. } => Err(NO_CURVE),
        Geometry::Line { start, end } => {
            let n = g::perp(g::normalize(g::sub(*end, *start)).ok_or(NO_CURVE)?);
            let v = g::scale(n, d);
            Ok(Geometry::Line {
                start: g::add(*start, v),
                end: g::add(*end, v),
            })
        }
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            let r = radius - d;
            if r <= DEGENERATE {
                return Err(PAST_RADIUS);
            }
            Ok(Geometry::Arc {
                center: *center,
                radius: r,
                start_angle: *start_angle,
                end_angle: *end_angle,
            })
        }
        Geometry::Circle { center, radius } => {
            let r = radius - d;
            if r <= DEGENERATE {
                return Err(PAST_RADIUS);
            }
            Ok(Geometry::Circle {
                center: *center,
                radius: r,
            })
        }
        Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. } => {
            let (f, t0, t1) = Frame::of(c).ok_or(NO_CURVE)?;
            let (a, b) = (f.a, f.b);
            if b <= DEGENERATE || a <= DEGENERATE {
                return Err(NO_CURVE);
            }
            // counter-clockwise, it bends left by a b / (a² sin² t + b² cos² t)^1.5
            let steps = 256;
            for i in 0..=steps {
                let t = t0 + (t1 - t0) * i as f64 / steps as f64;
                let (s, co) = t.sin_cos();
                let k = a * b / (a * a * s * s + b * b * co * co).powf(1.5);
                if d * k >= 1.0 - 1e-9 {
                    return Err(PAST_BEND);
                }
            }
            let target = |t: f64| {
                let p = f.point(t);
                let v = f.tangent(t);
                let n = g::perp(g::normalize(v).unwrap_or([1.0, 0.0]));
                (g::add(p, g::scale(n, d)), v)
            };
            // a cubic a span to each eighth of a turn, halved where it strays
            let spans = ((t1 - t0) / (PI / 4.0)).ceil().max(1.0) as usize;
            let inner: Vec<f64> = (1..spans)
                .map(|k| t0 + (t1 - t0) * k as f64 / spans as f64)
                .collect();
            let flat = clamped(3, t0, t1, &inner);
            fit(&target, flat, vec![], 3, tol)
                .map(|n| n.geometry())
                .ok_or(NO_CURVE)
        }
        Geometry::BSpline { .. } => {
            let src = Nurbs::of(c).ok_or(NO_CURVE)?;
            let at = spline::Evaluator::of(&src);
            let (a, b) = src.domain();
            let spans = src.knots().windows(2).filter(|k| k[1] > k[0]).count();
            let steps = 64 * spans.max(1);
            for i in 0..=steps {
                let u = a + (b - a) * i as f64 / steps as f64;
                let [_, d1, d2] = at.derivatives(u);
                if d * bend(d1, d2) >= 1.0 - 1e-9 {
                    return Err(PAST_BEND);
                }
            }
            let (w0, w1) = directions(c).ok_or(NO_CURVE)?;
            let target = |u: f64| {
                let [p, d1, _] = at.derivatives(u);
                let w = g::normalize(d1).unwrap_or(if u - a < b - u { w0 } else { w1 });
                (g::add(p, g::scale(g::perp(w), d)), w)
            };
            // its offset runs faster or slower as it bends more or less, so
            // where its bend changes at a knot the offset's speed does too: a
            // derivative less across the knot, which the fit takes by the
            // knot once more where a span beside it strays
            let p = src.degree;
            let raisable: Vec<f64> = src
                .knots()
                .into_iter()
                .zip(multiplicities(&src.flat))
                .filter(|(k, m)| *k > a && *k < b && *m < p)
                .map(|(k, _)| k)
                .collect();
            fit(&target, src.flat.clone(), raisable, p, tol)
                .map(|n| n.geometry())
                .ok_or(NO_CURVE)
        }
    }
}

/// How many times each distinct knot of a flat knot vector is there.
fn multiplicities(flat: &[f64]) -> Vec<usize> {
    let mut out: Vec<usize> = vec![];
    let mut last: Option<f64> = None;
    for &k in flat {
        match (last, out.last_mut()) {
            (Some(l), Some(m)) if (k - l).abs() <= 1e-12 => *m += 1,
            _ => out.push(1),
        }
        last = Some(k);
    }
    out
}

/// A clamped flat knot vector of degree `p` on `[a, b]` with the knots
/// `inner` between, each once.
fn clamped(p: usize, a: f64, b: f64, inner: &[f64]) -> Vec<f64> {
    let mut flat = vec![a; p + 1];
    flat.extend_from_slice(inner);
    flat.extend(std::iter::repeat_n(b, p + 1));
    flat
}

/// The B-spline of degree `p` nearest `target` (each parameter's point,
/// and the way it runs there), on the knots `flat` refined: through
/// `target`'s two ends, running their ways there, and between them as near
/// as least squares at samples brings it. A span it strays from by more
/// than `tol` takes a knot of `raisable` at its end once more (where the
/// target's speed jumps), else is halved, until none strays or the control
/// points reach a bound.
fn fit(
    target: &dyn Fn(f64) -> (Point2, Point2),
    mut flat: Vec<f64>,
    mut raisable: Vec<f64>,
    p: usize,
    tol: f64,
) -> Option<Nurbs> {
    let (a, b) = (*flat.first()?, *flat.last()?);
    // (not `b <= a`: a NaN must stop here too)
    let rises = b > a;
    if !rises || p == 0 {
        return None;
    }
    let bound = (flat.len() * 8).clamp(64, 4000);
    let (q0, w0) = target(a);
    let (qn, w1) = target(b);
    let (w0, w1) = (g::normalize(w0)?, g::normalize(w1)?);
    let mut best: Option<Nurbs> = None;
    for _ in 0..24 {
        let count = flat.len() - p - 1;
        if count < 4 {
            flat = halved(&flat, p, |_| true);
            continue;
        }
        let poles = least_squares(target, &flat, p, (q0, w0), (qn, w1));
        let Some(poles) = poles else {
            flat = halved(&flat, p, |_| true);
            if flat.len() - p - 1 > bound {
                break;
            }
            continue;
        };
        let curve = Nurbs {
            degree: p,
            weights: vec![1.0; poles.len()],
            poles,
            flat: flat.clone(),
        };
        let at = spline::Evaluator::of(&curve);
        let stray = |k0: f64, k1: f64| {
            let m = 6 * (p + 2);
            (0..=m)
                .map(|s| {
                    let u = k0 + (k1 - k0) * s as f64 / m as f64;
                    g::distance(at.point(u), target(u).0)
                })
                .fold(0.0, f64::max)
        };
        let far: Vec<bool> = spans_of(&flat)
            .iter()
            .map(|&(k0, k1)| stray(k0, k1) > tol)
            .collect();
        let done = !far.iter().any(|f| *f);
        best = Some(curve);
        if done || count >= bound {
            break;
        }
        let mut more: Vec<f64> = vec![];
        for (&(k0, k1), far) in spans_of(&flat).iter().zip(&far) {
            if !far {
                continue;
            }
            let mut raised = false;
            for k in [k0, k1] {
                if let Some(i) = raisable.iter().position(|r| (r - k).abs() <= 1e-12) {
                    more.push(raisable.remove(i));
                    raised = true;
                }
            }
            if !raised {
                more.push(0.5 * (k0 + k1));
            }
        }
        flat.extend(more);
        flat.sort_by(f64::total_cmp);
    }
    best
}

/// The knot spans of `flat` with length, in order.
fn spans_of(flat: &[f64]) -> Vec<(f64, f64)> {
    let mut out = vec![];
    for w in flat.windows(2) {
        if w[1] > w[0] {
            out.push((w[0], w[1]));
        }
    }
    out
}

/// `flat` with a knot more in the middle of each span `which` picks (it is
/// asked of each span with length, in order).
fn halved(flat: &[f64], p: usize, mut which: impl FnMut(usize) -> bool) -> Vec<f64> {
    let spans = spans_of(flat);
    let mids: Vec<f64> = spans
        .iter()
        .enumerate()
        .filter(|(i, _)| which(*i))
        .map(|(_, (k0, k1))| 0.5 * (k0 + k1))
        .collect();
    let mut out: Vec<f64> = flat.to_vec();
    out.extend(mids);
    out.sort_by(f64::total_cmp);
    debug_assert!(out.len() >= 2 * (p + 1));
    out
}

/// The control points of the B-spline of degree `p` on `flat` nearest
/// `target` at samples, its first and last at the ends given, the second
/// and second last along the ways given from them (each how far its own
/// unknown): least squares by the normal equations, banded.
fn least_squares(
    target: &dyn Fn(f64) -> (Point2, Point2),
    flat: &[f64],
    p: usize,
    (q0, w0): (Point2, Point2),
    (qn, w1): (Point2, Point2),
) -> Option<Vec<Point2>> {
    let count = flat.len() - p - 1;
    let n = count - 1;
    // unknowns: how far along w0 the second point is (0), the free points'
    // x and y (2 each, from the third), how far back along w1 the second
    // last is (last)
    let size = 2 * n - 4;
    let free = |i: usize| 1 + 2 * (i - 2);
    let width = 2 * (p + 1) + 1;
    let mut m = Band::new(size, width);
    let mut v = vec![0.0; size];
    let samples = 2 * p + 4;
    let mut row: Vec<(usize, f64)> = Vec::with_capacity(2 * (p + 1));
    for (k0, k1) in spans_of(flat) {
        for s in 0..samples {
            let u = k0 + (k1 - k0) * (s as f64 + 0.5) / samples as f64;
            let span = spline::find_span(n, p, u, flat);
            let basis = spline::basis(span, u, p, flat);
            let (o, _) = target(u);
            for axis in 0..2 {
                row.clear();
                let mut rhs = o[axis];
                for (j, nb) in basis.iter().enumerate() {
                    let i = span - p + j;
                    if i == 0 {
                        rhs -= nb * q0[axis];
                    } else if i == n {
                        rhs -= nb * qn[axis];
                    } else if i == 1 {
                        rhs -= nb * q0[axis];
                        row.push((0, nb * w0[axis]));
                    } else if i == n - 1 {
                        rhs -= nb * qn[axis];
                        row.push((size - 1, -nb * w1[axis]));
                    } else {
                        row.push((free(i) + axis, *nb));
                    }
                }
                for &(r, x) in &row {
                    v[r] += x * rhs;
                    for &(c, y) in &row {
                        if c <= r {
                            m.add(r, c, x * y);
                        }
                    }
                }
            }
        }
    }
    let x = m.solve(v)?;
    let (along, back) = (x[0], x[size - 1]);
    if !(along > 0.0 && back > 0.0) {
        return None;
    }
    let mut poles = Vec::with_capacity(count);
    poles.push(q0);
    poles.push(g::add(q0, g::scale(w0, along)));
    for i in 2..n - 1 {
        poles.push([x[free(i)], x[free(i) + 1]]);
    }
    poles.push(g::sub(qn, g::scale(w1, back)));
    poles.push(qn);
    Some(poles)
}

/// A symmetric matrix none of whose entries more than `width` from its
/// diagonal is other than zero: its lower band, row by row.
struct Band {
    size: usize,
    width: usize,
    lower: Vec<f64>,
}

impl Band {
    fn new(size: usize, width: usize) -> Self {
        Self {
            size,
            width,
            lower: vec![0.0; size * (width + 1)],
        }
    }

    fn at(&self, r: usize, c: usize) -> usize {
        r * (self.width + 1) + (c + self.width - r)
    }

    /// Adds `x` at row `r`, column `c` (`c <= r`, within the band).
    fn add(&mut self, r: usize, c: usize, x: f64) {
        debug_assert!(c <= r && r - c <= self.width);
        let k = self.at(r, c);
        self.lower[k] += x;
    }

    /// The solution of the system for `v` by Cholesky's factoring;
    /// `None` where it is not positive definite.
    fn solve(mut self, mut v: Vec<f64>) -> Option<Vec<f64>> {
        let (size, w) = (self.size, self.width);
        // a ridge too small to move a fit, against a singular system
        let trace: f64 = (0..size).map(|i| self.lower[self.at(i, i)]).sum();
        let ridge = 1e-14 * trace / size.max(1) as f64;
        for i in 0..size {
            let k = self.at(i, i);
            self.lower[k] += ridge;
        }
        for i in 0..size {
            for j in i.saturating_sub(w)..=i {
                let mut sum = self.lower[self.at(i, j)];
                for k in i.saturating_sub(w).max(j.saturating_sub(w))..j {
                    sum -= self.lower[self.at(i, k)] * self.lower[self.at(j, k)];
                }
                if i == j {
                    // (not `sum <= 0.0`: a NaN must stop here too)
                    let positive = sum > 0.0;
                    if !positive {
                        return None;
                    }
                    let k = self.at(i, i);
                    self.lower[k] = sum.sqrt();
                } else {
                    let k = self.at(i, j);
                    self.lower[k] = sum / self.lower[self.at(j, j)];
                }
            }
        }
        for i in 0..size {
            let mut sum = v[i];
            for (k, x) in v.iter().enumerate().take(i).skip(i.saturating_sub(w)) {
                sum -= self.lower[self.at(i, k)] * x;
            }
            v[i] = sum / self.lower[self.at(i, i)];
        }
        for i in (0..size).rev() {
            let mut sum = v[i];
            for (k, x) in v.iter().enumerate().take((i + w + 1).min(size)).skip(i + 1) {
                sum -= self.lower[self.at(k, i)] * x;
            }
            v[i] = sum / self.lower[self.at(i, i)];
        }
        v.iter().all(|x| x.is_finite()).then_some(v)
    }
}

/// Where a run starts and ends as the chain runs it, and the unit way it
/// runs there.
fn run_ends(r: &Run) -> Option<((Point2, Point2), (Point2, Point2))> {
    let (s, e) = (
        g::point_of(&r.geometry, PointPos::Start)?,
        g::point_of(&r.geometry, PointPos::End)?,
    );
    let (ws, we) = directions(&r.geometry)?;
    Some(if r.reversed {
        ((e, g::scale(we, -1.0)), (s, g::scale(ws, -1.0)))
    } else {
        ((s, ws), (e, we))
    })
}

/// A chain's runs with every spline's sharp corners (inner knots as many
/// times as its degree) made corners between runs of their own, each with
/// the chain's curve it is of; a spline of degree 1 its lines.
fn pieces_of(chain: &[Run]) -> Vec<(Run, usize)> {
    let mut out = vec![];
    for (i, run) in chain.iter().enumerate() {
        let Some(n) = Nurbs::of(&run.geometry) else {
            out.push((run.clone(), i));
            continue;
        };
        let mut parts: Vec<Geometry> = vec![];
        if n.degree == 1 {
            for w in n.poles.windows(2) {
                if g::distance(w[0], w[1]) > DEGENERATE {
                    parts.push(Geometry::Line {
                        start: w[0],
                        end: w[1],
                    });
                }
            }
        } else {
            let sharp: Vec<f64> = n
                .knots()
                .into_iter()
                .filter(|k| {
                    let (a, b) = n.domain();
                    *k > a
                        && *k < b
                        && n.flat.iter().filter(|x| (*x - k).abs() <= 1e-12).count() >= n.degree
                })
                .collect();
            let mut rest = n.clone();
            for k in sharp {
                match rest.split(k) {
                    Some((head, tail)) => {
                        parts.push(head.geometry());
                        rest = tail;
                    }
                    None => continue,
                }
            }
            parts.push(rest.geometry());
        }
        if run.reversed {
            parts.reverse();
        }
        out.extend(parts.into_iter().map(|geometry| {
            (
                Run {
                    geometry,
                    reversed: run.reversed,
                },
                i,
            )
        }));
    }
    out
}

/// The size of what curves span (the diagonal of their box), for their
/// offsets' tolerance.
fn size_of(chain: &[Run]) -> f64 {
    let mut points: Vec<Point2> = vec![];
    for r in chain {
        match &r.geometry {
            Geometry::Arc { center, radius, .. } | Geometry::Circle { center, radius } => {
                points.push(g::sub(*center, [*radius, *radius]));
                points.push(g::add(*center, [*radius, *radius]));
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
            } => {
                points.push(g::sub(*center, [*major_radius, *major_radius]));
                points.push(g::add(*center, [*major_radius, *major_radius]));
            }
            Geometry::BSpline { poles, .. } => points.extend(poles.iter().copied()),
            Geometry::Line { start, end } => points.extend([*start, *end]),
            Geometry::Point { at } => points.push(*at),
        }
    }
    g::bounds_of(&points).map_or(1.0, |[lo, hi]| g::distance(lo, hi))
}

/// The chain `d` to the left of the way it runs (its right when `d` is
/// negative): each curve's offset, in the chain's order, met as its curves
/// met, with the rounds its outside corners take.
pub fn offset_chain(chain: &[Run], closed: bool, d: f64) -> Result<Offset, Refused> {
    let runs = pieces_of(chain);
    if runs.is_empty() {
        return Err(NO_CURVE);
    }
    let n = runs.len();
    let mut pieces: Vec<Piece> = vec![];
    for (run, i) in &runs {
        let own = if run.reversed { -d } else { d };
        let tol = tolerance(size_of(std::slice::from_ref(run)));
        let geometry = match &run.geometry {
            // nothing left of it: put at its corner once the others are made
            Geometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } if n > 1 && radius - own <= DEGENERATE => Geometry::Arc {
                center: *center,
                radius: 0.0,
                start_angle: *start_angle,
                end_angle: *end_angle,
            },
            c => offset_curve(c, own, tol)?,
        };
        pieces.push(Piece {
            geometry,
            reversed: run.reversed,
            source: Source::Curve(*i),
            smooth_after: false,
        });
    }
    let gone: Vec<bool> = pieces.iter().map(|p| p.geometry.is_dot()).collect();
    if gone.iter().all(|g| *g) {
        return Err(PAST_RADIUS);
    }
    // a curve alone closed on itself (a circle, an ellipse) meets nothing
    let ended = runs.iter().all(|(r, _)| run_ends(r).is_some());
    let closed = closed && ended;
    let joins: Vec<usize> = if !ended {
        vec![]
    } else if closed {
        (0..n).collect()
    } else {
        (0..n - 1).collect()
    };
    // the rounds, each after the piece it follows
    let mut rounds: Vec<(usize, Piece)> = vec![];
    for k in joins {
        let j = (k + 1) % n;
        let (Some((_, (corner, tk))), Some(((_, tj), _))) =
            (run_ends(&runs[k].0), run_ends(&runs[j].0))
        else {
            continue;
        };
        let turn = g::signed_angle(tk, tj);
        if turn.abs() < 1e-7 {
            pieces[k].smooth_after = true;
            continue;
        }
        let inside = d * turn > 0.0;
        let (a, b) = (pieces[k].clone(), pieces[j].clone());
        // by an arc used up: a corner there is the arc's own (`absorb`). One
        // that needs a round would have the round go too
        if gone[k] || gone[j] {
            let plain =
                |p: &Piece| matches!(p.geometry, Geometry::Line { .. } | Geometry::Arc { .. });
            if inside || plain(&a) && plain(&b) {
                continue;
            }
            return Err(PAST_RADIUS);
        }
        // a curve closed on itself with a corner where it closes: inside,
        // left as it is (it meets itself there), outside rounded
        if inside && j == k {
            continue;
        }
        if inside {
            let x = meeting(&a, &b, corner).ok_or(NO_CORNER)?;
            pieces[k] = with_travel_end(&a, x)?;
            pieces[j] = with_travel_start(&b, x)?;
            continue;
        }
        if let Some(x) = carried_meeting(&a, &b, corner, tk, tj) {
            pieces[k] = with_travel_end(&a, x)?;
            pieces[j] = with_travel_start(&b, x)?;
            continue;
        }
        let (Some(from), Some(to)) = (travel_end(&a), travel_start(&b)) else {
            continue;
        };
        let (s, e) = (g::angle(corner, from), g::angle(corner, to));
        let r = d.abs();
        let (start_angle, mut end_angle, reversed) = if turn > 0.0 {
            (s, e, false)
        } else {
            (e, s, true)
        };
        while end_angle <= start_angle {
            end_angle += TAU;
        }
        while end_angle - start_angle > TAU {
            end_angle -= TAU;
        }
        rounds.push((
            k,
            Piece {
                geometry: Geometry::Arc {
                    center: corner,
                    radius: r,
                    start_angle,
                    end_angle,
                },
                reversed,
                source: Source::Corner {
                    after: runs[k].1,
                    // a sharp knot of one spline; where a curve closes on
                    // itself it is its two ends, as any corner
                    inside: runs[k].1 == runs[j].1 && j != k,
                },
                smooth_after: false,
            },
        ));
    }
    absorb(&mut pieces, &gone, closed)?;
    let mut out = vec![];
    for (k, p) in pieces.into_iter().enumerate() {
        out.push(p);
        out.extend(
            rounds
                .iter()
                .filter(|(after, _)| *after == k)
                .map(|(_, r)| r.clone()),
        );
    }
    Ok(Offset {
        pieces: out,
        closed,
        distance: d,
    })
}

/// The arcs used up (`gone`) put at the corners the pieces either side of
/// them cross at, those cut back there; at an open chain's end, at the end of
/// the piece beside them. Refused where those two do not cross: no curve
/// offset is moved to make a corner.
fn absorb(pieces: &mut [Piece], gone: &[bool], closed: bool) -> Result<(), Refused> {
    let n = pieces.len();
    let left: Vec<usize> = (0..n).filter(|&k| !gone[k]).collect();
    let put = |pieces: &mut [Piece], k: usize, at: Point2| {
        if let Geometry::Arc { center, .. } = &mut pieces[k].geometry {
            *center = at;
        }
    };
    let (Some(&first), Some(&last)) = (left.first(), left.last()) else {
        return Err(PAST_RADIUS);
    };
    let wraps = (closed && (first > 0 || last + 1 < n)).then_some((last, first));
    let pairs = left.windows(2).map(|w| (w[0], w[1])).chain(wraps);
    for (a, b) in pairs {
        let between: Vec<usize> = if a < b {
            (a + 1..b).collect()
        } else {
            (a + 1..n).chain(0..b).collect()
        };
        if between.is_empty() {
            continue;
        }
        // what is left would close on itself at one corner
        if a == b {
            return Err(PAST_RADIUS);
        }
        // of several crossings, the one nearest what went
        let centres: Vec<Point2> = between
            .iter()
            .filter_map(|&k| g::point_of(&pieces[k].geometry, PointPos::Mid))
            .collect();
        let middle = g::scale(
            centres.iter().fold([0.0, 0.0], |s, c| g::add(s, *c)),
            1.0 / centres.len().max(1) as f64,
        );
        let x = meeting(&pieces[a], &pieces[b], middle).ok_or(PAST_RADIUS)?;
        pieces[a] = with_travel_end(&pieces[a], x)?;
        pieces[b] = with_travel_start(&pieces[b], x)?;
        for k in between {
            put(pieces, k, x);
        }
    }
    if !closed {
        let (start, end) = (travel_start(&pieces[first]), travel_end(&pieces[last]));
        for (ks, at) in [(0..first, start), (last + 1..n, end)] {
            for k in ks {
                put(pieces, k, at.ok_or(PAST_RADIUS)?);
            }
        }
    }
    Ok(())
}

/// Where a piece starts and ends as the chain runs it.
fn travel_start(p: &Piece) -> Option<Point2> {
    g::point_of(
        &p.geometry,
        if p.reversed {
            PointPos::End
        } else {
            PointPos::Start
        },
    )
}

fn travel_end(p: &Piece) -> Option<Point2> {
    g::point_of(
        &p.geometry,
        if p.reversed {
            PointPos::Start
        } else {
            PointPos::End
        },
    )
}

/// Where two offsets next to each other cross, nearest their curves'
/// corner (a spline against a spline refined from where their polylines
/// cross).
fn meeting(a: &Piece, b: &Piece, corner: Point2) -> Option<Point2> {
    let found = edit::crossings(&a.geometry, &b.geometry);
    let x = found
        .into_iter()
        .min_by(|p, q| g::distance(*p, corner).total_cmp(&g::distance(*q, corner)))?;
    Some(match (Nurbs::of(&a.geometry), Nurbs::of(&b.geometry)) {
        (Some(na), Some(nb)) => refined(&na, &nb, x),
        _ => x,
    })
}

/// The point where two splines cross, from near `x`: Newton's method on
/// both parameters.
fn refined(a: &Nurbs, b: &Nurbs, x: Point2) -> Point2 {
    let (mut u, _) = a.closest(x);
    let (mut v, _) = b.closest(x);
    let ((a0, a1), (b0, b1)) = (a.domain(), b.domain());
    for _ in 0..30 {
        let [pa, da, _] = a.derivatives(u);
        let [pb, db, _] = b.derivatives(v);
        let r = g::sub(pa, pb);
        // r + da du - db dv = 0
        let det = g::cross(da, g::scale(db, -1.0));
        if det.abs() < 1e-300 {
            break;
        }
        let du = g::cross(g::scale(r, -1.0), g::scale(db, -1.0)) / det;
        let dv = g::cross(da, g::scale(r, -1.0)) / det;
        u = (u + du).clamp(a0, a1);
        v = (v + dv).clamp(b0, b1);
        if du.abs() < 1e-15 && dv.abs() < 1e-15 {
            break;
        }
    }
    let (pa, pb) = (a.point(u), b.point(v));
    // converged: on both; else the polylines' crossing stands
    if g::distance(pa, pb) < 1e-9 {
        g::midpoint(pa, pb)
    } else {
        x
    }
}

/// Where a line's or an arc's offset carried on past its end meets the
/// next one's carried back before its start, outside a corner: nearest
/// the corner of the points their lines and circles share ahead of the
/// one and behind the other. `None` for anything else, or none there.
fn carried_meeting(a: &Piece, b: &Piece, corner: Point2, ta: Point2, tb: Point2) -> Option<Point2> {
    let straight_or_round =
        |x: &Geometry| matches!(x, Geometry::Line { .. } | Geometry::Arc { .. });
    if !straight_or_round(&a.geometry) || !straight_or_round(&b.geometry) {
        return None;
    }
    let (from, to) = (travel_end(a)?, travel_start(b)?);
    // ahead of the end along its way, behind the start along its own: for
    // an arc, less than half a turn on round its circle
    let onward = |p: &Piece, at: Point2, way: Point2, x: Point2, ahead: bool| -> bool {
        let sign = if ahead { 1.0 } else { -1.0 };
        match p.geometry {
            Geometry::Line { .. } => sign * g::dot(g::sub(x, at), way) >= -1e-9,
            Geometry::Arc { center, .. } => {
                // the arc's way at `at`, as the chain runs it
                let turn = g::signed_angle(g::sub(at, center), g::sub(x, center));
                let runs_left = g::cross(g::sub(at, center), way) > 0.0;
                let along = if runs_left { turn } else { -turn };
                sign * along >= -1e-9 && along.abs() < PI
            }
            _ => false,
        }
    };
    edit::carrier_crossings(&a.geometry, &b.geometry)
        .into_iter()
        .filter(|x| onward(a, from, ta, *x, true) && onward(b, to, tb, *x, false))
        .min_by(|p, q| g::distance(*p, corner).total_cmp(&g::distance(*q, corner)))
}

/// The piece ending, as the chain runs it, at `x` instead: a line's end
/// moved, an arc's turned on or back, a spline cut there.
fn with_travel_end(p: &Piece, x: Point2) -> Result<Piece, Refused> {
    let pos = if p.reversed {
        PointPos::Start
    } else {
        PointPos::End
    };
    Ok(Piece {
        geometry: with_end(&p.geometry, pos, x)?,
        ..p.clone()
    })
}

fn with_travel_start(p: &Piece, x: Point2) -> Result<Piece, Refused> {
    let pos = if p.reversed {
        PointPos::End
    } else {
        PointPos::Start
    };
    Ok(Piece {
        geometry: with_end(&p.geometry, pos, x)?,
        ..p.clone()
    })
}

/// `c` with its end `pos` at `x`; refused where that leaves nothing of it
/// or turns it round.
fn with_end(c: &Geometry, pos: PointPos, x: Point2) -> Result<Geometry, Refused> {
    match c {
        Geometry::Line { start, end } => {
            let (s, e) = if pos == PointPos::Start {
                (x, *end)
            } else {
                (*start, x)
            };
            if g::distance(s, e) <= DEGENERATE || g::dot(g::sub(e, s), g::sub(*end, *start)) <= 0.0
            {
                return Err(PAST_CORNER);
            }
            Ok(Geometry::Line { start: s, end: e })
        }
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            let near = |to: f64, around: f64| to + TAU * ((around - to) / TAU).round();
            let theta = g::angle(*center, x);
            let (s, e) = if pos == PointPos::Start {
                (near(theta, *start_angle), *end_angle)
            } else {
                (*start_angle, near(theta, *end_angle))
            };
            if e - s <= 1e-9 || e - s >= TAU {
                return Err(PAST_CORNER);
            }
            Ok(Geometry::Arc {
                center: *center,
                radius: *radius,
                start_angle: s,
                end_angle: e,
            })
        }
        Geometry::BSpline { .. } => {
            let n = Nurbs::of(c).ok_or(NO_CURVE)?;
            let (a, b) = n.domain();
            let (u, _) = n.closest(x);
            let eps = 1e-9 * (b - a);
            let keep_head = pos == PointPos::End;
            if keep_head && u >= b - eps || !keep_head && u <= a + eps {
                return Ok(c.clone());
            }
            if keep_head && u <= a + eps || !keep_head && u >= b - eps {
                return Err(PAST_CORNER);
            }
            let (head, tail) = n.split(u).ok_or(PAST_CORNER)?;
            let mut kept = if keep_head { head } else { tail };
            // exactly at the corner, as the next piece is
            if keep_head {
                *kept.poles.last_mut().ok_or(NO_CURVE)? = x;
            } else {
                kept.poles[0] = x;
            }
            Ok(kept.geometry())
        }
        _ => Err(NO_CURVE),
    }
}

/// Which side of a run `p` is: positive to its left as the chain runs it,
/// at the run's point nearest `p`; `None` on it, or for a point.
pub fn side_of(run: &Run, p: Point2) -> Option<f64> {
    let (foot, way) = match &run.geometry {
        Geometry::Line { start, end } => (
            g::closest_on_segment(p, *start, *end).0,
            g::normalize(g::sub(*end, *start))?,
        ),
        Geometry::Arc { center, radius, .. } | Geometry::Circle { center, radius } => {
            let foot = g::closest_on_circle(p, *center, *radius);
            (foot, ccw(g::angle(*center, foot)))
        }
        Geometry::Ellipse { .. } | Geometry::EllipticalArc { .. } => {
            let (f, _, _) = Frame::of(&run.geometry)?;
            let t = f.closest(p);
            (f.point(t), g::normalize(f.tangent(t))?)
        }
        Geometry::BSpline { .. } => {
            let n = Nurbs::of(&run.geometry)?;
            let (u, _) = n.closest(p);
            (n.point(u), way(&n, u)?)
        }
        Geometry::Point { .. } => return None,
    };
    let way = if run.reversed {
        g::scale(way, -1.0)
    } else {
        way
    };
    let s = g::cross(way, g::sub(p, foot));
    (s != 0.0).then_some(s.signum())
}

// ------------------------------------------------------------ the relation

/// The offset an `Offset` tie is of, by its first curve's
/// offset: the tie's `third`, or, a corner's round, the third of the tie
/// of the curve whose end it rounds.
pub fn offset_of(state: &SketchState, c: &Constraint) -> Option<GeoId> {
    if c.kind != ConstraintKind::Offset {
        return None;
    }
    if c.first.pos == PointPos::None {
        return c.third.map(|t| t.geo);
    }
    let curve = GeoRef {
        geo: c.first.geo,
        pos: PointPos::None,
    };
    state
        .constraints
        .iter()
        .find(|o| o.kind == ConstraintKind::Offset && o.first == curve)
        .and_then(|o| o.third.map(|t| t.geo))
}

/// Every tie of the offset `key` (its first curve's offset).
pub fn ties_of(state: &SketchState, key: GeoId) -> Vec<&Constraint> {
    state
        .constraints
        .iter()
        .filter(|c| offset_of(state, c) == Some(key))
        .collect()
}

/// `ops` with a change to a tie of an offset made to every tie of it: a new distance, each keeping its side; a deletion;
/// driving or driven; an expression. The app shows an offset as one
/// relation and one dimension, its first curve's tie. A relation's id is
/// its place, so deleting one moves those after it down: the batch's
/// deletions go together, the last first, where its first one was.
pub fn together(state: &SketchState, ops: Vec<SketchOp>) -> Vec<SketchOp> {
    let out = each_tie(state, ops);
    let mut gone: Vec<ConstraintId> = out
        .iter()
        .filter_map(|op| match op {
            SketchOp::DeleteConstraint { constraint } => Some(*constraint),
            _ => None,
        })
        .collect();
    let Some(first) = out
        .iter()
        .position(|op| matches!(op, SketchOp::DeleteConstraint { .. }))
    else {
        return out;
    };
    gone.sort_by(|a, b| b.cmp(a));
    gone.dedup();
    let mut ordered: Vec<SketchOp> = Vec::with_capacity(out.len());
    for (k, op) in out.into_iter().enumerate() {
        if k == first {
            ordered.extend(
                gone.iter()
                    .map(|&constraint| SketchOp::DeleteConstraint { constraint }),
            );
        }
        if !matches!(op, SketchOp::DeleteConstraint { .. }) {
            ordered.push(op);
        }
    }
    ordered
}

/// `ops`, each change to a tie of an offset made to every tie of it.
fn each_tie(state: &SketchState, ops: Vec<SketchOp>) -> Vec<SketchOp> {
    let mut out: Vec<SketchOp> = Vec::with_capacity(ops.len());
    let mut deleted: Vec<ConstraintId> = vec![];
    for op in ops {
        let id = match &op {
            SketchOp::SetDatum { constraint, .. }
            | SketchOp::DeleteConstraint { constraint }
            | SketchOp::SetDriving { constraint, .. }
            | SketchOp::SetExpression { constraint, .. } => Some(*constraint),
            _ => None,
        };
        let ties: Vec<&Constraint> = id
            .and_then(|id| state.constraints.iter().find(|c| c.id == id))
            .and_then(|c| offset_of(state, c))
            .map(|key| ties_of(state, key))
            .unwrap_or_default();
        if ties.is_empty() {
            if let SketchOp::DeleteConstraint { constraint } = &op {
                if deleted.contains(constraint) {
                    continue;
                }
                deleted.push(*constraint);
            }
            out.push(op);
            continue;
        }
        for t in ties {
            let each = match &op {
                SketchOp::SetDatum { value, .. } => SketchOp::SetDatum {
                    constraint: t.id,
                    value: t.value.unwrap_or(1.0).signum() * value.abs(),
                },
                SketchOp::DeleteConstraint { .. } => {
                    if deleted.contains(&t.id) {
                        continue;
                    }
                    deleted.push(t.id);
                    SketchOp::DeleteConstraint { constraint: t.id }
                }
                SketchOp::SetDriving { driving, .. } => SketchOp::SetDriving {
                    constraint: t.id,
                    driving: *driving,
                },
                SketchOp::SetExpression { expression, .. } => SketchOp::SetExpression {
                    constraint: t.id,
                    expression: expression.clone(),
                },
                _ => continue,
            };
            if !out.contains(&each) {
                out.push(each);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spline(poles: Vec<Point2>, degree: u32) -> Geometry {
        crate::spline::by_poles_of_degree(&poles, degree as usize).expect("a spline")
    }

    /// The largest distance from points along `curve` to the curve `d`
    /// from `from` (each point's distance to `from` less `d`): to a spline
    /// its nearest point found by Newton's method, not its polyline.
    fn strays(curve: &Geometry, from: &Geometry, d: f64) -> f64 {
        let along = crate::spline::sample(curve, 64).expect("samples");
        let exact = Nurbs::of(from);
        along
            .iter()
            .map(|p| {
                let to = match &exact {
                    Some(n) => n.closest(*p).1,
                    None => g::distance_to_curve(*p, from),
                };
                (to - d.abs()).abs()
            })
            .fold(0.0, f64::max)
    }

    /// An offset keeps its curve's degree. A degree-5 curve by control
    /// points and a cubic offset each to a spline of their own degree,
    /// within the tolerance of the true offset, their ends where the true
    /// offset's are.
    #[test]
    fn a_spline_offsets_to_a_spline_of_its_degree_within_the_tolerance() {
        let poles = vec![
            [0.0, 0.0],
            [10.0, 20.0],
            [25.0, -5.0],
            [40.0, 15.0],
            [55.0, 0.0],
            [70.0, 10.0],
        ];
        for degree in [3, 5] {
            let c = spline(poles.clone(), degree);
            for d in [2.0, -3.0] {
                let tol = tolerance(80.0);
                let o = offset_curve(&c, d, tol).expect("offset");
                let Geometry::BSpline { degree: got, .. } = &o else {
                    panic!("a spline")
                };
                assert_eq!(*got, degree, "its degree");
                // checked at its own samples; between them a little more
                assert!(strays(&o, &c, d) <= 2.0 * tol, "{}", strays(&o, &c, d));
                let (w, _) = directions(&c).unwrap();
                let start = g::point_of(&o, PointPos::Start).unwrap();
                let want = g::add(poles[0], g::scale(g::perp(w), d));
                assert!(g::distance(start, want) < 1e-9);
            }
        }
    }

    /// A curve offset inward past its tightest radius would fold back:
    /// refused, saying so.
    #[test]
    fn past_the_tightest_bend_is_refused() {
        let c = spline(vec![[0.0, 0.0], [10.0, 30.0], [20.0, 0.0]], 2);
        // it turns right (clockwise) at its top, tightly
        assert_eq!(offset_curve(&c, -20.0, 1e-4), Err(PAST_BEND));
        assert!(offset_curve(&c, 20.0, 1e-4).is_ok());
    }

    /// An ellipse offsets to a closed cubic, the same distance all round.
    #[test]
    fn an_ellipse_offsets_to_a_closed_cubic() {
        let e = Geometry::Ellipse {
            center: [5.0, 5.0],
            major_radius: 20.0,
            minor_radius: 10.0,
            angle: 0.3,
        };
        let tol = tolerance(40.0);
        let o = offset_curve(&e, -4.0, tol).expect("offset");
        assert!(
            strays(&o, &e, -4.0) <= 2.0 * tol,
            "{}",
            strays(&o, &e, -4.0)
        );
        let (s, t) = (
            g::point_of(&o, PointPos::Start).unwrap(),
            g::point_of(&o, PointPos::End).unwrap(),
        );
        assert!(g::distance(s, t) < 1e-9, "closed");
    }

    fn run(geometry: Geometry) -> Run {
        Run {
            geometry,
            reversed: false,
        }
    }

    /// A line and an arc meeting at a corner: offset outside the corner
    /// they are carried on to meet; inside it, cut back to where they cross.
    #[test]
    fn a_line_and_an_arc_at_a_corner_meet_carried_on_or_cut_back() {
        // along x to (10, 0), then an arc up and back about (10, 5)... a
        // corner: the arc starts going up-right
        let line = Geometry::Line {
            start: [0.0, 0.0],
            end: [10.0, 0.0],
        };
        let arc = Geometry::Arc {
            center: [20.0, 0.0],
            radius: 10.0,
            start_angle: PI / 2.0,
            end_angle: PI,
        };
        // the arc runs from (20, 10) to (10, 0): reversed it starts at (10, 0)
        let chain = [
            run(line),
            Run {
                geometry: arc,
                reversed: true,
            },
        ];
        for d in [1.0, -1.0] {
            let o = offset_chain(&chain, false, d).expect("offset");
            assert_eq!(o.pieces.len(), 2, "no round: {d}");
            let a = travel_end(&o.pieces[0]).unwrap();
            let b = travel_start(&o.pieces[1]).unwrap();
            assert!(g::distance(a, b) < 1e-9, "they meet: {d}");
            // 1 from the line's carrier: outside the corner the meeting is
            // past the line's end, where the offsets are carried on to
            let off = g::distance_to_line(a, [0.0, 0.0], [10.0, 0.0]);
            assert!((off - 1.0).abs() < 1e-9, "{d}: {off}");
        }
    }

    /// A spline after a line at a corner, offset outside it: joined by an
    /// arc about the corner, as far from it as the offset.
    #[test]
    fn a_spline_after_a_line_outside_a_corner_is_joined_round_it() {
        let line = Geometry::Line {
            start: [-10.0, 0.0],
            end: [0.0, 0.0],
        };
        let s = spline(vec![[0.0, 0.0], [5.0, 10.0], [15.0, 12.0], [20.0, 20.0]], 3);
        let chain = [run(line), run(s)];
        // the chain turns left at the corner: its right is outside
        let o = offset_chain(&chain, false, -2.0).expect("offset");
        assert_eq!(o.pieces.len(), 3);
        let Geometry::Arc { center, radius, .. } = o.pieces[1].geometry else {
            panic!("a round")
        };
        assert!(g::distance(center, [0.0, 0.0]) < 1e-12 && (radius - 2.0).abs() < 1e-12);
        assert!(matches!(
            o.pieces[1].source,
            Source::Corner {
                after: 0,
                inside: false
            }
        ));
        for k in 0..2 {
            let a = travel_end(&o.pieces[k]).unwrap();
            let b = travel_start(&o.pieces[k + 1]).unwrap();
            assert!(g::distance(a, b) < 1e-9, "join {k}");
        }
        // inside the corner: cut back to where they cross
        let o = offset_chain(&chain, false, 2.0).expect("offset");
        assert_eq!(o.pieces.len(), 2);
        let a = travel_end(&o.pieces[0]).unwrap();
        let b = travel_start(&o.pieces[1]).unwrap();
        assert!(g::distance(a, b) < 1e-7, "{a:?} {b:?}");
    }
}
