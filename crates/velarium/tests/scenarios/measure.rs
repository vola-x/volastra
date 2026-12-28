//! How the scenarios measure: how far a surface lies off the shape it should
//! be and off another surface (both ways, every patch), and how evenly it
//! bends along its rows. Every distance is to the nearest point found by
//! Gauss-Newton from the nearest of a grid, so nothing depends on how either
//! side is parametrised.

use crate::route::Motion;
use crate::shape::Shape;
use glam::DVec3;
use velarium::Surface;

/// Points over a surface's parameters, `n` by `n`.
fn samples(s: &Surface, n: usize) -> Vec<DVec3> {
    (0..=n)
        .flat_map(|i| (0..=n).map(move |j| (i as f64 / n as f64, j as f64 / n as f64)))
        .map(|(u, v)| s.point(u, v))
        .collect()
}

/// The nearest point to `p` of a map over the unit square with derivatives
/// `d(u, v) -> (point, along u, along v)`.
fn nearest(d: &dyn Fn(f64, f64) -> [DVec3; 3], p: DVec3) -> f64 {
    let (nu, nv) = (160, 16);
    let mut best = (f64::MAX, 0.0, 0.0);
    for i in 0..=nu {
        for j in 0..=nv {
            let (u, v) = (i as f64 / nu as f64, j as f64 / nv as f64);
            let q = d(u, v)[0];
            let e = q.distance_squared(p);
            if e < best.0 {
                best = (e, u, v);
            }
        }
    }
    // Gauss-Newton, each step halved until it comes nearer, so a step read
    // where the map turns fast cannot leap past a round to the far side
    let (mut u, mut v, mut e) = (best.1, best.2, best.0);
    for _ in 0..40 {
        let [q, du, dv] = d(u, v);
        let r = q - p;
        let (a, b, c) = (du.dot(du), du.dot(dv), dv.dot(dv));
        let (g1, g2) = (du.dot(r), dv.dot(r));
        let det = a * c - b * b;
        if det.abs() < 1e-300 {
            break;
        }
        let (su, sv) = ((c * g1 - b * g2) / det, (a * g2 - b * g1) / det);
        let mut k = 1.0;
        let mut moved = false;
        while k > 1e-6 {
            let (nu, nv) = ((u - k * su).clamp(0.0, 1.0), (v - k * sv).clamp(0.0, 1.0));
            let ne = d(nu, nv)[0].distance_squared(p);
            if ne < e {
                (u, v, e, moved) = (nu, nv, ne, true);
                break;
            }
            k *= 0.5;
        }
        if !moved {
            break;
        }
    }
    d(u, v)[0].distance(p)
}

/// How far `p` lies from the surface, mm.
pub fn on_surface(s: &Surface, p: DVec3) -> f64 {
    nearest(&|u, v| s.derivs(u, v), p)
}

pub fn on_shape(shape: &Shape, p: DVec3) -> f64 {
    let at = &shape.at;
    let h = 1e-6;
    nearest(
        &|u, v| {
            [
                at(u, v),
                (at(u + h, v) - at(u - h, v)) / (2.0 * h),
                (at(u, v + h) - at(u, v - h)) / (2.0 * h),
            ]
        },
        p,
    )
}

/// How far the surfaces lie off the shape at worst, mm.
pub fn off(surfaces: &[Surface], shape: &Shape) -> f64 {
    surfaces
        .iter()
        .flat_map(|s| samples(s, 40))
        .map(|p| on_shape(shape, p))
        .fold(0.0, f64::max)
}

/// How far apart two sets of patches lie at worst, each way, the first moved
/// by `motion`, mm.
pub fn apart_moved(a: &[Surface], motion: Motion, b: &[Surface]) -> f64 {
    let near_b = |p: DVec3| b.iter().map(|s| on_surface(s, p)).fold(f64::MAX, f64::min);
    let a_moved: Vec<Vec<DVec3>> = a
        .iter()
        .map(|s| {
            samples(s, 24)
                .into_iter()
                .map(|p| motion.point(p))
                .collect()
        })
        .collect();
    let one = a_moved
        .iter()
        .flatten()
        .map(|p| near_b(*p))
        .fold(0.0, f64::max);
    // and back: b's points against a moved, through a's own parameters
    let inverse = Motion {
        turn: motion.turn.inverse(),
        by: -(motion.turn.inverse() * motion.by),
    };
    let near_a = |p: DVec3| {
        a.iter()
            .map(|s| on_surface(s, inverse.point(p)))
            .fold(f64::MAX, f64::min)
    };
    let other = b
        .iter()
        .flat_map(|s| samples(s, 24))
        .map(near_a)
        .fold(0.0, f64::max);
    one.max(other)
}

pub fn apart(a: &[Surface], b: &[Surface]) -> f64 {
    apart_moved(a, Motion::NONE, b)
}

/// The surface's mean curvature at (u, v), 1/mm.
pub fn mean_curvature(s: &Surface, u: f64, v: f64) -> f64 {
    let [_, su, sv, suu, suv, svv] = s.second(u, v);
    let n = su.cross(sv).normalize_or_zero();
    let (e, f, g) = (su.dot(su), su.dot(sv), sv.dot(sv));
    let (l, m, nn) = (suu.dot(n), suv.dot(n), svv.dot(n));
    (e * nn - 2.0 * f * m + g * l) / (2.0 * (e * g - f * f))
}

/// How much the mean curvature goes up and down along the row at v: its
/// total variation over u, 1/mm. A surface that rings along its rows (its
/// curvature's slope turning knot by knot) scores far above one bending as
/// evenly as its edges let it.
pub fn ringing(s: &Surface, v: f64) -> f64 {
    let n = 4000;
    let h: Vec<f64> = (0..=n)
        .map(|k| mean_curvature(s, k as f64 / n as f64, v))
        .collect();
    h.windows(2).map(|w| (w[1] - w[0]).abs()).sum()
}

/// How many places of a grid over the surface its normal turns over at, from
/// one to the next along either way: none on a surface that nowhere folds
/// back on itself. Fine along u, where a fold beside an end is a small share
/// of a long edge.
pub fn folds(s: &Surface) -> usize {
    let (nu, nv) = (2400, 40);
    let normal = |i: usize, j: usize| {
        let [_, su, sv, ..] = s.second(i as f64 / nu as f64, j as f64 / nv as f64);
        su.cross(sv).normalize_or_zero()
    };
    let grid: Vec<Vec<DVec3>> = (0..=nu)
        .map(|i| (0..=nv).map(|j| normal(i, j)).collect())
        .collect();
    let mut count = 0;
    for i in 0..=nu {
        for j in 0..=nv {
            let n = grid[i][j];
            if (i < nu && n.dot(grid[i + 1][j]) < 0.0) || (j < nv && n.dot(grid[i][j + 1]) < 0.0) {
                count += 1;
            }
        }
    }
    count
}

/// Two surfaces along the side they share (each one's u = 0 or u = 1,
/// whichever pair lies together): how far apart they are there at most, mm,
/// and how far their tangent planes turn apart at most, degrees.
pub fn across_a_side(a: &Surface, b: &Surface) -> (f64, f64) {
    let near = |s: &Surface, u: f64, p: DVec3| -> (f64, f64) {
        // the nearest of the side's points, from the nearest of a row of them
        let n = 400;
        let mut best = (0.0, f64::MAX);
        for i in 0..=n {
            let v = i as f64 / n as f64;
            let d = s.point(u, v).distance(p);
            if d < best.1 {
                best = (v, d);
            }
        }
        let (mut lo, mut hi) = (
            (best.0 - 1.0 / n as f64).max(0.0),
            (best.0 + 1.0 / n as f64).min(1.0),
        );
        for _ in 0..60 {
            let (m1, m2) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
            if s.point(u, m1).distance(p) < s.point(u, m2).distance(p) {
                hi = m2;
            } else {
                lo = m1;
            }
        }
        let v = (lo + hi) / 2.0;
        (v, s.point(u, v).distance(p))
    };
    let mut found = (f64::MAX, 0.0);
    for ua in [0.0, 1.0] {
        for ub in [0.0, 1.0] {
            let (mut gap, mut turn): (f64, f64) = (0.0, 0.0);
            for k in 0..=200 {
                let v = k as f64 / 200.0;
                let p = a.point(ua, v);
                let (vb, d) = near(b, ub, p);
                gap = gap.max(d);
                let angle = a.normal(ua, v).angle_between(b.normal(ub, vb)).to_degrees();
                turn = turn.max(angle.min(180.0 - angle));
            }
            if gap < found.0 {
                found = (gap, turn);
            }
        }
    }
    found
}
