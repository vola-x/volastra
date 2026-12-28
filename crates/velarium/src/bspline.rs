//! B-spline basics: clamped knot vectors, the basis functions and their
//! derivatives (Piegl and Tiller, The NURBS Book, A2.1 and A2.3), Gauss
//! quadrature to integrate them exactly, and the tensor-product surface a
//! fill is.
//!
//! Every parameter runs over [0, 1]. Knots are clamped (degree + 1 equal
//! knots at each end), so a curve starts and ends on its first and last
//! control point and a surface's boundary depends only on its outer row of
//! control points: what lets a fill's edges be fitted on their own.

use glam::DVec3;
use serde::Serialize;

/// The clamped knot vector of `spans` equal spans on [0, 1] for degree `p`.
pub fn clamped_uniform(p: usize, spans: usize) -> Vec<f64> {
    let mut knots = vec![0.0; p + 1];
    knots.extend((1..spans).map(|k| k as f64 / spans as f64));
    knots.extend(std::iter::repeat_n(1.0, p + 1));
    knots
}

/// How many basis functions (control points) `knots` carries at degree `p`.
pub fn count(knots: &[f64], p: usize) -> usize {
    knots.len() - p - 1
}

/// The Greville abscissa of control point `i`, the mean of the `p` knots
/// inside its function's support: the parameter the point mostly
/// governs (and where a linear function's control points lie).
pub fn greville(knots: &[f64], p: usize, i: usize) -> f64 {
    knots[i + 1..=i + p].iter().sum::<f64>() / p as f64
}

/// The span `t` lies in: the index `s` with `knots[s] <= t < knots[s + 1]`,
/// the last non-empty span for `t` at the end (A2.1).
pub fn find_span(knots: &[f64], p: usize, t: f64) -> usize {
    let n = count(knots, p) - 1;
    if t >= knots[n + 1] {
        return n;
    }
    if t <= knots[p] {
        return p;
    }
    let (mut lo, mut hi) = (p, n + 1);
    let mut mid = (lo + hi) / 2;
    while t < knots[mid] || t >= knots[mid + 1] {
        if t < knots[mid] {
            hi = mid;
        } else {
            lo = mid;
        }
        mid = (lo + hi) / 2;
    }
    mid
}

/// The highest degree a fill takes ([`crate::Options::degree`]).
pub const MAX_DEGREE: usize = 7;

/// The values and first three derivatives of the basis functions non-zero
/// at a parameter, `d[k][j]` the k-th derivative of N_{span - p + j}, on
/// the stack: what the fairing's quadrature asks for at every point,
/// round after round.
pub type Ders = [[f64; MAX_DEGREE + 1]; 4];

/// [`ders_basis`] up to the third derivative, into a [`Ders`] (unused
/// entries zero); `p` at most [`MAX_DEGREE`].
pub fn ders_into(knots: &[f64], p: usize, span: usize, t: f64, nd: usize) -> Ders {
    let mut ndu = [[0.0; MAX_DEGREE + 1]; MAX_DEGREE + 1];
    let mut left = [0.0; MAX_DEGREE + 1];
    let mut right = [0.0; MAX_DEGREE + 1];
    ndu[0][0] = 1.0;
    for j in 1..=p {
        left[j] = t - knots[span + 1 - j];
        right[j] = knots[span + j] - t;
        let mut saved = 0.0;
        for r in 0..j {
            ndu[j][r] = right[r + 1] + left[j - r];
            let temp = ndu[r][j - 1] / ndu[j][r];
            ndu[r][j] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        ndu[j][j] = saved;
    }
    let mut ders = [[0.0; MAX_DEGREE + 1]; 4];
    for j in 0..=p {
        ders[0][j] = ndu[j][p];
    }
    let top = nd.min(p).min(3);
    let mut a = [[0.0; MAX_DEGREE + 1]; 2];
    for r in 0..=p {
        let (mut s1, mut s2) = (0, 1);
        a[0][0] = 1.0;
        for k in 1..=top {
            let mut d = 0.0;
            let rk = r as isize - k as isize;
            let pk = p - k;
            if r >= k {
                a[s2][0] = a[s1][0] / ndu[pk + 1][rk as usize];
                d = a[s2][0] * ndu[rk as usize][pk];
            }
            let j1 = if rk >= -1 { 1 } else { (-rk) as usize };
            let j2 = if r as isize - 1 <= pk as isize {
                k - 1
            } else {
                p - r
            };
            for j in j1..=j2 {
                let col = (rk + j as isize) as usize;
                a[s2][j] = (a[s1][j] - a[s1][j - 1]) / ndu[pk + 1][col];
                d += a[s2][j] * ndu[col][pk];
            }
            if r <= pk {
                a[s2][k] = -a[s1][k - 1] / ndu[pk + 1][r];
                d += a[s2][k] * ndu[r][pk];
            }
            ders[k][r] = d;
            std::mem::swap(&mut s1, &mut s2);
        }
    }
    let mut factor = p as f64;
    for (k, row) in ders.iter_mut().enumerate().skip(1).take(top) {
        for v in row.iter_mut().take(p + 1) {
            *v *= factor;
        }
        factor *= (p - k) as f64;
    }
    ders
}

/// The `p + 1` basis functions non-zero at `t` in `span`, and their
/// derivatives up to `nd`: `out[k][j]` is the k-th derivative of
/// N_{span - p + j} at `t` (A2.3). Derivatives above `p` are zero; `p` at
/// most [`MAX_DEGREE`], `nd` at most 3.
pub fn ders_basis(knots: &[f64], p: usize, span: usize, t: f64, nd: usize) -> Vec<Vec<f64>> {
    let d = ders_into(knots, p, span, t, nd);
    (0..=nd).map(|k| d[k][..=p].to_vec()).collect()
}

/// Gauss-Legendre nodes and weights on [-1, 1]: `n` points integrate any
/// polynomial of degree up to 2n - 1 exactly, so p + 1 of them integrate a
/// product of two degree-p basis functions over a span without error.
pub fn gauss_legendre(n: usize) -> (Vec<f64>, Vec<f64>) {
    let mut nodes = vec![0.0; n];
    let mut weights = vec![0.0; n];
    for i in 0..n {
        let mut x = (std::f64::consts::PI * (i as f64 + 0.75) / (n as f64 + 0.5)).cos();
        let mut dp = 1.0;
        for _ in 0..100 {
            // P_n(x) by the three-term recurrence, then its derivative
            let (mut p0, mut p1) = (1.0, x);
            for k in 2..=n {
                let p2 = ((2 * k - 1) as f64 * x * p1 - (k - 1) as f64 * p0) / k as f64;
                p0 = p1;
                p1 = p2;
            }
            let (pn, pn1) = if n == 1 { (x, 1.0) } else { (p1, p0) };
            dp = n as f64 * (x * pn - pn1) / (x * x - 1.0);
            let dx = pn / dp;
            x -= dx;
            if dx.abs() < 1e-15 {
                break;
            }
        }
        nodes[i] = x;
        weights[i] = 2.0 / ((1.0 - x * x) * dp * dp);
    }
    (nodes, weights)
}

/// A point of a clamped curve and its derivatives up to `nd`.
pub fn curve_ders(knots: &[f64], p: usize, poles: &[DVec3], t: f64, nd: usize) -> Vec<DVec3> {
    let span = find_span(knots, p, t);
    let basis = ders_into(knots, p, span, t, nd);
    let near = &poles[span - p..=span];
    basis[..=nd]
        .iter()
        .map(|row| near.iter().zip(row).map(|(q, b)| *q * *b).sum())
        .collect()
}

/// A non-rational tensor-product B-spline surface, the same degree both
/// ways, its control points u-major: `poles[i * nv + j]` is row `i` along
/// u, column `j` along v.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Surface {
    pub degree: usize,
    pub knots_u: Vec<f64>,
    pub knots_v: Vec<f64>,
    pub nu: usize,
    pub nv: usize,
    pub poles: Vec<DVec3>,
}

impl Surface {
    pub fn pole(&self, i: usize, j: usize) -> DVec3 {
        self.poles[i * self.nv + j]
    }

    /// The point at (u, v) and its first derivatives along u and v.
    pub fn derivs(&self, u: f64, v: f64) -> [DVec3; 3] {
        let (along_u, along_v) = (self.along_u(u, 1), self.along_v(v, 1));
        self.sums(&along_u, &along_v, [(0, 0), (1, 0), (0, 1)])
    }

    /// The point at (u, v) and its derivatives: S, S_u, S_v, S_uu, S_uv,
    /// S_vv.
    pub fn second(&self, u: f64, v: f64) -> [DVec3; 6] {
        self.second_on(&self.along_u(u, 2), &self.along_v(v, 2))
    }

    /// [`Surface::second`] where the basis functions are already worked out:
    /// a grid's rows and columns each share theirs.
    pub fn second_on(&self, along_u: &(usize, Ders), along_v: &(usize, Ders)) -> [DVec3; 6] {
        let orders = [(0, 0), (1, 0), (0, 1), (2, 0), (1, 1), (0, 2)];
        self.sums(along_u, along_v, orders)
    }

    /// The span `u` lies in and the basis functions along u there, with
    /// their derivatives up to `nd`.
    pub fn along_u(&self, u: f64, nd: usize) -> (usize, Ders) {
        let span = find_span(&self.knots_u, self.degree, u);
        (span, ders_into(&self.knots_u, self.degree, span, u, nd))
    }

    /// [`Surface::along_u`] along v.
    pub fn along_v(&self, v: f64, nd: usize) -> (usize, Ders) {
        let span = find_span(&self.knots_v, self.degree, v);
        (span, ders_into(&self.knots_v, self.degree, span, v, nd))
    }

    /// The derivatives of `orders` (how many times along u, along v), each
    /// control point's share added in the net's order: whichever are asked
    /// for, each comes to the same number.
    #[allow(clippy::needless_range_loop)] // `a` is the row of the net as well
    fn sums<const K: usize>(
        &self,
        (su, bu): &(usize, Ders),
        (sv, bv): &(usize, Ders),
        orders: [(usize, usize); K],
    ) -> [DVec3; K] {
        let p = self.degree;
        let mut out = [DVec3::ZERO; K];
        for a in 0..=p {
            let row = &self.poles[(su - p + a) * self.nv + sv - p..][..=p];
            for (b, &q) in row.iter().enumerate() {
                for (sum, &(du, dv)) in out.iter_mut().zip(&orders) {
                    *sum += q * (bu[du][a] * bv[dv][b]);
                }
            }
        }
        out
    }

    pub fn point(&self, u: f64, v: f64) -> DVec3 {
        let [s] = self.sums(&self.along_u(u, 0), &self.along_v(v, 0), [(0, 0)]);
        s
    }

    /// The unit normal at (u, v), S_u x S_v; zero where the surface is
    /// degenerate.
    pub fn normal(&self, u: f64, v: f64) -> DVec3 {
        let [_, du, dv] = self.derivs(u, v);
        du.cross(dv).normalize_or_zero()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basis_sums_to_one_and_derivatives_to_zero() {
        let knots = clamped_uniform(3, 5);
        for k in 0..=40 {
            let t = k as f64 / 40.0;
            let span = find_span(&knots, 3, t);
            let d = ders_basis(&knots, 3, span, t, 2);
            assert!((d[0].iter().sum::<f64>() - 1.0).abs() < 1e-12);
            assert!(d[1].iter().sum::<f64>().abs() < 1e-9);
            assert!(d[2].iter().sum::<f64>().abs() < 1e-8);
        }
    }

    #[test]
    fn derivatives_match_differences() {
        let knots = clamped_uniform(4, 6);
        let poles: Vec<DVec3> = (0..count(&knots, 4))
            .map(|i| DVec3::new(i as f64, (i * i) as f64 * 0.3, (i as f64).sin()))
            .collect();
        let h = 1e-6;
        for t in [0.1, 0.37, 0.5, 0.82] {
            let d = curve_ders(&knots, 4, &poles, t, 2);
            let a = curve_ders(&knots, 4, &poles, t - h, 1);
            let b = curve_ders(&knots, 4, &poles, t + h, 1);
            assert!(((b[0] - a[0]) / (2.0 * h) - d[1]).length() < 1e-5);
            assert!(((b[1] - a[1]) / (2.0 * h) - d[2]).length() < 1e-4);
        }
    }

    #[test]
    fn gauss_legendre_integrates_polynomials_exactly() {
        let (x, w) = gauss_legendre(4);
        // x^6 over [-1, 1] is 2/7; four points are exact to degree 7
        let sum: f64 = x.iter().zip(&w).map(|(x, w)| w * x.powi(6)).sum();
        assert!((sum - 2.0 / 7.0).abs() < 1e-14);
        let (x, w) = gauss_legendre(1);
        assert_eq!((x[0], w[0]), (0.0, 2.0));
    }

    #[test]
    fn span_at_the_ends() {
        let knots = clamped_uniform(3, 4);
        assert_eq!(find_span(&knots, 3, 0.0), 3);
        assert_eq!(find_span(&knots, 3, 1.0), 6);
        assert_eq!(find_span(&knots, 3, 0.5), 5);
    }
}
