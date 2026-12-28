//! B-splines in the sketch: the curve through clicked points (the Spline
//! tool), and points along any B-spline, to draw, pick and snap to it.
//!
//! The protocol carries a B-spline as poles, knots and multiplicities
//! (FreeCAD's form, [`Geometry::BSpline`]), not as the points a user
//! clicked: [`interpolate`] turns the clicks into that form here, so the
//! spline needs nothing new from the protocol or the engine. It is clamped
//! (it starts and ends on its first and last pole, which are the first and
//! last click), cubic once there are four points, parametrised by chord
//! length with knots averaged from the parameters (Piegl and Tiller, The
//! NURBS Book, 9.2.1): the usual choice, which keeps the curve from
//! overshooting where the points are unevenly spaced. FreeCAD 1.1.4 takes
//! such a curve as sketch geometry, solves it, and holds its ends with
//! Coincident and Tangent (checked with `freecadcmd`).

use crate::geometry;
use cad_protocol::sketch::{Geometry, Point2};

/// Highest degree the Spline tool makes.
pub const DEGREE: usize = 3;

/// The degrees a curve by control points takes (Curve (Control Point)): 2 to 7, as Style Spline goes to 7.
pub const DEGREES: std::ops::RangeInclusive<usize> = 2..=7;

/// The clamped B-spline whose control points are `points`, in order (the
/// Bezier tool: Style Spline, a curve by control
/// points): cubic once there are four (four make one Bezier segment),
/// uniform knots, starting and ending on its first and last control
/// point. `None` for fewer than two points or two consecutive points at
/// the same place.
pub fn by_poles(points: &[Point2]) -> Option<Geometry> {
    by_poles_of_degree(points, DEGREE)
}

/// [`by_poles`] of `degree`, or less where there are too few points for
/// it (`degree + 1` make one Bezier segment).
pub fn by_poles_of_degree(points: &[Point2], degree: usize) -> Option<Geometry> {
    let n = points.len();
    if n < 2
        || degree == 0
        || points
            .windows(2)
            .any(|w| geometry::distance(w[0], w[1]) < 1e-9)
    {
        return None;
    }
    let p = degree.min(n - 1);
    // n - p + 1 distinct knots, the ends p + 1 times.
    let spans = n - p;
    let knots: Vec<f64> = (0..=spans).map(|i| i as f64 / spans as f64).collect();
    let mut multiplicities = vec![1u32; knots.len()];
    multiplicities[0] = (p + 1) as u32;
    *multiplicities.last_mut()? = (p + 1) as u32;
    Some(Geometry::BSpline {
        poles: points.to_vec(),
        weights: vec![],
        knots,
        multiplicities,
        degree: p as u32,
        periodic: false,
    })
}

/// The clamped B-spline through `points`, in order. `None` for fewer than
/// two points or two consecutive points at the same place.
pub fn interpolate(points: &[Point2]) -> Option<Geometry> {
    let chords: Vec<f64> = points
        .windows(2)
        .map(|w| geometry::distance(w[0], w[1]))
        .collect();
    let (fit, knots, multiplicities, p) = through(
        points.len(),
        &chords,
        &[
            points.iter().map(|q| q[0]).collect(),
            points.iter().map(|q| q[1]).collect(),
        ],
    )?;
    let n = points.len();
    let mut poles: Vec<Point2> = (0..n).map(|i| [fit[0][i], fit[1][i]]).collect();
    // Exactly on the clicks, whatever the rounding.
    poles[0] = points[0];
    poles[n - 1] = points[n - 1];
    Some(Geometry::BSpline {
        poles,
        weights: vec![1.0; n],
        knots,
        multiplicities,
        degree: p as u32,
        periodic: false,
    })
}

/// [`interpolate`] in space: the curve of a 3D sketch through what was clicked,
/// its parameters from how far apart they really are.
pub fn interpolate_space(points: &[[f64; 3]]) -> Option<cad_protocol::sketch::SpaceShape> {
    let chords: Vec<f64> = points
        .windows(2)
        .map(|w| {
            let d = [w[1][0] - w[0][0], w[1][1] - w[0][1], w[1][2] - w[0][2]];
            (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
        })
        .collect();
    let (fit, knots, multiplicities, p) = through(
        points.len(),
        &chords,
        &[
            points.iter().map(|q| q[0]).collect(),
            points.iter().map(|q| q[1]).collect(),
            points.iter().map(|q| q[2]).collect(),
        ],
    )?;
    let n = points.len();
    let mut poles: Vec<[f64; 3]> = (0..n).map(|i| [fit[0][i], fit[1][i], fit[2][i]]).collect();
    poles[0] = points[0];
    poles[n - 1] = points[n - 1];
    Some(cad_protocol::sketch::SpaceShape::BSpline {
        poles,
        weights: vec![1.0; n],
        knots,
        multiplicities,
        degree: p as u32,
    })
}

/// A clamped interpolation of `n` places, each coordinate a list: the poles of
/// each coordinate, the knots, their multiplicities and the degree.
type Through = (Vec<Vec<f64>>, Vec<f64>, Vec<u32>, usize);

fn through(n: usize, chords: &[f64], coords: &[Vec<f64>]) -> Option<Through> {
    if n < 2 {
        return None;
    }
    let p = DEGREE.min(n - 1);
    // Chord-length parameters.
    if chords.iter().any(|c| *c < 1e-9) {
        return None;
    }
    let total: f64 = chords.iter().sum();
    let mut params = Vec::with_capacity(n);
    params.push(0.0);
    let mut run = 0.0;
    for c in &chords[..n - 2] {
        run += c;
        params.push(run / total);
    }
    params.push(1.0);
    // Knots by averaging: p + 1 zeros, n - 1 - p inner knots, p + 1 ones.
    let inner: Vec<f64> = (1..n - p)
        .map(|j| params[j..j + p].iter().sum::<f64>() / p as f64)
        .collect();
    let mut flat = vec![0.0; p + 1];
    flat.extend(&inner);
    flat.extend(std::iter::repeat_n(1.0, p + 1));

    // The curve at parameter k passes through point k.
    let mut a = vec![vec![0.0; n]; n];
    for (k, &u) in params.iter().enumerate() {
        let span = find_span(n - 1, p, u, &flat);
        for (i, v) in basis(span, u, p, &flat).into_iter().enumerate() {
            a[k][span - p + i] = v;
        }
    }
    let fit = coords
        .iter()
        .map(|c| solve(a.clone(), c.clone()))
        .collect::<Option<Vec<Vec<f64>>>>()?;
    let mut knots = vec![0.0];
    knots.extend(&inner);
    knots.push(1.0);
    let mut multiplicities = vec![p as u32 + 1];
    multiplicities.extend(std::iter::repeat_n(1, inner.len()));
    multiplicities.push(p as u32 + 1);
    Some((fit, knots, multiplicities, p))
}

/// Points along a B-spline, `per_span` to each knot span; `None` for other
/// geometry and for what this cannot evaluate (a periodic spline, knots
/// that do not fit the poles): callers fall back to the poles.
pub fn sample(g: &Geometry, per_span: usize) -> Option<Vec<Point2>> {
    let Geometry::BSpline {
        poles,
        weights,
        knots,
        multiplicities,
        degree,
        periodic,
    } = g
    else {
        return None;
    };
    let p = *degree as usize;
    if *periodic || poles.is_empty() || knots.len() != multiplicities.len() {
        return None;
    }
    let flat: Vec<f64> = knots
        .iter()
        .zip(multiplicities)
        .flat_map(|(k, m)| std::iter::repeat_n(*k, *m as usize))
        .collect();
    if flat.len() != poles.len() + p + 1 {
        return None;
    }
    let w = |i: usize| weights.get(i).copied().unwrap_or(1.0);
    let n = poles.len() - 1;
    let (u0, u1) = (flat[p], flat[n + 1]);
    let spans = knots.windows(2).filter(|k| k[1] > k[0]).count().max(1);
    let count = (spans * per_span.max(1)).max(2);
    let at = |u: f64| {
        let span = find_span(n, p, u, &flat);
        let b = basis(span, u, p, &flat);
        let (mut x, mut y, mut d) = (0.0, 0.0, 0.0);
        for (i, v) in b.iter().enumerate() {
            let k = span - p + i;
            let vw = v * w(k);
            x += vw * poles[k][0];
            y += vw * poles[k][1];
            d += vw;
        }
        if d.abs() < 1e-300 {
            poles[span.min(n)]
        } else {
            [x / d, y / d]
        }
    };
    Some(
        (0..=count)
            .map(|i| at(u0 + (u1 - u0) * i as f64 / count as f64))
            .collect(),
    )
}

/// Points along a B-spline fine enough to draw and pick, or its poles when
/// it cannot be evaluated.
pub fn points(g: &Geometry) -> Vec<Point2> {
    sample(g, 24).unwrap_or_else(|| match g {
        Geometry::BSpline { poles, .. } => poles.clone(),
        _ => Vec::new(),
    })
}

/// Knots closer than this are one knot of higher multiplicity.
const KNOT_EPS: f64 = 1e-12;

/// A clamped B-spline as the maths wants it: its knots
/// flat, each repeated by its multiplicity, and a weight for every pole.
/// Editing a curve by its control points (insert, delete, change the
/// degree) and its curvature work on this; [`Nurbs::geometry`] gives the
/// protocol's form back. The edits work in homogeneous coordinates (each
/// pole times its weight, and the weight), so a rational curve keeps its
/// shape as a plain one does.
#[derive(Clone, Debug, PartialEq)]
pub struct Nurbs {
    pub degree: usize,
    pub poles: Vec<Point2>,
    pub weights: Vec<f64>,
    pub flat: Vec<f64>,
}

/// A B-spline in space, to find points on: a 3D sketch's curve, a model's edge.
#[derive(Clone, Debug, PartialEq)]
pub struct Nurbs3 {
    degree: usize,
    poles: Vec<[f64; 3]>,
    weights: Vec<f64>,
    flat: Vec<f64>,
}

impl Nurbs3 {
    pub fn new(
        poles: &[[f64; 3]],
        weights: &[f64],
        knots: &[f64],
        multiplicities: &[u32],
        degree: u32,
    ) -> Option<Nurbs3> {
        let mut flat = vec![];
        for (k, m) in knots.iter().zip(multiplicities) {
            flat.extend(std::iter::repeat_n(*k, *m as usize));
        }
        let degree = degree as usize;
        (degree >= 1 && flat.len() == poles.len() + degree + 1).then(|| Nurbs3 {
            degree,
            poles: poles.to_vec(),
            weights: weights.to_vec(),
            flat,
        })
    }

    pub fn range(&self) -> (f64, f64) {
        (self.flat[self.degree], self.flat[self.poles.len()])
    }

    pub fn at(&self, u: f64) -> [f64; 3] {
        let (lo, hi) = self.range();
        let u = u.clamp(lo, hi);
        let span = find_span(self.poles.len() - 1, self.degree, u, &self.flat);
        let n = basis(span, u, self.degree, &self.flat);
        let (mut sum, mut total) = ([0.0; 3], 0.0);
        for (j, v) in n.iter().enumerate() {
            let i = span - self.degree + j;
            let w = self.weights.get(i).copied().unwrap_or(1.0) * v;
            total += w;
            for (s, p) in sum.iter_mut().zip(self.poles[i]) {
                *s += w * p;
            }
        }
        [sum[0] / total, sum[1] / total, sum[2] / total]
    }

    /// Its points, `per_span` to each knot span, the last at its end.
    pub fn sample(&self, per_span: usize) -> Vec<[f64; 3]> {
        let mut knots = self.flat[self.degree..=self.poles.len()].to_vec();
        knots.dedup();
        let mut out = vec![];
        for w in knots.windows(2) {
            for i in 0..per_span {
                out.push(self.at(w[0] + (w[1] - w[0]) * i as f64 / per_span as f64));
            }
        }
        out.push(self.at(self.range().1));
        out
    }
}

type Homogeneous = [f64; 3];

fn lerp3(a: Homogeneous, b: Homogeneous, t: f64) -> Homogeneous {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// The B-spline of degree `p` on `flat` with homogeneous poles `hw`, at
/// `u`.
fn eval_h(p: usize, hw: &[Homogeneous], flat: &[f64], u: f64) -> Homogeneous {
    let n = hw.len() - 1;
    let span = find_span(n, p, u, flat);
    let mut out = [0.0; 3];
    for (j, b) in basis(span, u, p, flat).into_iter().enumerate() {
        let q = hw[span - p + j];
        for (o, v) in out.iter_mut().zip(q) {
            *o += b * v;
        }
    }
    out
}

/// The derivative of a B-spline (its hodograph, The NURBS Book 3.3): of
/// degree `p - 1`, on the knots without their first and last.
fn hodograph(p: usize, hw: &[Homogeneous], flat: &[f64]) -> (Vec<Homogeneous>, Vec<f64>) {
    let poles = (0..hw.len() - 1)
        .map(|i| {
            let d = flat[i + p + 1] - flat[i + 1];
            if d.abs() < 1e-300 {
                [0.0; 3]
            } else {
                let f = p as f64 / d;
                [
                    (hw[i + 1][0] - hw[i][0]) * f,
                    (hw[i + 1][1] - hw[i][1]) * f,
                    (hw[i + 1][2] - hw[i][2]) * f,
                ]
            }
        })
        .collect();
    (poles, flat[1..flat.len() - 1].to_vec())
}

/// Distinct knots of a flat knot vector with their multiplicities.
fn grouped(flat: &[f64]) -> (Vec<f64>, Vec<u32>) {
    let mut knots: Vec<f64> = Vec::new();
    let mut mults: Vec<u32> = Vec::new();
    for &k in flat {
        match (knots.last(), mults.last_mut()) {
            (Some(&l), Some(m)) if (k - l).abs() <= KNOT_EPS => *m += 1,
            _ => {
                knots.push(k);
                mults.push(1);
            }
        }
    }
    (knots, mults)
}

/// A clamped flat knot vector of degree `p` over the distinct `knots`,
/// the inner ones each `inner(m)` times for their old multiplicity `m`.
fn clamped(p: usize, knots: &[f64], mults: &[u32], inner: impl Fn(u32) -> u32) -> Vec<f64> {
    let mut flat = Vec::new();
    let last = knots.len() - 1;
    for (i, (&k, &m)) in knots.iter().zip(mults).enumerate() {
        let times = if i == 0 || i == last {
            p as u32 + 1
        } else {
            inner(m)
        };
        flat.extend(std::iter::repeat_n(k, times as usize));
    }
    flat
}

impl Nurbs {
    /// `None` for anything but a clamped (not periodic) B-spline whose
    /// knots fit its poles.
    pub fn of(g: &Geometry) -> Option<Self> {
        let Geometry::BSpline {
            poles,
            weights,
            knots,
            multiplicities,
            degree,
            periodic,
        } = g
        else {
            return None;
        };
        let p = *degree as usize;
        if *periodic || p == 0 || poles.len() < 2 || knots.len() != multiplicities.len() {
            return None;
        }
        let flat: Vec<f64> = knots
            .iter()
            .zip(multiplicities)
            .flat_map(|(k, m)| std::iter::repeat_n(*k, *m as usize))
            .collect();
        if flat.len() != poles.len() + p + 1 {
            return None;
        }
        let weights = (0..poles.len())
            .map(|i| weights.get(i).copied().unwrap_or(1.0))
            .collect();
        Some(Self {
            degree: p,
            poles: poles.clone(),
            weights,
            flat,
        })
    }

    pub fn geometry(&self) -> Geometry {
        let (knots, multiplicities) = grouped(&self.flat);
        Geometry::BSpline {
            poles: self.poles.clone(),
            weights: self.weights.clone(),
            knots,
            multiplicities,
            degree: self.degree as u32,
            periodic: false,
        }
    }

    /// The distinct knots, in order.
    pub fn knots(&self) -> Vec<f64> {
        grouped(&self.flat).0
    }

    fn last(&self) -> usize {
        self.poles.len() - 1
    }

    /// The parameters it runs between.
    pub fn domain(&self) -> (f64, f64) {
        (self.flat[self.degree], self.flat[self.last() + 1])
    }

    fn homogeneous(&self) -> Vec<Homogeneous> {
        self.poles
            .iter()
            .zip(&self.weights)
            .map(|(p, w)| [p[0] * w, p[1] * w, *w])
            .collect()
    }

    fn from_homogeneous(degree: usize, hw: Vec<Homogeneous>, flat: Vec<f64>) -> Option<Self> {
        if hw
            .iter()
            .any(|h| h[2].is_nan() || h[2] <= 1e-12 || !h[0].is_finite() || !h[1].is_finite())
        {
            return None;
        }
        Some(Self {
            degree,
            poles: hw.iter().map(|h| [h[0] / h[2], h[1] / h[2]]).collect(),
            weights: hw.iter().map(|h| h[2]).collect(),
            flat,
        })
    }

    fn eval_h(&self, u: f64) -> Homogeneous {
        eval_h(self.degree, &self.homogeneous(), &self.flat, u)
    }

    /// The point at `u` and the first two derivatives there (zero where the
    /// degree has none).
    pub fn derivatives(&self, u: f64) -> [Point2; 3] {
        Evaluator::of(self).derivatives(u)
    }

    pub fn point(&self, u: f64) -> Point2 {
        let (a, b) = self.domain();
        let h = self.eval_h(u.clamp(a, b));
        [h[0] / h[2], h[1] / h[2]]
    }

    /// Signed curvature at `u` (1/mm): positive where the curve turns
    /// left (counter-clockwise) as the parameter runs.
    pub fn curvature(&self, u: f64) -> f64 {
        let [_, d1, d2] = self.derivatives(u);
        curvature(d1, d2)
    }

    /// The parameter of the curve's point nearest `p`, and how far away it
    /// is: the nearest of samples, refined by Newton's method.
    pub fn closest(&self, p: Point2) -> (f64, f64) {
        let at = Evaluator::of(self);
        let (a, b) = self.domain();
        let spans = self.knots().len().saturating_sub(1).max(1);
        let count = 32 * spans;
        let mut best = (a, f64::INFINITY);
        for i in 0..=count {
            let u = a + (b - a) * i as f64 / count as f64;
            let d = geometry::distance(at.derivatives(u)[0], p);
            if d < best.1 {
                best = (u, d);
            }
        }
        let mut u = best.0;
        for _ in 0..8 {
            let [c, d1, d2] = at.derivatives(u);
            let r = [c[0] - p[0], c[1] - p[1]];
            let f = r[0] * d1[0] + r[1] * d1[1];
            let df = d1[0] * d1[0] + d1[1] * d1[1] + r[0] * d2[0] + r[1] * d2[1];
            if df.abs() < 1e-300 {
                break;
            }
            let next = (u - f / df).clamp(a, b);
            if (next - u).abs() < 1e-14 {
                u = next;
                break;
            }
            u = next;
        }
        let d = geometry::distance(at.derivatives(u)[0], p);
        if d < best.1 { (u, d) } else { best }
    }

    /// The same curve with a knot more at `u` (Boehm's knot insertion, The
    /// NURBS Book A5.1): a control point more, the shape exactly as it
    /// was. The `degree - 1` control points about `u` give way to `degree`
    /// new ones on the legs of the control polygon between them; the others
    /// stay. `None` at an end, or where the knot is already as many times
    /// as the degree (more would break the curve).
    pub fn insert_knot(&self, u: f64) -> Option<Self> {
        let (a, b) = self.domain();
        if !(u > a + KNOT_EPS && u < b - KNOT_EPS) {
            return None;
        }
        let p = self.degree;
        let n = self.last();
        let existing = self
            .flat
            .iter()
            .copied()
            .find(|t| (t - u).abs() <= KNOT_EPS);
        let u = existing.unwrap_or(u);
        let s = self
            .flat
            .iter()
            .filter(|t| (*t - u).abs() <= KNOT_EPS)
            .count();
        if s >= p {
            return None;
        }
        let k = find_span(n, p, u, &self.flat);
        let hw = self.homogeneous();
        let q: Vec<Homogeneous> = (0..=n + 1)
            .map(|i| {
                if i + p <= k {
                    hw[i]
                } else if i > k - s {
                    hw[i - 1]
                } else {
                    let alpha = (u - self.flat[i]) / (self.flat[i + p] - self.flat[i]);
                    lerp3(hw[i - 1], hw[i], alpha)
                }
            })
            .collect();
        let mut flat = self.flat.clone();
        flat.insert(k + 1, u);
        Self::from_homogeneous(p, q, flat)
    }

    /// The curve cut in two at `u`, each piece the shape it was there (a
    /// spline split, as FreeCAD's `split`): the knot inserted until the
    /// curve passes through a control point at `u`, which both pieces
    /// then share, each clamped there. `None` at an end.
    pub fn split(&self, u: f64) -> Option<(Self, Self)> {
        let (a, b) = self.domain();
        if !(u > a + KNOT_EPS && u < b - KNOT_EPS) {
            return None;
        }
        let mut c = self.clone();
        while let Some(more) = c.insert_knot(u) {
            c = more;
        }
        let k = c.flat.iter().position(|t| (t - u).abs() <= KNOT_EPS)?;
        let u = c.flat[k];
        let s = c.flat[k..].iter().take_while(|t| **t == u).count();
        // there `degree` times: the curve is at control point k - 1
        if s != c.degree || k == 0 {
            return None;
        }
        let mut first = c.flat[..k + s].to_vec();
        first.push(u);
        let second: Vec<f64> = std::iter::once(u)
            .chain(c.flat[k..].iter().copied())
            .collect();
        Some((
            Self {
                degree: c.degree,
                poles: c.poles[..k].to_vec(),
                weights: c.weights[..k].to_vec(),
                flat: first,
            },
            Self {
                degree: c.degree,
                poles: c.poles[k - 1..].to_vec(),
                weights: c.weights[k - 1..].to_vec(),
                flat: second,
            },
        ))
    }

    /// The same curve run the other way: its parameter `u` is the new one's
    /// `-u`.
    pub fn reversed(&self) -> Self {
        Self {
            degree: self.degree,
            poles: self.poles.iter().rev().copied().collect(),
            weights: self.weights.iter().rev().copied().collect(),
            flat: self.flat.iter().rev().map(|k| -k).collect(),
        }
    }

    /// The piece of the curve between `u0` and `u1`, the shape it was there.
    pub fn between(&self, u0: f64, u1: f64) -> Option<Self> {
        let (a, b) = self.domain();
        if u1 - u0 <= KNOT_EPS {
            return None;
        }
        let upto = if u1 < b - KNOT_EPS {
            self.split(u1)?.0
        } else {
            self.clone()
        };
        if u0 > a + KNOT_EPS {
            Some(upto.split(u0)?.1)
        } else {
            Some(upto)
        }
    }

    /// The curve carried on past its end to parameter `to` (past its end's):
    /// its last span's polynomial, on, exactly (the blossom of it at the knots
    /// of the longer span, The NURBS Book 5.2, in homogeneous coordinates).
    /// What it was stays the shape it was.
    pub fn carried_past_end(&self, to: f64) -> Option<Self> {
        let (_, b) = self.domain();
        if to <= b {
            return None;
        }
        let p = self.degree;
        let n = self.poles.len();
        if n < p + 1 {
            return None;
        }
        let k = n - 1;
        // clamped there: the last span ends in its last knots
        if self.flat[k + 1..].iter().any(|t| *t != b) {
            return None;
        }
        let mut flat = self.flat.clone();
        flat[k + 1..].fill(to);
        let h = self.homogeneous();
        let blossom = |args: &[f64]| -> Homogeneous {
            let mut d: Vec<Homogeneous> = h[n - 1 - p..n].to_vec();
            for r in 1..=p {
                for j in (r..=p).rev() {
                    let lo = self.flat[j + k - p];
                    let hi = self.flat[j + 1 + k - r];
                    let alpha = (args[r - 1] - lo) / (hi - lo);
                    let before = d[j - 1];
                    for (x, b) in d[j].iter_mut().zip(before) {
                        *x = (1.0 - alpha) * b + alpha * *x;
                    }
                }
            }
            d[p]
        };
        let mut out = h.clone();
        for (i, slot) in out.iter_mut().enumerate().skip(n - p) {
            *slot = blossom(&flat[i + 1..i + 1 + p]);
        }
        Self::from_homogeneous(p, out, flat)
    }

    /// The curve carried on past its start to parameter `to` (before its
    /// start's), as [`Self::carried_past_end`].
    pub fn carried_past_start(&self, to: f64) -> Option<Self> {
        Some(self.reversed().carried_past_end(-to)?.reversed())
    }

    /// The parameter at which a knot inserted puts a new control point
    /// at `t` (0 to 1) along the leg from control point `leg - 1` to `leg`
    /// of the control polygon: there the new point lands on the leg.
    pub fn leg_parameter(&self, leg: usize, t: f64) -> Option<f64> {
        if leg == 0 || leg > self.last() {
            return None;
        }
        let p = self.degree;
        Some(self.flat[leg] + t * (self.flat[leg + p] - self.flat[leg]))
    }

    /// The curve on the knots `flat` of degree `q` nearest this one (least
    /// squares over samples at the same parameters), with the control
    /// points `fixed` (new index, homogeneous point) held where they are.
    /// Exact where this curve is one of those: degree elevation, a knot
    /// that could go without a change.
    fn fit(&self, q: usize, flat: Vec<f64>, fixed: &[(usize, Homogeneous)]) -> Option<Self> {
        let count = flat.len().checked_sub(q + 1)?;
        if count < 2 || count < q + 1 {
            return None;
        }
        let free: Vec<usize> = (0..count)
            .filter(|i| !fixed.iter().any(|(f, _)| f == i))
            .collect();
        let mut out: Vec<Homogeneous> = vec![[0.0; 3]; count];
        for (i, h) in fixed {
            out[*i] = *h;
        }
        if free.is_empty() {
            return Self::from_homogeneous(q, out, flat);
        }
        let column = |i: usize| free.iter().position(|f| *f == i);
        let (a, b) = self.domain();
        let spans = grouped(&flat).0.len().max(self.knots().len());
        let samples = (24 * spans).max(8 * count);
        let mut ata = vec![vec![0.0; free.len()]; free.len()];
        let mut atb = vec![[0.0; 3]; free.len()];
        for s in 0..=samples {
            let u = a + (b - a) * s as f64 / samples as f64;
            let target = self.eval_h(u);
            let span = find_span(count - 1, q, u, &flat);
            let row = basis(span, u, q, &flat);
            // what the held points already give
            let mut rest = target;
            for (j, v) in row.iter().enumerate() {
                let i = span - q + j;
                if column(i).is_none() {
                    for (r, x) in rest.iter_mut().zip(out[i]) {
                        *r -= v * x;
                    }
                }
            }
            for (j, v) in row.iter().enumerate() {
                let Some(cj) = column(span - q + j) else {
                    continue;
                };
                for (k, w) in row.iter().enumerate() {
                    if let Some(ck) = column(span - q + k) {
                        ata[cj][ck] += v * w;
                    }
                }
                for (acc, r) in atb[cj].iter_mut().zip(rest) {
                    *acc += v * r;
                }
            }
        }
        for c in 0..3 {
            let x = solve(ata.clone(), atb.iter().map(|r| r[c]).collect())?;
            for (k, i) in free.iter().enumerate() {
                out[*i][c] = x[k];
            }
        }
        Self::from_homogeneous(q, out, flat)
    }

    /// One degree more, the shape exactly as it was (degree elevation):
    /// each knot once more, so a control point more per segment.
    pub fn elevated(&self) -> Option<Self> {
        let (knots, mults) = grouped(&self.flat);
        let q = self.degree + 1;
        let flat = clamped(q, &knots, &mults, |m| m + 1);
        let hw = self.homogeneous();
        let ends = [(0, hw[0]), (flat.len() - q - 2, hw[self.last()])];
        self.fit(q, flat, &ends)
    }

    /// One degree less, approximated (the inverse of [`Self::elevated`]: a
    /// curve raised and lowered is the curve again): each inner knot once
    /// less where it is there more than once, so a control point less per
    /// segment; the ends stay. `None` below degree 1.
    pub fn lowered(&self) -> Option<Self> {
        if self.degree < 2 {
            return None;
        }
        let (knots, mults) = grouped(&self.flat);
        let q = self.degree - 1;
        let flat = clamped(q, &knots, &mults, |m| m.saturating_sub(1).max(1));
        let hw = self.homogeneous();
        let ends = [(0, hw[0]), (flat.len() - q - 2, hw[self.last()])];
        self.fit(q, flat, &ends)
    }

    /// Without control point `i`, the shape kept as far as it can be: the
    /// inner knot nearest that point goes (knot removal), its neighbours
    /// taking up the shape and the rest staying where they are; a single
    /// segment (a Bezier, no inner knot) drops a degree instead. `None`
    /// for an end (the curve ends there) or a curve with three control
    /// points or fewer.
    pub fn without_pole(&self, i: usize) -> Option<Self> {
        let n = self.last();
        if i == 0 || i >= n || self.poles.len() <= 3 {
            return None;
        }
        let p = self.degree;
        let hw = self.homogeneous();
        let inner: Vec<usize> = (p + 1..=n).collect();
        if inner.is_empty() {
            // One Bezier segment: a degree less, ends held.
            let q = p - 1;
            let (a, b) = self.domain();
            let mut flat = vec![a; q + 1];
            flat.extend(std::iter::repeat_n(b, q + 1));
            return self.fit(q, flat, &[(0, hw[0]), (q, hw[n])]);
        }
        // The knot whose removal takes control point `i` with it: control
        // points r - p ..= r - s give way, `i` best in their middle.
        let mut best: Option<(usize, usize, f64)> = None;
        for &r in &inner {
            let v = self.flat[r];
            // the last of a run of equal knots
            if r < n && (self.flat[r + 1] - v).abs() <= KNOT_EPS {
                continue;
            }
            let s = self
                .flat
                .iter()
                .filter(|t| (*t - v).abs() <= KNOT_EPS)
                .count();
            let (lo, hi) = (r - p, r - s);
            if i < lo || i > hi {
                continue;
            }
            let off = (i as f64 - (lo + hi) as f64 / 2.0).abs();
            if best.is_none_or(|(_, _, o)| off < o) {
                best = Some((r, s, off));
            }
        }
        let (r, s, _) = best?;
        let mut flat = self.flat.clone();
        flat.remove(r);
        let mut fixed: Vec<(usize, Homogeneous)> = (0..r - p).map(|j| (j, hw[j])).collect();
        fixed.extend((r - s + 1..=n).map(|j| (j - 1, hw[j])));
        self.fit(p, flat, &fixed)
    }

    /// A curvature comb (Show Curvature Combs):
    /// `per_span` teeth to each knot span, each from the curve along its
    /// normal, away from the centre of curvature, as long as the curvature
    /// there times `scale` (mm per 1/mm). Their tips, joined, are the
    /// comb's outline.
    pub fn comb(&self, per_span: usize, scale: f64) -> Vec<(Point2, Point2)> {
        let at = Evaluator::of(self);
        let knots = self.knots();
        let per_span = per_span.max(1);
        let mut out = Vec::new();
        for (k, w) in knots.windows(2).enumerate() {
            let first = if k == 0 { 0 } else { 1 };
            for i in first..=per_span {
                let u = w[0] + (w[1] - w[0]) * i as f64 / per_span as f64;
                let [c, d1, d2] = at.derivatives(u);
                let speed = d1[0].hypot(d1[1]);
                if speed < 1e-12 {
                    continue;
                }
                let normal = [-d1[1] / speed, d1[0] / speed];
                let k = curvature(d1, d2) * scale;
                out.push((c, [c[0] - normal[0] * k, c[1] - normal[1] * k]));
            }
        }
        out
    }

    /// The largest curvature anywhere along it (1/mm), sampled.
    pub fn max_curvature(&self) -> f64 {
        let at = Evaluator::of(self);
        let (a, b) = self.domain();
        let spans = self.knots().len().saturating_sub(1).max(1);
        let count = 64 * spans;
        (0..=count)
            .map(|i| {
                let [_, d1, d2] = at.derivatives(a + (b - a) * i as f64 / count as f64);
                curvature(d1, d2).abs()
            })
            .fold(0.0, f64::max)
    }

    /// How far `other` strays from this curve: the largest distance from a
    /// point of it to this curve's polyline (mm).
    pub fn deviation(&self, other: &Self) -> f64 {
        let (a, b) = self.domain();
        let line: Vec<Point2> = (0..=400)
            .map(|i| self.point(a + (b - a) * i as f64 / 400.0))
            .collect();
        let (c, d) = other.domain();
        (0..=200)
            .map(|i| {
                let q = other.point(c + (d - c) * i as f64 / 200.0);
                line.windows(2)
                    .map(|w| geometry::distance(q, geometry::closest_on_segment(q, w[0], w[1]).0))
                    .fold(f64::INFINITY, f64::min)
            })
            .fold(0.0, f64::max)
    }
}

/// Signed curvature from the first two derivatives (1/mm).
fn curvature(d1: Point2, d2: Point2) -> f64 {
    let speed = d1[0].hypot(d1[1]);
    if speed < 1e-12 {
        return 0.0;
    }
    (d1[0] * d2[1] - d1[1] * d2[0]) / speed.powi(3)
}

/// A curve made ready to evaluate with its derivatives at many places:
/// its homogeneous poles and their two hodographs worked out once, so each
/// place costs its own span's poles, not the whole curve's (a comb's teeth
/// and `max_curvature`'s samples, drawn every frame).
pub(crate) struct Evaluator<'a> {
    curve: &'a Nurbs,
    hw: Vec<Homogeneous>,
    h1: (Vec<Homogeneous>, Vec<f64>),
    h2: Option<(Vec<Homogeneous>, Vec<f64>)>,
}

impl<'a> Evaluator<'a> {
    pub(crate) fn of(curve: &'a Nurbs) -> Self {
        let p = curve.degree;
        let hw = curve.homogeneous();
        let h1 = hodograph(p, &hw, &curve.flat);
        let h2 = (p >= 2).then(|| hodograph(p - 1, &h1.0, &h1.1));
        Self { curve, hw, h1, h2 }
    }

    /// The point at `u`.
    pub(crate) fn point(&self, u: f64) -> Point2 {
        let (a, b) = self.curve.domain();
        let h = eval_h(self.curve.degree, &self.hw, &self.curve.flat, u.clamp(a, b));
        [h[0] / h[2], h[1] / h[2]]
    }

    pub(crate) fn derivatives(&self, u: f64) -> [Point2; 3] {
        let (a, b) = self.curve.domain();
        let u = u.clamp(a, b);
        let p = self.curve.degree;
        let a0 = eval_h(p, &self.hw, &self.curve.flat, u);
        let a1 = eval_h(p - 1, &self.h1.0, &self.h1.1, u);
        let a2 = match &self.h2 {
            Some((h2, f2)) => eval_h(p - 2, h2, f2, u),
            None => [0.0; 3],
        };
        // C = A / w, and its derivatives by the quotient rule.
        let w = a0[2];
        let c0 = [a0[0] / w, a0[1] / w];
        let c1 = [(a1[0] - a1[2] * c0[0]) / w, (a1[1] - a1[2] * c0[1]) / w];
        let c2 = [
            (a2[0] - 2.0 * a1[2] * c1[0] - a2[2] * c0[0]) / w,
            (a2[1] - 2.0 * a1[2] * c1[1] - a2[2] * c0[1]) / w,
        ];
        [c0, c1, c2]
    }
}

/// The knot span `u` lies in (The NURBS Book, A2.1); `n` is the last pole's
/// index.
pub(crate) fn find_span(n: usize, p: usize, u: f64, flat: &[f64]) -> usize {
    if u >= flat[n + 1] {
        return n;
    }
    if u <= flat[p] {
        return p;
    }
    let (mut low, mut high) = (p, n + 1);
    let mut mid = (low + high) / 2;
    while u < flat[mid] || u >= flat[mid + 1] {
        if u < flat[mid] {
            high = mid;
        } else {
            low = mid;
        }
        mid = (low + high) / 2;
    }
    mid
}

/// The `p + 1` basis functions that are not zero at `u` in `span`
/// (The NURBS Book, A2.2).
pub(crate) fn basis(span: usize, u: f64, p: usize, flat: &[f64]) -> Vec<f64> {
    let mut n = vec![0.0; p + 1];
    let mut left = vec![0.0; p + 1];
    let mut right = vec![0.0; p + 1];
    n[0] = 1.0;
    for j in 1..=p {
        left[j] = u - flat[span + 1 - j];
        right[j] = flat[span + j] - u;
        let mut saved = 0.0;
        for r in 0..j {
            let den = right[r + 1] + left[j - r];
            let temp = if den.abs() < 1e-300 { 0.0 } else { n[r] / den };
            n[r] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        n[j] = saved;
    }
    n
}

/// Solves `a x = b` by Gaussian elimination with partial pivoting.
fn solve(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        for row in col + 1..n {
            let f = a[row][col] / a[col][col];
            if f == 0.0 {
                continue;
            }
            let (above, below) = a.split_at_mut(row);
            for (x, p) in below[0][col..].iter_mut().zip(&above[col][col..]) {
                *x -= f * p;
            }
            b[row] -= f * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let s: f64 = (row + 1..n).map(|k| a[row][k] * x[k]).sum();
        x[row] = (b[row] - s) / a[row][row];
    }
    Some(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn passes_through(g: &Geometry, q: Point2) -> bool {
        let pts = sample(g, 400).unwrap();
        pts.windows(2)
            .map(|w| geometry::distance(q, geometry::closest_on_segment(q, w[0], w[1]).0))
            .fold(f64::INFINITY, f64::min)
            < 1e-3
    }

    #[test]
    fn a_cubic_through_five_points_passes_through_each() {
        let pts = [
            [0.0, 0.0],
            [10.0, 8.0],
            [25.0, 10.0],
            [32.0, -4.0],
            [50.0, 0.0],
        ];
        let g = interpolate(&pts).unwrap();
        let Geometry::BSpline {
            poles,
            knots,
            multiplicities,
            degree,
            periodic,
            weights,
        } = &g
        else {
            panic!()
        };
        assert_eq!(*degree, 3);
        assert!(!periodic);
        assert_eq!(poles.len(), 5);
        assert_eq!(weights, &vec![1.0; 5]);
        // clamped: p + 1 at each end, one inner knot
        assert_eq!(multiplicities, &vec![4, 1, 4]);
        assert_eq!(knots.len(), 3);
        assert!(knots[1] > 0.0 && knots[1] < 1.0);
        let flat: u32 = multiplicities.iter().sum();
        assert_eq!(flat as usize, poles.len() + 3 + 1, "FreeCAD's rule");
        assert_eq!(poles[0], pts[0]);
        assert_eq!(poles[4], pts[4]);
        for q in pts {
            assert!(passes_through(&g, q), "misses {q:?}");
        }
        // starts and ends where the clicks did
        let s = sample(&g, 10).unwrap();
        assert!(geometry::distance(s[0], pts[0]) < 1e-9);
        assert!(geometry::distance(*s.last().unwrap(), pts[4]) < 1e-9);
    }

    #[test]
    fn few_points_lower_the_degree() {
        let two = interpolate(&[[0.0, 0.0], [10.0, 0.0]]).unwrap();
        assert!(matches!(
            &two,
            Geometry::BSpline { degree: 1, poles, multiplicities, .. }
                if poles.len() == 2 && multiplicities == &vec![2, 2]
        ));
        let three = interpolate(&[[0.0, 0.0], [5.0, 5.0], [10.0, 0.0]]).unwrap();
        assert!(matches!(&three, Geometry::BSpline { degree: 2, .. }));
        assert!(passes_through(&three, [5.0, 5.0]));
        let four = interpolate(&[[0.0, 0.0], [5.0, 5.0], [10.0, 0.0], [15.0, 5.0]]).unwrap();
        assert!(
            matches!(&four, Geometry::BSpline { degree: 3, multiplicities, .. } if multiplicities == &vec![4, 4])
        );
        assert!(passes_through(&four, [10.0, 0.0]));
    }

    #[test]
    fn nothing_through_one_point_or_a_repeated_one() {
        assert!(interpolate(&[[1.0, 1.0]]).is_none());
        assert!(interpolate(&[[0.0, 0.0], [1.0, 1.0], [1.0, 1.0]]).is_none());
    }

    fn curve(poles: &[Point2]) -> Nurbs {
        Nurbs::of(&by_poles(poles).unwrap()).unwrap()
    }

    /// The largest distance between the two curves at the same parameters.
    fn apart(a: &Nurbs, b: &Nurbs) -> f64 {
        (0..=100)
            .map(|i| geometry::distance(a.point(i as f64 / 100.0), b.point(i as f64 / 100.0)))
            .fold(0.0, f64::max)
    }

    const WAVE: [Point2; 6] = [
        [0.0, 0.0],
        [10.0, 20.0],
        [25.0, 25.0],
        [40.0, -5.0],
        [55.0, 10.0],
        [70.0, 0.0],
    ];

    #[test]
    fn a_knot_inserted_keeps_the_shape_and_its_point_lands_on_the_leg() {
        let c = curve(&WAVE);
        // a third of the way along the leg from control point 2 to 3
        let u = c.leg_parameter(3, 1.0 / 3.0).unwrap();
        let more = c.insert_knot(u).unwrap();
        assert_eq!(more.poles.len(), 7);
        assert!(apart(&c, &more) < 1e-9, "the same curve");
        let on_leg = [
            WAVE[2][0] + (WAVE[3][0] - WAVE[2][0]) / 3.0,
            WAVE[2][1] + (WAVE[3][1] - WAVE[2][1]) / 3.0,
        ];
        assert!(
            more.poles
                .iter()
                .any(|p| geometry::distance(*p, on_leg) < 1e-9),
            "a new control point where the leg was clicked: {:?}",
            more.poles
        );
        // control points away from the knot stay
        assert_eq!(more.poles[0], WAVE[0]);
        assert_eq!(more.poles[6], WAVE[5]);
        assert!(c.insert_knot(0.0).is_none(), "not at an end");
        // a Bezier takes a knot too: one segment becomes two
        let bezier = curve(&WAVE[..4]);
        let split = bezier.insert_knot(0.5).unwrap();
        assert_eq!(split.knots(), vec![0.0, 0.5, 1.0]);
        assert!(apart(&bezier, &split) < 1e-9);
    }

    #[test]
    fn raising_the_degree_keeps_the_shape_and_lowering_undoes_it() {
        let c = curve(&WAVE);
        let up = c.elevated().unwrap();
        assert_eq!(up.degree, 4);
        // a control point more per segment: three segments
        assert_eq!(up.poles.len(), 6 + 3);
        assert!(apart(&c, &up) < 1e-7, "{}", apart(&c, &up));
        assert_eq!(up.poles[0], WAVE[0]);
        assert_eq!(*up.poles.last().unwrap(), WAVE[5]);
        let back = up.lowered().unwrap();
        assert_eq!(back.degree, 3);
        assert_eq!(back.poles.len(), 6);
        assert!(apart(&c, &back) < 1e-6, "{}", apart(&c, &back));
        for (a, b) in back.poles.iter().zip(&WAVE) {
            assert!(geometry::distance(*a, *b) < 1e-6, "{a:?} {b:?}");
        }
    }

    #[test]
    fn lowering_approximates_and_says_how_far() {
        let bezier = curve(&WAVE[..4]);
        let low = bezier.lowered().unwrap();
        assert_eq!((low.degree, low.poles.len()), (2, 3));
        assert_eq!(low.poles[0], WAVE[0]);
        assert_eq!(low.poles[2], WAVE[3]);
        let off = bezier.deviation(&low);
        assert!(off > 0.1 && off < 10.0, "an S cannot be a parabola: {off}");
        // a quadratic raised and lowered loses nothing
        let quad = curve(&WAVE[..3]);
        let round = quad.elevated().unwrap().lowered().unwrap();
        assert!(quad.deviation(&round) < 1e-6);
        assert!(curve(&WAVE[..2]).lowered().is_none(), "a line has no lower");
    }

    #[test]
    fn a_control_point_deleted_takes_its_neighbours_along_the_rest_stay() {
        let c = curve(&WAVE);
        let less = c.without_pole(2).unwrap();
        assert_eq!(less.poles.len(), 5);
        assert_eq!(less.degree, 3);
        assert_eq!(less.poles[0], WAVE[0]);
        assert_eq!(less.poles[4], WAVE[5]);
        assert!(
            !less
                .poles
                .iter()
                .any(|p| geometry::distance(*p, WAVE[2]) < 1e-6),
            "the deleted point is gone"
        );
        assert!(c.deviation(&less) < 10.0);
        assert!(c.without_pole(0).is_none(), "an end stays");
        assert!(c.without_pole(5).is_none(), "an end stays");
        // a Bezier drops a degree
        let bezier = curve(&WAVE[..4]);
        let fewer = bezier.without_pole(1).unwrap();
        assert_eq!((fewer.degree, fewer.poles.len()), (2, 3));
        assert!(curve(&WAVE[..3]).without_pole(1).is_none(), "three stay");
        // a knot inserted and its point deleted again: the curve as it was
        let u = c.leg_parameter(3, 0.5).unwrap();
        let more = c.insert_knot(u).unwrap();
        let new = more.poles.iter().position(|p| !WAVE.contains(p)).unwrap();
        let again = more.without_pole(new + 1).unwrap();
        assert!(c.deviation(&again) < 1e-6, "{}", c.deviation(&again));
    }

    /// Carried on past an end, it is the same curve where it was, the rest
    /// its last span's polynomial; a rational curve as a plain one.
    #[test]
    fn a_curve_carried_on_is_itself_where_it_was() {
        let g = by_poles(&[[0.0, 0.0], [8.0, 3.0], [15.0, -2.0], [24.0, 6.0]]).unwrap();
        let n = Nurbs::of(&g).unwrap();
        let (a, b) = n.domain();
        for long in [
            n.carried_past_end(b + 0.4).unwrap(),
            n.carried_past_start(a - 0.4).unwrap(),
        ] {
            for i in 0..=10 {
                let u = a + (b - a) * i as f64 / 10.0;
                let (p, q) = (n.point(u), long.point(u));
                assert!(geometry::distance(p, q) < 1e-9, "{u}: {p:?} {q:?}");
            }
            assert_eq!(long.poles.len(), n.poles.len());
        }
        let h = std::f64::consts::FRAC_1_SQRT_2;
        let arc = Nurbs {
            degree: 2,
            poles: vec![[10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            weights: vec![1.0, h, 1.0],
            flat: vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        };
        let on = arc.carried_past_end(1.3).unwrap();
        for i in 0..=13 {
            let p = on.point(i as f64 / 10.0);
            assert!((p[0].hypot(p[1]) - 10.0).abs() < 1e-9, "{i}: {p:?}");
        }
    }

    #[test]
    fn curvature_of_a_circle_built_from_a_rational_quadratic() {
        // A quarter of a circle of radius 10 about the origin.
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let arc = Nurbs::of(&Geometry::BSpline {
            poles: vec![[10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            weights: vec![1.0, w, 1.0],
            knots: vec![0.0, 1.0],
            multiplicities: vec![3, 3],
            degree: 2,
            periodic: false,
        })
        .unwrap();
        for i in 0..=10 {
            let u = i as f64 / 10.0;
            let p = arc.point(u);
            assert!((p[0].hypot(p[1]) - 10.0).abs() < 1e-9, "on the circle");
            assert!(
                (arc.curvature(u) - 0.1).abs() < 1e-9,
                "{}",
                arc.curvature(u)
            );
        }
        // counter-clockwise is positive; a straight line has none
        let line = curve(&[[0.0, 0.0], [10.0, 0.0], [20.0, 0.0]]);
        assert!(line.curvature(0.3).abs() < 1e-12);
        let (u, d) = arc.closest([20.0, 20.0]);
        assert!((u - 0.5).abs() < 1e-6 && (d - (800f64.sqrt() - 10.0)).abs() < 1e-6);
    }

    #[test]
    fn a_comb_stands_away_from_the_centre_of_curvature() {
        // The quarter circle above: centre at the origin, so the teeth
        // point outwards, each 0.1 * scale long.
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let arc = Nurbs::of(&Geometry::BSpline {
            poles: vec![[10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            weights: vec![1.0, w, 1.0],
            knots: vec![0.0, 1.0],
            multiplicities: vec![3, 3],
            degree: 2,
            periodic: false,
        })
        .unwrap();
        let teeth = arc.comb(8, 20.0);
        assert_eq!(teeth.len(), 9);
        for (base, tip) in teeth {
            assert!(
                (tip[0].hypot(tip[1]) - 12.0).abs() < 1e-9,
                "{base:?} {tip:?}"
            );
        }
        assert!((arc.max_curvature() - 0.1).abs() < 1e-9);
        // an S: teeth on either side, none at the inflection
        let s = curve(&[[0.0, 0.0], [10.0, 20.0], [20.0, -20.0], [30.0, 0.0]]);
        let teeth = s.comb(16, 100.0);
        let side = |(b, t): &(Point2, Point2)| (t[1] - b[1]).signum();
        assert!(side(&teeth[1]) != side(&teeth[teeth.len() - 2]));
        assert_eq!(s.comb(4, 1.0).len(), 5, "one span: its ends and between");
        assert_eq!(
            curve(&WAVE).comb(4, 1.0).len(),
            13,
            "three spans share their ends"
        );
    }

    #[test]
    fn the_degree_can_be_chosen_when_drawing() {
        let g = by_poles_of_degree(&WAVE, 5).unwrap();
        assert!(matches!(
            &g,
            Geometry::BSpline { degree: 5, multiplicities, .. } if multiplicities == &vec![6, 6]
        ));
        let g = by_poles_of_degree(&WAVE, 2).unwrap();
        assert!(matches!(&g, Geometry::BSpline { degree: 2, knots, .. } if knots.len() == 5));
        let g = by_poles_of_degree(&WAVE[..3], 5).unwrap();
        assert!(
            matches!(&g, Geometry::BSpline { degree: 2, .. }),
            "too few points for it"
        );
    }

    #[test]
    fn what_cannot_be_evaluated_falls_back_to_the_poles() {
        let periodic = Geometry::BSpline {
            poles: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]],
            weights: vec![],
            knots: vec![0.0, 1.0, 2.0, 3.0],
            multiplicities: vec![1, 1, 1, 1],
            degree: 2,
            periodic: true,
        };
        assert!(sample(&periodic, 8).is_none());
        assert_eq!(points(&periodic).len(), 3);
        assert!(sample(&Geometry::Point { at: [0.0, 0.0] }, 8).is_none());
    }
}
