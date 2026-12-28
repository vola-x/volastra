//! Fit Curve: curves of
//! a 3D sketch that run end to end (an edge duplicated into the Curves, a
//! chain of them) made one control point curve, a plain B-spline whose
//! control points shape it, as near them as a tolerance asks with as few
//! control points as do.
//!
//! The curves are sampled along their length; the fit is least squares
//! through the samples (The NURBS Book 9.4.1), its ends on the run's ends,
//! its knots spread by the averaging of (9.69), its parameters by chord
//! length. It takes more control points until no sample lies further from it
//! than the tolerance: growing by half again, then halving the gap between
//! the last that missed and the first that held.

use cad_protocol::sketch::{Point3, SpaceShape};

/// A fit: the curve, how many control points it has, and how far from the
/// curves it fitted it strays at most (at their samples).
#[derive(Clone, Debug, PartialEq)]
pub struct Fit {
    pub shape: SpaceShape,
    pub poles: usize,
    pub deviation: f64,
    /// Whether it keeps within the tolerance asked (else it is the nearest
    /// the most control points allowed make).
    pub within: bool,
}

/// The most control points a fit takes.
pub const MOST_POLES: usize = 200;

/// How near two ends are to be one.
pub(crate) const JOINED: f64 = 1e-6;

fn sub(a: Point3, b: Point3) -> Point3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn far(a: Point3, b: Point3) -> f64 {
    let d = sub(a, b);
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// Where a curve starts and ends (a whole circle both at its seam, where it
/// closes); `None` for a point or a face.
pub fn ends(shape: &SpaceShape) -> Option<(Point3, Point3)> {
    match shape {
        SpaceShape::Line { start, end } | SpaceShape::Arc { start, end, .. } => {
            Some((*start, *end))
        }
        SpaceShape::WholeCircle { start, .. } => Some((*start, *start)),
        SpaceShape::BSpline { poles, .. } => Some((*poles.first()?, *poles.last()?)),
        _ => None,
    }
}

/// The curves `shapes` in the order they run end to end, each with whether
/// it runs backwards there: from an end no other curve shares (any, where
/// they close round). `None` where they are not one run.
pub fn chain(shapes: &[SpaceShape]) -> Option<Vec<(usize, bool)>> {
    let ends: Vec<(Point3, Point3)> = shapes.iter().map(ends).collect::<Option<_>>()?;
    if ends.is_empty() {
        return None;
    }
    let shared = |p: Point3, me: usize| {
        ends.iter()
            .enumerate()
            .any(|(k, (s, e))| k != me && (far(*s, p) <= JOINED || far(*e, p) <= JOINED))
    };
    // an open end to start from: the curve's start, or its end (reversed)
    let first = (0..ends.len())
        .find_map(|k| {
            if !shared(ends[k].0, k) {
                Some((k, false))
            } else if !shared(ends[k].1, k) {
                Some((k, true))
            } else {
                None
            }
        })
        .unwrap_or((0, false));
    let mut order = vec![first];
    let mut used = vec![false; ends.len()];
    used[first.0] = true;
    let tip = |(k, back): (usize, bool)| if back { ends[k].0 } else { ends[k].1 };
    while order.len() < ends.len() {
        let at = tip(*order.last()?);
        let next = (0..ends.len()).filter(|k| !used[*k]).find_map(|k| {
            if far(ends[k].0, at) <= JOINED {
                Some((k, false))
            } else if far(ends[k].1, at) <= JOINED {
                Some((k, true))
            } else {
                None
            }
        })?;
        used[next.0] = true;
        order.push(next);
    }
    Some(order)
}

/// `n + 1` points along a curve from its start to its end, even in its
/// parameter.
pub fn along(shape: &SpaceShape, n: usize) -> Option<Vec<Point3>> {
    let shape = shape.as_spline();
    Some(match &shape {
        SpaceShape::Line { start, end } => (0..=n)
            .map(|i| {
                let t = i as f64 / n as f64;
                [
                    start[0] + (end[0] - start[0]) * t,
                    start[1] + (end[1] - start[1]) * t,
                    start[2] + (end[2] - start[2]) * t,
                ]
            })
            .collect(),
        SpaceShape::BSpline {
            poles,
            weights,
            knots,
            multiplicities,
            degree,
        } => {
            let curve = crate::spline::Nurbs3::new(poles, weights, knots, multiplicities, *degree)?;
            let (lo, hi) = curve.range();
            (0..=n)
                .map(|i| curve.at(lo + (hi - lo) * i as f64 / n as f64))
                .collect()
        }
        _ => return None,
    })
}

/// Points along the curves `shapes` run as `order` says, about `count` in
/// all, more along the longer, a joint once.
pub fn samples(
    shapes: &[SpaceShape],
    order: &[(usize, bool)],
    count: usize,
) -> Option<Vec<Point3>> {
    let length = |pts: &[Point3]| pts.windows(2).map(|w| far(w[0], w[1])).sum::<f64>();
    let rough: Vec<f64> = order
        .iter()
        .map(|(k, _)| along(&shapes[*k], 64).map(|p| length(&p)))
        .collect::<Option<_>>()?;
    let total: f64 = rough.iter().sum();
    if total <= 0.0 {
        return None;
    }
    let mut out: Vec<Point3> = vec![];
    for ((k, back), l) in order.iter().zip(&rough) {
        let n = ((count as f64 * l / total).round() as usize).max(16);
        let mut pts = along(&shapes[*k], n)?;
        if *back {
            pts.reverse();
        }
        let skip = usize::from(!out.is_empty());
        out.extend(pts.into_iter().skip(skip));
    }
    Some(out)
}

/// The control point curve of `degree` through `points` within `tolerance`
/// (the most control points [`MOST_POLES`] allow), its ends on theirs.
/// `None` where they do not make a curve (fewer than two, all in one place).
pub fn fit(points: &[Point3], degree: usize, tolerance: f64) -> Option<Fit> {
    if points.len() < 2 {
        return None;
    }
    let m = points.len() - 1;
    let mut u = vec![0.0; m + 1];
    for k in 1..=m {
        u[k] = u[k - 1] + far(points[k], points[k - 1]);
    }
    let total = u[m];
    if total <= 0.0 {
        return None;
    }
    for x in &mut u {
        *x /= total;
    }
    let p = degree.clamp(1, m);
    let most = MOST_POLES.min(m + 1).max(p + 1);
    let tolerance = tolerance.max(1e-9);
    let attempt = |n: usize| least_squares(points, &u, p, n);
    // grow by half again until it holds
    let mut missed = p; // control points known too few
    let mut n = p + 1;
    let mut best = attempt(n)?;
    while best.deviation > tolerance && n < most {
        missed = n;
        n = (n + n / 2 + 1).min(most);
        best = attempt(n)?;
    }
    if best.deviation > tolerance {
        return Some(Fit {
            within: false,
            ..best
        });
    }
    // fewer that still hold, between the last that missed and this
    let mut held = n;
    while held - missed > 1 {
        let mid = missed + (held - missed) / 2;
        let f = attempt(mid)?;
        if f.deviation <= tolerance {
            held = mid;
            best = f;
        } else {
            missed = mid;
        }
    }
    Some(Fit {
        within: true,
        ..best
    })
}

/// The least squares curve of degree `p` and `n` control points through
/// `points` at parameters `u`, its ends on theirs.
fn least_squares(points: &[Point3], u: &[f64], p: usize, n: usize) -> Option<Fit> {
    let m = points.len() - 1;
    let last = n - 1;
    // knots: clamped, the inner ones by averaging (9.69)
    let mut flat = vec![0.0; p + 1];
    let inner = last - p;
    let d = (m + 1) as f64 / (inner + 1) as f64;
    for j in 1..=inner {
        let i = (j as f64 * d).floor() as usize;
        let alpha = j as f64 * d - i as f64;
        let i = i.clamp(1, m);
        flat.push((1.0 - alpha) * u[i - 1] + alpha * u[i]);
    }
    flat.extend(std::iter::repeat_n(1.0, p + 1));
    let (q0, qm) = (points[0], points[m]);
    let mut poles = vec![q0; n];
    poles[last] = qm;
    if n > 2 {
        // the inner control points: (NᵀN) P = Nᵀ R
        let size = n - 2;
        let mut a = vec![vec![0.0; size]; size];
        let mut r = vec![[0.0; 3]; size];
        for k in 1..m {
            let span = crate::spline::find_span(last, p, u[k], &flat);
            let b = crate::spline::basis(span, u[k], p, &flat);
            let mut rest = points[k];
            let mut row: Vec<(usize, f64)> = vec![];
            for (j, v) in b.iter().enumerate() {
                let i = span - p + j;
                if i == 0 {
                    rest = sub(rest, [q0[0] * v, q0[1] * v, q0[2] * v]);
                } else if i == last {
                    rest = sub(rest, [qm[0] * v, qm[1] * v, qm[2] * v]);
                } else {
                    row.push((i - 1, *v));
                }
            }
            for &(i, vi) in &row {
                for &(j, vj) in &row {
                    a[i][j] += vi * vj;
                }
                for c in 0..3 {
                    r[i][c] += vi * rest[c];
                }
            }
        }
        let inner = solve(a, r)?;
        poles[1..last].copy_from_slice(&inner);
    }
    // how far it strays at the samples
    let mut deviation: f64 = 0.0;
    for (k, q) in points.iter().enumerate() {
        let span = crate::spline::find_span(last, p, u[k], &flat);
        let b = crate::spline::basis(span, u[k], p, &flat);
        let mut at = [0.0; 3];
        for (j, v) in b.iter().enumerate() {
            let pole = poles[span - p + j];
            for c in 0..3 {
                at[c] += v * pole[c];
            }
        }
        deviation = deviation.max(far(at, *q));
    }
    let mut knots: Vec<f64> = vec![];
    let mut multiplicities: Vec<u32> = vec![];
    for k in flat {
        match knots.last() {
            Some(last) if (k - last).abs() <= 1e-12 => {
                *multiplicities.last_mut().expect("a knot before") += 1;
            }
            _ => {
                knots.push(k);
                multiplicities.push(1);
            }
        }
    }
    Some(Fit {
        shape: SpaceShape::BSpline {
            poles,
            weights: vec![],
            knots,
            multiplicities,
            degree: p as u32,
        },
        poles: n,
        deviation,
        within: false,
    })
}

/// `a x = r` for three right-hand sides at once, by elimination with
/// partial pivoting; `None` where `a` is singular.
fn solve(mut a: Vec<Vec<f64>>, mut r: Vec<Point3>) -> Option<Vec<Point3>> {
    let n = a.len();
    for col in 0..n {
        let pivot = (col..n).max_by(|x, y| a[*x][col].abs().total_cmp(&a[*y][col].abs()))?;
        if a[pivot][col].abs() < 1e-14 {
            return None;
        }
        a.swap(col, pivot);
        r.swap(col, pivot);
        for row in col + 1..n {
            let f = a[row][col] / a[col][col];
            if f == 0.0 {
                continue;
            }
            // row less f times the pivot's row col (row is past col)
            let (above, below) = a.split_at_mut(row);
            for (x, y) in below[0][col..n].iter_mut().zip(&above[col][col..n]) {
                *x -= f * y;
            }
            let pivot_r = r[col];
            for (x, y) in r[row].iter_mut().zip(pivot_r) {
                *x -= f * y;
            }
        }
    }
    let mut x = vec![[0.0; 3]; n];
    for row in (0..n).rev() {
        let mut v = r[row];
        for k in row + 1..n {
            for c in 0..3 {
                v[c] -= a[row][k] * x[k][c];
            }
        }
        for c in 0..3 {
            x[row][c] = v[c] / a[row][row];
        }
    }
    Some(x)
}
