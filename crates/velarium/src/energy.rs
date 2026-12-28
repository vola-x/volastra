//! What a fill minimises: the thin-plate energy for its first solve, and
//! for its fairing a geometric measure of how its curvature changes.
//!
//! The thin plate,
//!
//! E = ∫∫ |S_xx|² + 2 |S_xy|² + |S_yy|² dx dy
//!
//! over the parameter rectangle scaled to the size of the hole (x = u Lu,
//! y = v Lv, Lu and Lv the mean lengths of opposite sides), so a long,
//! narrow fill is not stiffer one way than the other. It is a quadratic
//! form in the control points, the same for x, y and z, built from the
//! Gram matrices of the basis functions and their derivatives along each
//! direction: entry ((i, j), (k, l)) is
//!
//! `Lv/Lu³ G2u[i][k] G0v[j][l] + 2/(Lu Lv) G1u[i][k] G1v[j][l] + Lu/Lv³ G0u[i][k] G2v[j][l]`
//!
//! with `Gd[i][k]` = ∫ N_i^(d) N_k^(d) over [0, 1]. Linear and quick, but it
//! measures bending in the parameters, which a skewed or curved-sided hole
//! distorts: alone it flattens a dome.
//!
//! The geometric measures ([`bending`], [`variation`]) are taken in the
//! surface's own metric, whatever the parameters do, round a reference
//! surface (the fill as it stands), as residuals linear in moves of the
//! control points along given directions; [`crate::fair`] solves them.

use glam::DVec3;

use crate::Surface;
use crate::bspline::{Ders, count, ders_into, gauss_legendre};

/// ∫ N_i^(d) N_k^(d) dt over [0, 1] for d = 0, 1, 2, dense (a fill has at
/// most a few dozen functions each way), each exact by Gauss quadrature
/// with p + 1 points a span.
pub fn gram(knots: &[f64], p: usize) -> [Vec<Vec<f64>>; 3] {
    let n = count(knots, p);
    let mut g = [
        vec![vec![0.0; n]; n],
        vec![vec![0.0; n]; n],
        vec![vec![0.0; n]; n],
    ];
    let (nodes, weights) = gauss_legendre(p + 1);
    for span in p..n {
        let (a, b) = (knots[span], knots[span + 1]);
        if b <= a {
            continue;
        }
        let (mid, half) = ((a + b) / 2.0, (b - a) / 2.0);
        for (x, w) in nodes.iter().zip(&weights) {
            let t = mid + half * x;
            let d = ders_into(knots, p, span, t, 2);
            for (order, gd) in g.iter_mut().enumerate() {
                for ia in 0..=p {
                    for ib in 0..=p {
                        gd[span - p + ia][span - p + ib] += half * w * d[order][ia] * d[order][ib];
                    }
                }
            }
        }
    }
    g
}

/// The thin-plate energy between control points (i, j) and (k, l) of a
/// surface whose Gram matrices along u and v are `gu` and `gv`, on a
/// rectangle `lu` by `lv`.
pub struct Plate {
    pub gu: [Vec<Vec<f64>>; 3],
    pub gv: [Vec<Vec<f64>>; 3],
    cuu: f64,
    cuv: f64,
    cvv: f64,
}

impl Plate {
    pub fn new(knots_u: &[f64], knots_v: &[f64], p: usize, lu: f64, lv: f64) -> Self {
        Self {
            gu: gram(knots_u, p),
            gv: gram(knots_v, p),
            cuu: lv / (lu * lu * lu),
            cuv: 2.0 / (lu * lv),
            cvv: lu / (lv * lv * lv),
        }
    }

    pub fn entry(&self, i: usize, j: usize, k: usize, l: usize) -> f64 {
        let (gu, gv) = (&self.gu, &self.gv);
        self.cuu * gu[2][i][k] * gv[0][j][l]
            + self.cuv * gu[1][i][k] * gv[1][j][l]
            + self.cvv * gu[0][i][k] * gv[2][j][l]
    }
}

/// A surface at one quadrature point: where it is, its unit normal, its
/// Christoffel symbols Γ^m_ij (`gamma[m][i][j]`, parameter 0 u and 1 v),
/// an orthonormal frame of its tangent plane (e_a = Σ frame[a][i] S_i, e1
/// along S_u) and the area the point stands for.
struct Local {
    at: DVec3,
    n: DVec3,
    gamma: [[[f64; 2]; 2]; 2],
    frame: [[f64; 2]; 2],
    area: f64,
}

/// How many sub-spans each way a span is integrated over where the
/// weight changes inside it (a trimmed fill's boundary crosses it):
/// Gauss points weigh all or nothing, so on the span alone the boundary
/// would be a staircase of them, and the fairing a first-order error
/// off (a sphere's hole 0.03 mm flat on 16 spans).
const CUT: usize = 4;

/// Gauss nodes and weights on [a, b] in `parts` equal pieces.
fn nodes_on(a: f64, b: f64, parts: usize, nodes: &[f64], weights: &[f64]) -> Vec<(f64, f64)> {
    let h = (b - a) / parts as f64;
    (0..parts)
        .flat_map(|k| {
            let mid = a + h * (k as f64 + 0.5);
            nodes
                .iter()
                .zip(weights)
                .map(move |(x, w)| (mid + h / 2.0 * x, h / 2.0 * w))
        })
        .collect()
}

/// Calls `f(local, span_u, span_v, basis_u, basis_v)` at each Gauss point
/// (p + 1 each way) of each knot span of `reference` that `spans(span_u,
/// span_v)` takes, with the basis functions' derivatives up to `nd` along
/// u and along v, its area scaled by `weight(u, v)`; skips points
/// weighing nothing and points where the surface degenerates. A span
/// whose weight changes inside it is integrated over [`CUT`] by [`CUT`]
/// pieces.
fn quadrature(
    reference: &Surface,
    nd: usize,
    weight: &dyn Fn(f64, f64) -> f64,
    spans: &dyn Fn(usize, usize) -> bool,
    mut f: impl FnMut(&Local, usize, usize, &Ders, &Ders),
) {
    let p = reference.degree;
    let (ku, kv) = (&reference.knots_u, &reference.knots_v);
    let (nodes, weights) = gauss_legendre(p + 1);
    for su in p..reference.nu {
        let (u0, u1) = (ku[su], ku[su + 1]);
        if u1 <= u0 {
            continue;
        }
        for sv in p..reference.nv {
            let (v0, v1) = (kv[sv], kv[sv + 1]);
            if v1 <= v0 || !spans(su, sv) {
                continue;
            }
            // cut where the weight differs among the span's corners and
            // Gauss points
            let probe_u: Vec<f64> = nodes_on(u0, u1, 1, &nodes, &weights)
                .iter()
                .map(|n| n.0)
                .chain([u0, u1])
                .collect();
            let probe_v: Vec<f64> = nodes_on(v0, v1, 1, &nodes, &weights)
                .iter()
                .map(|n| n.0)
                .chain([v0, v1])
                .collect();
            let first = weight(probe_u[0], probe_v[0]);
            let cut = probe_u
                .iter()
                .any(|&u| probe_v.iter().any(|&v| weight(u, v) != first));
            let parts = if cut { CUT } else { 1 };
            let along_u = nodes_on(u0, u1, parts, &nodes, &weights);
            let along_v = nodes_on(v0, v1, parts, &nodes, &weights);
            for &(u, wu) in &along_u {
                let bu = ders_into(ku, p, su, u, nd);
                for &(v, wv) in &along_v {
                    let w = weight(u, v);
                    if w == 0.0 {
                        continue;
                    }
                    let bv = ders_into(kv, p, sv, v, nd);
                    // the surface and its derivatives here, from the basis
                    // functions already in hand
                    let mut d = [DVec3::ZERO; 6];
                    let column = |basis: &Ders, k: usize| [basis[0][k], basis[1][k], basis[2][k]];
                    for (a, fu) in (0..=p).map(|a| column(&bu, a)).enumerate() {
                        let row = (su - p + a) * reference.nv + sv - p;
                        for (b, fv) in (0..=p).map(|b| column(&bv, b)).enumerate() {
                            let q = reference.poles[row + b];
                            d[0] += q * (fu[0] * fv[0]);
                            d[1] += q * (fu[1] * fv[0]);
                            d[2] += q * (fu[0] * fv[1]);
                            d[3] += q * (fu[2] * fv[0]);
                            d[4] += q * (fu[1] * fv[1]);
                            d[5] += q * (fu[0] * fv[2]);
                        }
                    }
                    let [at, du, dv, duu, duv, dvv] = d;
                    let (g00, g01, g11) = (du.dot(du), du.dot(dv), dv.dot(dv));
                    let det = g00 * g11 - g01 * g01;
                    if g00 <= 0.0 || det <= 1e-12 * g00 * g11 {
                        continue;
                    }
                    let root = det.sqrt();
                    let inverse = [[g11 / det, -g01 / det], [-g01 / det, g00 / det]];
                    let first = [du, dv];
                    let second = [[duu, duv], [duv, dvv]];
                    let mut gamma = [[[0.0; 2]; 2]; 2];
                    for (m, row) in gamma.iter_mut().enumerate() {
                        for (i, col) in row.iter_mut().enumerate() {
                            for (j, g) in col.iter_mut().enumerate() {
                                *g = (0..2)
                                    .map(|l| inverse[m][l] * second[i][j].dot(first[l]))
                                    .sum();
                            }
                        }
                    }
                    let s = g00.sqrt();
                    let local = Local {
                        at,
                        n: du.cross(dv) / root,
                        gamma,
                        frame: [[1.0 / s, 0.0], [-g01 / (s * root), s / root]],
                        area: w * root * wu * wv,
                    };
                    f(&local, su, sv, &bu, &bv);
                }
            }
        }
    }
}

/// The weak form of ΔH = 0, the mean curvature harmonic over the surface
/// (Schneider and Kobbelt's fairness equation): for each test function
/// ψ, ∫ <II, ∇²ψ> dA = 0, with ∇² the covariant Hessian. Integrated by
/// parts twice that is ∫ 2 ΔH ψ dA (Codazzi: the divergence of II is the
/// gradient of 2H), and on an edge where ψ vanishes but not its slope it
/// asks II(ν, ν) = 0 there: no curvature across an edge held only in
/// position, as a simply supported plate.
///
/// Every surface of constant mean curvature solves it, planes, spheres
/// and cylinders among them, and so, near enough, does anything the thin
/// plate keeps (H ≈ Δz / 2 for a gentle graph, ΔH ≈ Δ²z / 2), but in the
/// surface's own measure: a dome comes back a dome and a fillet a
/// cylinder. It is fourth order, so an edge's position and tangent decide
/// it with no condition left over; curvature variation, sixth order,
/// imposes one there that freeform surfaces do not meet.
///
/// For each quadrature point, `residual(points, coefs, along, values)`
/// gets the control points (i, j) its basis functions touch; for each,
/// the three components (e1e1, e1e2 twice, e2e2) of its basis function's
/// covariant Hessian in the frame; `along`, how much of a move along its
/// direction (`directions`, one per control point, u-major) is a move
/// along the normal; and II's components at `reference` the same way.
/// The roots of the area and the weights are folded into `coefs` and
/// `values`, so the equation for test function d sums `coefs[d] · values`
/// over the points, and a move φ_c along c's direction changes II by
/// `along[c] coefs[c] φ_c`. `weight(u, v)` scales each point's area: 1
/// over the whole square for a four-sided fill, 0 outside the boundary of
/// a trimmed one.
pub fn bending(
    reference: &Surface,
    directions: &[DVec3],
    weight: &dyn Fn(f64, f64) -> f64,
    residual: impl FnMut(&[(usize, usize)], &[[f64; 3]], &[f64], [f64; 3]),
) {
    bending_on(reference, directions, weight, &|_, _| true, residual);
}

/// [`bending`] over the knot spans `spans(span_u, span_v)` takes only:
/// one thread's share of them.
pub fn bending_on(
    reference: &Surface,
    directions: &[DVec3],
    weight: &dyn Fn(f64, f64) -> f64,
    spans: &dyn Fn(usize, usize) -> bool,
    mut residual: impl FnMut(&[(usize, usize)], &[[f64; 3]], &[f64], [f64; 3]),
) {
    // (a, b) of each distinct frame component, and how many of the four
    // it stands for
    const COMPONENTS: [[usize; 2]; 3] = [[0, 0], [0, 1], [1, 1]];
    const TIMES: [f64; 3] = [1.0, 2.0, 1.0];
    let p = reference.degree;
    let nv = reference.nv;
    let mut points = vec![(0, 0); (p + 1) * (p + 1)];
    let mut coefs = vec![[0.0; 3]; (p + 1) * (p + 1)];
    let mut along = vec![0.0; (p + 1) * (p + 1)];
    quadrature(reference, 2, weight, spans, |local, su, sv, bu, bv| {
        // to_frame[r][q]: frame component r of a symmetric tensor from its
        // parameter components q = uu, uv, vv
        let f = &local.frame;
        let to_frame = COMPONENTS.map(|[a, b]| {
            [
                f[a][0] * f[b][0],
                f[a][0] * f[b][1] + f[a][1] * f[b][0],
                f[a][1] * f[b][1],
            ]
        });
        let roots = TIMES.map(|t| (t * local.area).sqrt());
        let mut values = [0.0; 3];
        // each function's value and derivatives, along u and along v
        let at = |basis: &Ders, k: usize| [basis[0][k], basis[1][k], basis[2][k]];
        for (a, fu) in (0..=p).map(|a| at(bu, a)).enumerate() {
            for (b, fv) in (0..=p).map(|b| at(bv, b)).enumerate() {
                let grad = [fu[1] * fv[0], fu[0] * fv[1]];
                let hess = [
                    [fu[2] * fv[0], fu[1] * fv[1]],
                    [fu[1] * fv[1], fu[0] * fv[2]],
                ];
                let g = &local.gamma;
                let cov =
                    |i: usize, j: usize| hess[i][j] - g[0][i][j] * grad[0] - g[1][i][j] * grad[1];
                let param = [cov(0, 0), cov(0, 1), cov(1, 1)];
                let (i, j) = (su - p + a, sv - p + b);
                // heights from the point itself, not the origin, whose
                // would cancel far from it
                let height = local.n.dot(reference.pole(i, j) - local.at);
                let slot = a * (p + 1) + b;
                for r in 0..3 {
                    let t = roots[r] * (0..3).map(|q| to_frame[r][q] * param[q]).sum::<f64>();
                    values[r] += t * height;
                    coefs[slot][r] = t;
                }
                along[slot] = local.n.dot(directions[i * nv + j]);
                points[slot] = (i, j);
            }
        }
        residual(&points, &coefs, &along, values);
    });
}

/// The curvature variation, ∫ |∇II|² dA: how fast the second fundamental
/// form changes across the surface, zero exactly on planes, spheres and
/// circular cylinders (the surfaces whose shape operator is parallel).
/// In parameters,
///
/// ∇II_ijk = n·S_ijk - Γ^m_ij n·S_mk - Γ^m_jk n·S_mi - Γ^m_ki n·S_mj
///
/// (Codazzi makes it symmetric in all three indices), squared in the
/// frame: four distinct components, e1e1e1, e1e1e2, e1e2e2, e2e2e2, the
/// mixed ones three times over. Sixth order: with only position and
/// tangent at an edge it asks a third condition there, which a fillet
/// meets but a freeform surface does not (the wavy hole
/// comes back three times as far off as by the plate).
///
/// `weight` and `residual` as for [`bending`], with ∇II's four components
/// for II's three. Degree 3 at least: below it, third derivatives vanish
/// inside each span and the energy sees nothing.
pub fn variation(
    reference: &Surface,
    directions: &[DVec3],
    weight: &dyn Fn(f64, f64) -> f64,
    residual: impl FnMut(&[(usize, usize)], &[[f64; 4]], &[f64], [f64; 4]),
) {
    variation_on(reference, directions, weight, &|_, _| true, residual);
}

/// [`variation`] over the knot spans `spans(span_u, span_v)` takes only.
pub fn variation_on(
    reference: &Surface,
    directions: &[DVec3],
    weight: &dyn Fn(f64, f64) -> f64,
    spans: &dyn Fn(usize, usize) -> bool,
    mut residual: impl FnMut(&[(usize, usize)], &[[f64; 4]], &[f64], [f64; 4]),
) {
    // (a, b, c) of each distinct frame component, and how many of the
    // eight it stands for
    const COMPONENTS: [[usize; 3]; 4] = [[0, 0, 0], [0, 0, 1], [0, 1, 1], [1, 1, 1]];
    const TIMES: [f64; 4] = [1.0, 3.0, 3.0, 1.0];
    let p = reference.degree;
    let nv = reference.nv;
    let mut points = vec![(0, 0); (p + 1) * (p + 1)];
    let mut coefs = vec![[0.0; 4]; (p + 1) * (p + 1)];
    let mut along = vec![0.0; (p + 1) * (p + 1)];
    quadrature(reference, 3, weight, spans, |local, su, sv, bu, bv| {
        // a symmetric tensor's components in parameters depend only on
        // how many of i, j, k are v; to_frame[r][q] sums frame[a][i]
        // frame[b][j] frame[c][k] over the (i, j, k) with q of them v
        let f = &local.frame;
        let mut to_frame = [[0.0; 4]; 4];
        for (r, &[a, b, c]) in COMPONENTS.iter().enumerate() {
            for i in 0..2 {
                for j in 0..2 {
                    for k in 0..2 {
                        to_frame[r][i + j + k] += f[a][i] * f[b][j] * f[c][k];
                    }
                }
            }
        }
        let roots = TIMES.map(|t| (t * local.area).sqrt());
        let mut values = [0.0; 4];
        // each function's value and derivatives, along u and along v
        let at = |basis: &Ders, k: usize| [basis[0][k], basis[1][k], basis[2][k], basis[3][k]];
        for (a, fu) in (0..=p).map(|a| at(bu, a)).enumerate() {
            for (b, fv) in (0..=p).map(|b| at(bv, b)).enumerate() {
                let hess = [
                    [fu[2] * fv[0], fu[1] * fv[1]],
                    [fu[1] * fv[1], fu[0] * fv[2]],
                ];
                let g = &local.gamma;
                let mut param = [0.0; 4];
                for (q, t) in param.iter_mut().enumerate() {
                    // the (i, j, k) with q v's, v's last
                    let (i, j, k) = (usize::from(q > 2), usize::from(q > 1), usize::from(q > 0));
                    let mut x = fu[3 - q] * fv[q];
                    for m in 0..2 {
                        x -= g[m][i][j] * hess[m][k]
                            + g[m][j][k] * hess[m][i]
                            + g[m][k][i] * hess[m][j];
                    }
                    *t = x;
                }
                let (i, j) = (su - p + a, sv - p + b);
                let height = local.n.dot(reference.pole(i, j) - local.at);
                let slot = a * (p + 1) + b;
                for r in 0..4 {
                    let t = roots[r] * (0..4).map(|q| to_frame[r][q] * param[q]).sum::<f64>();
                    values[r] += t * height;
                    coefs[slot][r] = t;
                }
                along[slot] = local.n.dot(directions[i * nv + j]);
                points[slot] = (i, j);
            }
        }
        residual(&points, &coefs, &along, values);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bspline::clamped_uniform;

    #[test]
    fn gram_of_values_integrates_the_partition_of_unity() {
        // Σ_ik ∫ N_i N_k = ∫ (Σ N_i)² = 1, and derivatives of that sum vanish
        let knots = clamped_uniform(3, 7);
        let g = gram(&knots, 3);
        let total: f64 = g[0].iter().flatten().sum();
        assert!((total - 1.0).abs() < 1e-12);
        assert!(g[1].iter().flatten().sum::<f64>().abs() < 1e-9);
        assert!(g[2].iter().flatten().sum::<f64>().abs() < 1e-6);
    }

    #[test]
    fn a_plane_does_not_bend() {
        // control points on a plane, any linear map of (i, j): no energy
        let p = 3;
        let (ku, kv) = (clamped_uniform(p, 4), clamped_uniform(p, 5));
        let (nu, nv) = (count(&ku, p), count(&kv, p));
        let plate = Plate::new(&ku, &kv, p, 80.0, 40.0);
        // the Greville abscissae put the poles of a linear function on it
        let greville = |k: &[f64], i: usize| (1..=p).map(|m| k[i + m]).sum::<f64>() / p as f64;
        let z = |i: usize, j: usize| 3.0 * greville(&ku, i) - 2.0 * greville(&kv, j) + 1.0;
        let mut e = 0.0;
        for i in 0..nu {
            for j in 0..nv {
                for k in 0..nu {
                    for l in 0..nv {
                        e += z(i, j) * plate.entry(i, j, k, l) * z(k, l);
                    }
                }
            }
        }
        assert!(e.abs() < 1e-9, "{e}");
    }

    /// The cubic surface of `spans` each way nearest `f` over [0, 1]², in
    /// least squares, rows then columns. (Control points simply put on
    /// `f` would be off it by h² f'' and differently near the edges,
    /// whose third derivatives no smooth surface has.)
    fn on(f: impl Fn(f64, f64) -> DVec3, spans: usize) -> Surface {
        use crate::fit::fit_curve;
        let p = 3;
        let knots = clamped_uniform(p, spans);
        let n = count(&knots, p);
        let ts: Vec<f64> = (0..=128).map(|k| k as f64 / 128.0).collect();
        let rows: Vec<Vec<DVec3>> = ts
            .iter()
            .map(|&t| {
                let points: Vec<DVec3> = ts.iter().map(|&s| f(s, t)).collect();
                fit_curve(&knots, p, &ts, &points, points[0], points[128]).unwrap()
            })
            .collect();
        let mut poles = vec![DVec3::ZERO; n * n];
        for i in 0..n {
            let column: Vec<DVec3> = rows.iter().map(|r| r[i]).collect();
            let fitted = fit_curve(&knots, p, &ts, &column, column[0], column[128]).unwrap();
            for (j, q) in fitted.into_iter().enumerate() {
                poles[i * n + j] = q;
            }
        }
        Surface {
            degree: p,
            knots_u: knots.clone(),
            knots_v: knots,
            nu: n,
            nv: n,
            poles,
        }
    }

    /// Patches 60 across, at the top, of a sphere and a cylinder of
    /// radius 100, of the paraboloid that osculates the sphere there, and
    /// of a quartic bowl.
    fn shapes() -> [Surface; 4] {
        let at = |z: fn(f64, f64) -> f64| {
            move |s: f64, t: f64| {
                let (x, y) = (60.0 * s - 30.0, 60.0 * t - 30.0);
                DVec3::new(x, y, z(x, y))
            }
        };
        [
            on(at(|x, y| (1e4 - x * x - y * y).sqrt()), 16),
            on(at(|x, _| (1e4 - x * x).sqrt()), 16),
            on(at(|x, y| 100.0 - (x * x + y * y) / 200.0), 16),
            on(at(|x, y| 100.0 - (x * x + y * y).powi(2) / 180_000.0), 16),
        ]
    }

    #[test]
    fn spheres_and_cylinders_hardly_vary_where_a_bowl_does() {
        // hardly: what is left is the fitted surfaces' own error, near
        // their edges; even the paraboloid that osculates the sphere
        // varies far more
        let variation_of = |s: &Surface| {
            let up = vec![DVec3::Z; s.poles.len()];
            let mut e = 0.0;
            variation(s, &up, &|_, _| 1.0, |_, _, _, values| {
                e += values.iter().map(|v| v * v).sum::<f64>();
            });
            e
        };
        let [sphere, cylinder, paraboloid, quartic] = shapes();
        let (es, ec, ep, eq) = (
            variation_of(&sphere),
            variation_of(&cylinder),
            variation_of(&paraboloid),
            variation_of(&quartic),
        );
        assert!(es < 1e-3 * eq, "sphere {es} against {eq}");
        assert!(ec < 1e-3 * eq, "cylinder {ec} against {eq}");
        assert!(ep > 20.0 * es.max(ec), "paraboloid {ep} against {es}, {ec}");
        // the same paraboloid turned over and moved varies as much
        let moved = Surface {
            poles: paraboloid
                .poles
                .iter()
                .map(|q| DVec3::new(q.y, q.x, -q.z) + DVec3::new(500.0, -200.0, 50.0))
                .collect(),
            ..paraboloid.clone()
        };
        assert!((variation_of(&moved) - ep).abs() < 1e-9 * ep);
    }

    #[test]
    fn spheres_and_cylinders_keep_their_mean_curvature_harmonic() {
        // the weak ΔH = 0 for the inner test functions, those whose value
        // and slope vanish on every edge: about nothing for a sphere and
        // a cylinder, not for a bowl whose curvature grows outwards
        let worst = |s: &Surface| {
            let up = vec![DVec3::Z; s.poles.len()];
            let mut sums = vec![0.0; s.poles.len()];
            bending(s, &up, &|_, _| 1.0, |points, coefs, _, values| {
                for (&(i, j), c) in points.iter().zip(coefs) {
                    sums[i * s.nv + j] += c.iter().zip(&values).map(|(a, b)| a * b).sum::<f64>();
                }
            });
            let inner = |k: usize| {
                (2..s.nu - 2).contains(&(k / s.nv)) && (2..s.nv - 2).contains(&(k % s.nv))
            };
            sums.iter()
                .enumerate()
                .filter(|(k, _)| inner(*k))
                .fold(0.0, |m: f64, (_, v)| m.max(v.abs()))
        };
        let [sphere, cylinder, _, quartic] = shapes();
        let (rs, rc, rq) = (worst(&sphere), worst(&cylinder), worst(&quartic));
        assert!(rq > 0.0);
        assert!(rs < 1e-3 * rq, "sphere {rs} against {rq}");
        assert!(rc < 1e-3 * rq, "cylinder {rc} against {rq}");
    }
}
