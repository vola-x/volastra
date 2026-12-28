//! The four-sided fill's reference where guides run across it from one side
//! to the opposite one: the Gordon surface of the network those guides and
//! the four sides make, the transfinite interpolation that blends the
//! curves running each way between where they stand and takes away what
//! both blends count twice.
//!
//! The plate bends only what the fill adds to its reference
//! ([`crate::fill`]). On the Coons patch of the four sides alone, a guide
//! from side to side was met by the plate, which knows nothing of how the
//! surface bends between the curves: a network of three curves each way off
//! one smooth bump (a bonnet) sagged 3.7 mm under it between them, the plate
//! holding the guides and resting flat in each quarter. The Gordon surface
//! of the same curves passes through every one of them and bulges between
//! them as they do; the plate is left the difference, 0.49 mm there (a blend
//! through three curves each way misses that bump by 0.34 to 0.47 mm itself).
//!
//! The Coons patch is the Gordon surface with no curve between the sides, so
//! a fill with no guide across it is as it was. Guides that are points, or
//! run only part of the way, stay the plate's to meet ([`crate::guide`]).
//!
//! Each curve's parameter says where along it a blend takes it. The sides
//! keep theirs; a guide has none, and takes each point's where it lands on
//! the fill made without the guides ([`settle`]), so a guide lying on that
//! fill keeps the parameters it has there. The blends are the Lagrange
//! polynomials through the curves' places, exact on the net (their B-spline
//! coefficients are their blossoms at each pole's knots), so at most as
//! many curves each way as the fill's degree allows a polynomial through;
//! more than that and the fill is bent from the Coons patch as before.

use glam::{DVec2, DVec3};

use crate::bspline::{Surface, ders_basis, find_span};
use crate::fit::chord_params;
use crate::guide::Guide;

/// A guide running across the square: where it stands across it (`node`),
/// and its points, by their parameter along it.
#[derive(Debug, Clone)]
pub(crate) struct Run {
    pub guide: usize,
    pub node: f64,
    pub params: Vec<f64>,
    pub points: Vec<DVec3>,
}

/// The guides that run from side to side: those along u (from the left
/// side to the right one, each at a v), those along v.
#[derive(Debug, Clone, Default)]
pub(crate) struct Network {
    pub along_u: Vec<Run>,
    pub along_v: Vec<Run>,
}

impl Network {
    /// Whether guide `g` is one of the network's.
    pub fn holds(&self, g: usize) -> bool {
        self.along_u
            .iter()
            .chain(&self.along_v)
            .any(|r| r.guide == g)
    }
}

/// A side as the network reads it: its points running the way the square's
/// parameter does along it, at its parameters.
#[derive(Clone, Copy)]
pub(crate) struct Line<'a> {
    pub params: &'a [f64],
    pub points: &'a [DVec3],
}

/// How near two guides' places across may come, and either come to a side,
/// as a share of the square, for both to be blended through.
const APART: f64 = 0.05;

/// The parameter of `line` nearest `q`, and how far that is.
fn nearest(line: Line, q: DVec3) -> (f64, f64) {
    let mut best = (line.params[0], f64::MAX);
    for i in 0..line.points.len().saturating_sub(1) {
        let (a, b) = (line.points[i], line.points[i + 1]);
        let d = b - a;
        let t = if d.length_squared() > 0.0 {
            ((q - a).dot(d) / d.length_squared()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let dist = (a + d * t).distance(q);
        if dist < best.1 {
            best = (
                line.params[i] + (line.params[i + 1] - line.params[i]) * t,
                dist,
            );
        }
    }
    best
}

/// Where on `surface` the line through `q` along `n` meets it, from
/// `start`: Gauss-Newton on the part of the way to `q` square to `n`.
fn foot(surface: &Surface, start: DVec2, q: DVec3, n: DVec3) -> DVec2 {
    let square = |v: DVec3| v - n * v.dot(n);
    let mut at = start;
    for _ in 0..20 {
        let [s, su, sv, ..] = surface.second(at.x, at.y);
        let (r, a, b) = (square(s - q), square(su), square(sv));
        let (aa, ab, bb) = (a.dot(a), a.dot(b), b.dot(b));
        let det = aa * bb - ab * ab;
        if det <= 1e-30 {
            break;
        }
        let g = DVec2::new(a.dot(r), b.dot(r));
        let step = DVec2::new(bb * g.x - ab * g.y, aa * g.y - ab * g.x) / det;
        at = (at - step).clamp(DVec2::ZERO, DVec2::ONE);
        if step.length() < 1e-13 {
            break;
        }
    }
    at
}

/// Where two runs come nearest each other: the parameter along each.
fn crossing(a: &Run, b: &Run) -> (f64, f64) {
    let line = Line {
        params: &b.params,
        points: &b.points,
    };
    let (mut best, mut at) = (f64::MAX, (0.0, 0.0));
    for (&t, &q) in a.params.iter().zip(&a.points) {
        let (s, d) = nearest(line, q);
        if d < best {
            best = d;
            at = (t, s);
        }
    }
    at
}

/// `params` moved a stretch at a time so that each `(from, to)` lands at
/// `to`, 0 and 1 staying: none where they would no longer run on.
fn moved(params: &[f64], mut fixed: Vec<(f64, f64)>) -> Option<Vec<f64>> {
    fixed.push((0.0, 0.0));
    fixed.push((1.0, 1.0));
    fixed.sort_by(|a, b| a.0.total_cmp(&b.0));
    if fixed
        .windows(2)
        .any(|w| w[1].0 <= w[0].0 || w[1].1 <= w[0].1)
    {
        return None;
    }
    Some(
        params
            .iter()
            .map(|&t| {
                let i = fixed
                    .partition_point(|f| f.0 <= t)
                    .clamp(1, fixed.len() - 1)
                    - 1;
                let (a, b) = (fixed[i], fixed[i + 1]);
                a.1 + (t - a.0) * (b.1 - a.1) / (b.0 - a.0)
            })
            .collect(),
    )
}

/// The guides that run from one side to the opposite one, within `reach`
/// of each at its ends, each with where it stands across (its parameters
/// along wait for [`settle`]), at most `most` each way (the blends' degree
/// allows no more).
#[allow(clippy::too_many_arguments)]
pub(crate) fn network(
    guides: &[Guide],
    bottom: Line,
    top: Line,
    left: Line,
    right: Line,
    reach: f64,
    most: usize,
) -> Network {
    let mut along_u = Vec::new();
    let mut along_v = Vec::new();
    for (g, guide) in guides.iter().enumerate() {
        if guide.points.len() < 3 {
            continue;
        }
        let (a, b) = (
            guide.points[0],
            *guide.points.last().unwrap_or(&guide.points[0]),
        );
        // the side each end lies on: the nearest, within reach (on a long
        // narrow loop an end on a short side's middle lies nearer a long
        // side's corner than reach)
        let sides = [left, right, bottom, top];
        let on = |q: DVec3| {
            let d: Vec<f64> = sides.iter().map(|&l| nearest(l, q).1).collect();
            let k = (0..4).min_by(|&i, &j| d[i].total_cmp(&d[j]))?;
            (d[k] < reach).then_some(k)
        };
        // which two opposite sides its ends lie on, and whether it runs
        // their way round
        let (runs_u, forward) = match (on(a), on(b)) {
            (Some(0), Some(1)) => (true, true),
            (Some(1), Some(0)) => (true, false),
            (Some(2), Some(3)) => (false, true),
            (Some(3), Some(2)) => (false, false),
            _ => continue,
        };
        let mut points = guide.points.clone();
        if !forward {
            points.reverse();
        }
        // where it stands across: the two sides' parameters at its ends
        let (from, to) = match runs_u {
            true => (left, right),
            false => (bottom, top),
        };
        let node = (nearest(from, points[0]).0
            + nearest(to, *points.last().unwrap_or(&points[0])).0)
            / 2.0;
        if !(APART..=1.0 - APART).contains(&node) {
            continue;
        }
        // its parameters along are where it lands on the fill made
        // without it ([`settle`]); till then its chord length
        let (params, _) = chord_params(&points);
        let run = Run {
            guide: g,
            node,
            params,
            points,
        };
        match runs_u {
            true => along_u.push(run),
            false => along_v.push(run),
        }
    }
    // each way, guides standing apart, as many as a blend takes
    let thin = |runs: &mut Vec<Run>| {
        runs.sort_by(|a, b| a.node.total_cmp(&b.node));
        let mut kept: Vec<Run> = Vec::new();
        for r in runs.drain(..) {
            if kept.last().is_none_or(|k| r.node - k.node >= APART) {
                kept.push(r);
            }
        }
        if kept.len() > most {
            kept.clear();
        }
        *runs = kept;
    };
    thin(&mut along_u);
    thin(&mut along_v);
    Network { along_u, along_v }
}

/// Grid points each way where a guide point's place on the fill is first
/// looked for, before Newton's method takes it the rest of the way.
const GRID: usize = 24;

/// The network with each guide's parameter along it where each point lands
/// on `bare`, the fill made without the guides, then moved a stretch at a
/// time so that each crosses those running the other way at their places.
/// A guide lying on the fill keeps the parameters it has there, so a
/// network on a surface the fill of its sides already is (a cylinder, a
/// translational surface) gives it back; on the dome, whose sides make a
/// flat fill, each point's is where it stands over it. Chord length
/// mapped as the sides map theirs missed the dome by 0.7 mm, and the
/// plane through the two sides' points at a parameter crossed a three
/// quarter cylinder's arcs twice. A guide whose places do not run on is
/// left to the plate ([`crate::guide`]); one that cannot cross the others
/// where they stand leaves no network at all.
pub(crate) fn settle(network: Network, bare: &Surface) -> Network {
    let grid: Vec<(DVec2, DVec3)> = (0..=GRID)
        .flat_map(|i| (0..=GRID).map(move |j| (i, j)))
        .map(|(i, j)| {
            let uv = DVec2::new(i as f64 / GRID as f64, j as f64 / GRID as f64);
            (uv, bare.point(uv.x, uv.y))
        })
        .collect();
    let mean = grid
        .iter()
        .map(|&(uv, _)| bare.normal(uv.x, uv.y))
        .sum::<DVec3>()
        .normalize_or_zero();
    let land = |run: &mut Run, along_u: bool| {
        let mut last: Option<DVec2> = None;
        let mut params = Vec::with_capacity(run.points.len());
        for &q in &run.points {
            let near = |a: &&(DVec2, DVec3), b: &&(DVec2, DVec3)| {
                a.1.distance(q).total_cmp(&b.1.distance(q))
            };
            let Some(&(start, _)) = grid.iter().min_by(near) else {
                return false;
            };
            let mut found = crate::trim::nearest(bare, start, q);
            if let Some(uv) = last {
                let on = crate::trim::nearest(bare, uv, q);
                if on.1 <= found.1 * (1.0 + 1e-9) + 1e-9 {
                    found = on;
                }
            }
            let at = foot(bare, found.0, q, mean);
            params.push(if along_u { at.x } else { at.y });
            last = Some(found.0);
        }
        let runs_on = params.windows(2).all(|w| w[1] > w[0]);
        if runs_on {
            run.params = params;
        }
        runs_on
    };
    let Network {
        mut along_u,
        mut along_v,
    } = network;
    along_u.retain_mut(|r| land(r, true));
    along_v.retain_mut(|r| land(r, false));
    // each run crosses those running the other way at their places
    let (u_nodes, v_nodes): (Vec<f64>, Vec<f64>) = (
        along_v.iter().map(|r| r.node).collect(),
        along_u.iter().map(|r| r.node).collect(),
    );
    let cross_u: Vec<Vec<(f64, f64)>> = along_u
        .iter()
        .map(|r| along_v.iter().map(|c| crossing(r, c)).collect())
        .collect();
    let mut keep_u = vec![true; along_u.len()];
    let mut keep_v = vec![true; along_v.len()];
    for (i, r) in along_u.iter_mut().enumerate() {
        let fixed = cross_u[i]
            .iter()
            .zip(&u_nodes)
            .map(|(&(t, _), &n)| (t, n))
            .collect();
        match moved(&r.params, fixed) {
            Some(p) => r.params = p,
            None => keep_u[i] = false,
        }
    }
    for (k, c) in along_v.iter_mut().enumerate() {
        let fixed = cross_u
            .iter()
            .zip(&v_nodes)
            .map(|(row, &n)| (row[k].1, n))
            .collect();
        match moved(&c.params, fixed) {
            Some(p) => c.params = p,
            None => keep_v[k] = false,
        }
    }
    // one that cannot cross the others where they stand makes no network
    if keep_u.contains(&false) || keep_v.contains(&false) {
        return Network::default();
    }
    Network { along_u, along_v }
}

/// `run`'s curve at `count` parameters evenly along it, each through the
/// cubic of its four nearest points by parameter: a guide comes as few
/// points as it is drawn with, and fitted on a net finer than them its
/// curve would wander between them (33 points on 32 spans did, 0.007 mm
/// off a surface it lay on).
pub(crate) fn dense(run: &Run, count: usize) -> (Vec<f64>, Vec<DVec3>) {
    let (t, q) = (&run.params, &run.points);
    let n = t.len();
    if n < 4 || count <= n {
        return (t.clone(), q.clone());
    }
    let (lo, hi) = (t[0], t[n - 1]);
    let mut params = Vec::with_capacity(count);
    let mut points = Vec::with_capacity(count);
    for k in 0..count {
        let x = lo + (hi - lo) * k as f64 / (count - 1) as f64;
        let i = t.partition_point(|&s| s <= x).clamp(2, n - 2) - 2;
        let near = &t[i..i + 4];
        let mut p = DVec3::ZERO;
        for (a, &ta) in near.iter().enumerate() {
            let mut w = 1.0;
            for (b, &tb) in near.iter().enumerate() {
                if a != b {
                    w *= (x - tb) / (ta - tb);
                }
            }
            p += q[i + a] * w;
        }
        params.push(x);
        points.push(p);
    }
    (params, points)
}

/// A point of the curve on `knots` (degree `p`) whose poles are `poles`.
pub(crate) fn curve_point(knots: &[f64], p: usize, poles: &[DVec3], t: f64) -> DVec3 {
    let span = find_span(knots, p, t);
    let basis = &ders_basis(knots, p, span, t, 0)[0];
    (0..=p).map(|j| poles[span - p + j] * basis[j]).sum()
}

/// The coefficients (constant first) of the Lagrange polynomial through
/// `nodes` that is 1 at the `k`th and 0 at the others.
fn lagrange(nodes: &[f64], k: usize) -> Vec<f64> {
    let mut poly = vec![1.0];
    for (j, &x) in nodes.iter().enumerate() {
        if j == k {
            continue;
        }
        let d = nodes[k] - x;
        let mut next = vec![0.0; poly.len() + 1];
        for (i, &c) in poly.iter().enumerate() {
            next[i + 1] += c / d;
            next[i] -= c * x / d;
        }
        poly = next;
    }
    poly
}

/// The B-spline coefficients on `knots` (degree `p`) of the polynomial
/// `poly` (constant first, of degree at most `p`): its blossom at each
/// pole's `p` knots.
fn blossoms(knots: &[f64], p: usize, poly: &[f64]) -> Vec<f64> {
    let n = knots.len() - p - 1;
    let binomial =
        |k: usize| -> f64 { (0..k).fold(1.0, |acc, i| acc * (p - i) as f64 / (i + 1) as f64) };
    (0..n)
        .map(|i| {
            // the elementary symmetric sums of the pole's knots
            let mut e = vec![0.0; p + 1];
            e[0] = 1.0;
            for &x in &knots[i + 1..=i + p] {
                for k in (1..=p).rev() {
                    e[k] += e[k - 1] * x;
                }
            }
            poly.iter()
                .enumerate()
                .map(|(k, &c)| c * e[k] / binomial(k))
                .sum()
        })
        .collect()
}

/// The control points on `ku`, `kv` (degree `p`) of the Gordon surface of
/// the network: `rows` the curves along u, each with its place in v (the
/// bottom side at 0 and the top at 1 among them), `cols` those along v with
/// theirs in u, each a curve's poles on its own knots (`ku` for a row).
pub(crate) fn poles(
    p: usize,
    ku: &[f64],
    kv: &[f64],
    rows: &[(f64, Vec<DVec3>)],
    cols: &[(f64, Vec<DVec3>)],
) -> Vec<DVec3> {
    let (nu, nv) = (ku.len() - p - 1, kv.len() - p - 1);
    let u_nodes: Vec<f64> = cols.iter().map(|c| c.0).collect();
    let v_nodes: Vec<f64> = rows.iter().map(|r| r.0).collect();
    let phi: Vec<Vec<f64>> = (0..cols.len())
        .map(|k| blossoms(ku, p, &lagrange(&u_nodes, k)))
        .collect();
    let psi: Vec<Vec<f64>> = (0..rows.len())
        .map(|l| blossoms(kv, p, &lagrange(&v_nodes, l)))
        .collect();
    // where each column crosses each row: the two curves' points there,
    // halfway between should they not quite meet
    let cross: Vec<Vec<DVec3>> = cols
        .iter()
        .map(|(u, c)| {
            rows.iter()
                .map(|(v, r)| (curve_point(kv, p, c, *v) + curve_point(ku, p, r, *u)) / 2.0)
                .collect()
        })
        .collect();
    let mut out = Vec::with_capacity(nu * nv);
    for i in 0..nu {
        for j in 0..nv {
            let along: DVec3 = cols.iter().zip(&phi).map(|((_, c), f)| c[j] * f[i]).sum();
            let across: DVec3 = rows.iter().zip(&psi).map(|((_, r), g)| r[i] * g[j]).sum();
            let both: DVec3 = (0..cols.len())
                .flat_map(|k| (0..rows.len()).map(move |l| (k, l)))
                .map(|(k, l)| cross[k][l] * (phi[k][i] * psi[l][j]))
                .sum();
            out.push(along + across - both);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bspline::clamped_uniform;

    #[test]
    fn a_polynomials_blossoms_are_its_coefficients_on_the_net() {
        // 1 - 3u + 2u² against the curve those coefficients make
        let knots = clamped_uniform(3, 5);
        let poly = [1.0, -3.0, 2.0];
        let c = blossoms(&knots, 3, &poly);
        let poles: Vec<DVec3> = c.iter().map(|&y| DVec3::new(0.0, y, 0.0)).collect();
        for k in 0..=20 {
            let t = k as f64 / 20.0;
            let want = 1.0 - 3.0 * t + 2.0 * t * t;
            assert!((curve_point(&knots, 3, &poles, t).y - want).abs() < 1e-12);
        }
    }

    #[test]
    fn with_no_curve_between_the_sides_it_is_the_coons_patch() {
        // the blends through 0 and 1 alone are the straight joins, at the
        // poles' Greville abscissae as the Coons patch writes them
        let knots = clamped_uniform(3, 4);
        let one = blossoms(&knots, 3, &lagrange(&[0.0, 1.0], 1));
        for (i, c) in one.iter().enumerate() {
            let greville = knots[i + 1..=i + 3].iter().sum::<f64>() / 3.0;
            assert!((c - greville).abs() < 1e-12);
        }
    }
}
