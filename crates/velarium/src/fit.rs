//! A side of the boundary as a clamped B-spline curve: the row of control
//! points a fill's edge is.
//!
//! The curve is fitted to the side's points in least squares at their
//! chord-length parameters, its ends held exactly on the corners, so the
//! four edges of a fill meet where the sides do. A whisper of bending
//! energy keeps the fit defined where a span holds no point.

use glam::DVec3;

use crate::Error;
use crate::band::Band;
use crate::bspline::{Ders, count, curve_ders, ders_into, find_span};
use crate::energy::gram;

/// Chord-length parameters of `points` on [0, 1], and the length.
pub fn chord_params(points: &[DVec3]) -> (Vec<f64>, f64) {
    let mut t = Vec::with_capacity(points.len());
    let mut total = 0.0;
    t.push(0.0);
    for w in points.windows(2) {
        total += w[0].distance(w[1]);
        t.push(total);
    }
    if total > 0.0 {
        for v in &mut t {
            *v /= total;
        }
    }
    (t, total)
}

/// The control points of the curve on `knots` (degree `p`) nearest
/// `points` at `params`, starting at `start` and ending at `end`.
pub fn fit_curve(
    knots: &[f64],
    p: usize,
    params: &[f64],
    points: &[DVec3],
    start: DVec3,
    end: DVec3,
) -> Result<Vec<DVec3>, Error> {
    fit_curve_held(knots, p, params, points, &[start], &[end])
}

/// The control points of the curve on `knots` (degree `p`) nearest
/// `points` at `params`, its first control points `first` and its last
/// `last`: an end held with how the curve leaves it is its first two.
pub fn fit_curve_held(
    knots: &[f64],
    p: usize,
    params: &[f64],
    points: &[DVec3],
    first: &[DVec3],
    last: &[DVec3],
) -> Result<Vec<DVec3>, Error> {
    let params = &params[..params.len().min(points.len())];
    Ok(CurveFit::new(knots, p, params, first.len(), last.len())?.fit(points, first, last))
}

/// A fit made ready for any points at the same parameters on the same knots:
/// its matrix is the parameters' and the knots' alone, so the rows of a
/// surface, each fitted at the same places, share one factor.
pub struct CurveFit {
    p: usize,
    n: usize,
    /// How many control points are held at the start, and at the end.
    f: usize,
    l: usize,
    /// Each parameter's span and basis functions.
    bases: Vec<(usize, Ders)>,
    /// The bending term's rows, scaled as they are added, and the factor;
    /// none where every control point is held.
    ready: Option<(f64, Vec<Vec<f64>>, Band)>,
}

impl CurveFit {
    pub fn new(
        knots: &[f64],
        p: usize,
        params: &[f64],
        first: usize,
        last: usize,
    ) -> Result<Self, Error> {
        let n = count(knots, p);
        let (f, l) = (first.min(n), last.min(n - first.min(n)));
        let mut fit = Self {
            p,
            n,
            f,
            l,
            bases: Vec::new(),
            ready: None,
        };
        if n <= f + l {
            return Ok(fit);
        }
        fit.bases = params
            .iter()
            .map(|&t| {
                let span = find_span(knots, p, t);
                (span, ders_into(knots, p, span, t, 0))
            })
            .collect();
        // unknowns are the poles between, one system for x, y and z alike
        let mut a = Band::new(n - f - l, p);
        for (span, ders) in &fit.bases {
            let basis = &ders[0][..=p];
            for (ja, &na) in basis.iter().enumerate() {
                let ia = span - p + ja;
                if fit.held(ia) {
                    continue;
                }
                for (jb, &nb) in basis.iter().enumerate().take(ja + 1) {
                    let ib = span - p + jb;
                    if !fit.held(ib) {
                        a.add(ia - f, ib - f, na * nb);
                    }
                }
            }
        }
        // the bending term, a billionth of the data's weight
        let [_, _, bend] = gram(knots, p);
        let scale =
            1e-9 * a.mean_diagonal().max(1e-12) / mean_diagonal(&bend[f..n - l], f).max(1e-12);
        for (ia, row) in bend.iter().enumerate().take(n - l).skip(f) {
            let from = ia.saturating_sub(p).max(f);
            for (ib, g) in row.iter().enumerate().take(ia + 1).skip(from) {
                a.add(ia - f, ib - f, scale * g);
            }
        }
        fit.ready = Some((scale, bend, a.factor()?));
        Ok(fit)
    }

    fn held(&self, i: usize) -> bool {
        i < self.f || i >= self.n - self.l
    }

    /// The control points nearest `points`, one a parameter, the first and
    /// the last as many of `first` and `last` as were said.
    pub fn fit(&self, points: &[DVec3], first: &[DVec3], last: &[DVec3]) -> Vec<DVec3> {
        let (p, n, f, l) = (self.p, self.n, self.f, self.l);
        let mut poles = vec![DVec3::ZERO; n];
        poles[..f].copy_from_slice(&first[..f]);
        poles[n - l..].copy_from_slice(&last[last.len() - l..]);
        let Some((scale, bend, factor)) = &self.ready else {
            return poles;
        };
        let mut rhs = vec![DVec3::ZERO; n - f - l];
        for ((span, ders), &q) in self.bases.iter().zip(points) {
            let basis = &ders[0][..=p];
            let mut fixed = q;
            for (ja, &na) in basis.iter().enumerate() {
                let ia = span - p + ja;
                if self.held(ia) {
                    fixed -= poles[ia] * na;
                }
            }
            for (ja, &na) in basis.iter().enumerate() {
                let ia = span - p + ja;
                if !self.held(ia) {
                    rhs[ia - f] += fixed * na;
                }
            }
        }
        for (ia, row) in bend.iter().enumerate().take(n - l).skip(f) {
            for ib in (0..f).chain(n - l..n) {
                rhs[ia - f] -= poles[ib] * (scale * row[ib]);
            }
        }
        for axis in 0..3 {
            let b: Vec<f64> = rhs.iter().map(|v| v[axis]).collect();
            for (k, x) in factor.substitute(&b).into_iter().enumerate() {
                poles[k + f][axis] = x;
            }
        }
        poles
    }
}

fn mean_diagonal(rows: &[Vec<f64>], first: usize) -> f64 {
    rows.iter()
        .enumerate()
        .map(|(k, r)| r[k + first])
        .sum::<f64>()
        / rows.len().max(1) as f64
}

/// How far each point lies from the curve: the distance to its nearest
/// point, found by Newton's method from the point's own parameter.
pub fn distances(
    knots: &[f64],
    p: usize,
    poles: &[DVec3],
    params: &[f64],
    points: &[DVec3],
) -> Vec<f64> {
    params
        .iter()
        .zip(points)
        .map(|(&t0, &q)| {
            let mut t = t0;
            for _ in 0..8 {
                let d = curve_ders(knots, p, poles, t, 2);
                let r = d[0] - q;
                let f = d[1].dot(r);
                let df = d[2].dot(r) + d[1].length_squared();
                if df <= 0.0 {
                    break;
                }
                let next = (t - f / df).clamp(0.0, 1.0);
                if (next - t).abs() < 1e-14 {
                    t = next;
                    break;
                }
                t = next;
            }
            curve_ders(knots, p, poles, t, 0)[0].distance(q)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bspline::clamped_uniform;

    #[test]
    fn a_quarter_circle_fits_within_a_micron() {
        let r = 50.0;
        let points: Vec<DVec3> = (0..=128)
            .map(|k| {
                let a = std::f64::consts::FRAC_PI_2 * k as f64 / 128.0;
                DVec3::new(r * a.cos(), r * a.sin(), 0.0)
            })
            .collect();
        let (t, len) = chord_params(&points);
        assert!((len - r * std::f64::consts::FRAC_PI_2).abs() < 0.01);
        let knots = clamped_uniform(3, 8);
        let poles = fit_curve(&knots, 3, &t, &points, points[0], points[128]).unwrap();
        assert_eq!(poles[0], points[0]);
        assert_eq!(*poles.last().unwrap(), points[128]);
        let worst = distances(&knots, 3, &poles, &t, &points)
            .into_iter()
            .fold(0.0, f64::max);
        assert!(worst < 1e-3, "{worst}");
    }
}
