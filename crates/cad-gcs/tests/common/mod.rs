//! What the solver's test files share: a sketch built with the corpus's
//! `Builder`, solved, and read back (a line's ends, a circle's centre, an
//! arc's ends as points), the residual and freedom checks every test
//! makes, and the unseen order of blame in words.

#![allow(dead_code, unused_imports)]

pub use cad_gcs::corpus::{self, Builder, Rng, at, edge, origin};
pub use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind as K, GeoId, GeoRef, Geometry, GeometryItem,
    PointPos as Pos, RefSlot, SketchState, SolveStatus,
};

pub type P = [f64; 2];

/// `b`'s sketch solved as any edit solves it.
pub fn solved(b: &Builder) -> SketchState {
    solve_state(&b.s)
}

pub fn solve_state(s: &SketchState) -> SketchState {
    let mut s = s.clone();
    cad_gcs::solve(&mut s);
    s
}

pub fn geo(s: &SketchState, i: i32) -> &Geometry {
    if i >= 0 {
        &s.geometry[i as usize].geometry
    } else {
        &s.external[(-3 - i) as usize].geometry
    }
}

pub fn ends(g: &Geometry) -> (P, P) {
    match *g {
        Geometry::Line { start, end } => (start, end),
        _ => panic!("a line: {g:?}"),
    }
}

pub fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub fn length(g: &Geometry) -> f64 {
    let (a, b) = ends(g);
    dist(a, b)
}

pub fn middle(g: &Geometry) -> P {
    let (a, b) = ends(g);
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}

/// A line's direction angle, radians in (-pi, pi].
pub fn heading(g: &Geometry) -> f64 {
    let (a, b) = ends(g);
    (b[1] - a[1]).atan2(b[0] - a[0])
}

pub fn centre(g: &Geometry) -> P {
    match *g {
        Geometry::Circle { center, .. }
        | Geometry::Arc { center, .. }
        | Geometry::Ellipse { center, .. }
        | Geometry::EllipticalArc { center, .. } => center,
        Geometry::Point { at } => at,
        _ => panic!("a round curve: {g:?}"),
    }
}

pub fn radius(g: &Geometry) -> f64 {
    match *g {
        Geometry::Circle { radius, .. } | Geometry::Arc { radius, .. } => radius,
        _ => panic!("a circle or an arc: {g:?}"),
    }
}

/// An arc's start and end as points.
pub fn arc_ends(g: &Geometry) -> (P, P) {
    match *g {
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => (
            [
                center[0] + radius * start_angle.cos(),
                center[1] + radius * start_angle.sin(),
            ],
            [
                center[0] + radius * end_angle.cos(),
                center[1] + radius * end_angle.sin(),
            ],
        ),
        _ => panic!("an arc: {g:?}"),
    }
}

/// The point `pos` of curve `i`, as a relation names it.
pub fn point_of(s: &SketchState, i: i32, pos: Pos) -> P {
    let g = geo(s, i);
    match (g, pos) {
        (Geometry::Point { at }, _) => *at,
        (Geometry::Line { start, .. }, Pos::Start) => *start,
        (Geometry::Line { end, .. }, Pos::End) => *end,
        (Geometry::Line { .. }, Pos::Mid) => middle(g),
        (Geometry::BSpline { knots, .. }, Pos::Start) => {
            corpus::spline_point(g, *knots.first().unwrap())
        }
        (Geometry::BSpline { knots, .. }, Pos::End) => {
            corpus::spline_point(g, *knots.last().unwrap())
        }
        (Geometry::Arc { .. }, Pos::Start) => arc_ends(g).0,
        (Geometry::Arc { .. }, Pos::End) => arc_ends(g).1,
        (_, Pos::Mid) => centre(g),
        _ => panic!("{pos:?} of {g:?}"),
    }
}

pub fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

/// Every driving relation met to `tol` at the state's geometry.
pub fn assert_met(s: &SketchState, tol: f64) {
    let r = corpus::worst_residual(s);
    assert!(r <= tol, "a relation is left {r:e} unmet");
}

/// Solved: Ok, or Redundant (every relation still met), no conflict.
pub fn assert_solved(s: &SketchState) {
    assert!(
        matches!(
            s.solve.status,
            SolveStatus::Ok | SolveStatus::Redundant | SolveStatus::PartiallyRedundant
        ),
        "not solved: {:?}",
        s.solve
    );
    assert_met(s, 1e-8);
}

/// A sketch's geometry as it stands: two states compared curve by curve.
pub fn off(a: &SketchState, b: &SketchState) -> f64 {
    a.geometry
        .iter()
        .zip(&b.geometry)
        .map(|(x, y)| corpus::curve_distance(&x.geometry, &y.geometry).unwrap_or(f64::INFINITY))
        .fold(0.0, f64::max)
}

pub fn ids(v: &[ConstraintId]) -> Vec<u32> {
    v.iter().map(|c| c.0).collect()
}

/// Whether the report names `geo`'s `pos` free.
pub fn is_free(s: &SketchState, geo: i32, pos: Pos) -> bool {
    s.solve
        .free
        .iter()
        .any(|g| g.geo == GeoId(geo) && g.pos == pos)
}

/// The sketch with relation `k` taken out (the rest renumbered).
pub fn without(s: &SketchState, k: usize) -> SketchState {
    let mut s = s.clone();
    s.constraints.remove(k);
    for (i, c) in s.constraints.iter_mut().enumerate() {
        c.id = ConstraintId(i as u32);
    }
    s
}

/// A relation that does not drive: a reference dimension, which reports.
pub fn reference(b: &mut Builder, k: u32) {
    b.s.constraints[k as usize].driving = false;
}

/// A B-spline's weights (all 1 where it keeps none).
pub fn weights_of(g: &Geometry) -> Vec<f64> {
    match g {
        Geometry::BSpline { poles, weights, .. } => {
            if weights.is_empty() {
                vec![1.0; poles.len()]
            } else {
                weights.clone()
            }
        }
        _ => panic!("a B-spline: {g:?}"),
    }
}

pub fn poles_of(g: &Geometry) -> Vec<P> {
    match g {
        Geometry::BSpline { poles, .. } => poles.clone(),
        _ => panic!("a B-spline: {g:?}"),
    }
}

/// The distance from `p` to a B-spline's curve between its ends: the
/// nearest of a thousand samples, refined by bisection of the span round
/// it.
pub fn distance_to_spline(g: &Geometry, p: P) -> f64 {
    let Geometry::BSpline { knots, .. } = g else {
        panic!("a B-spline: {g:?}")
    };
    let (u0, u1) = (*knots.first().unwrap(), *knots.last().unwrap());
    let n = 1000;
    let at = |k: usize| u0 + (u1 - u0) * k as f64 / n as f64;
    let best = (0..=n)
        .min_by(|&a, &b| {
            dist(p, corpus::spline_point(g, at(a)))
                .total_cmp(&dist(p, corpus::spline_point(g, at(b))))
        })
        .unwrap();
    let (mut lo, mut hi) = (at(best.saturating_sub(1)), at((best + 1).min(n)));
    for _ in 0..60 {
        let (m1, m2) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
        if dist(p, corpus::spline_point(g, m1)) < dist(p, corpus::spline_point(g, m2)) {
            hi = m2;
        } else {
            lo = m1;
        }
    }
    dist(p, corpus::spline_point(g, 0.5 * (lo + hi)))
}

/// The rank of `rows` (dense), by Householder QR with column pivoting: a
/// pivot under 1e-9 times the first ends it. Another way to the freedom
/// than the solver's own.
#[allow(clippy::needless_range_loop)]
pub fn rank(rows: &[Vec<f64>]) -> usize {
    let m = rows.len();
    if m == 0 {
        return 0;
    }
    let n = rows[0].len();
    let mut a: Vec<Vec<f64>> = rows.to_vec();
    let mut norms: Vec<f64> = (0..n)
        .map(|j| a.iter().map(|r| r[j] * r[j]).sum::<f64>())
        .collect();
    let mut first = 0.0;
    let mut r = 0;
    while r < m.min(n) {
        let (j, best) =
            norms.iter().enumerate().skip(r).fold(
                (r, -1.0),
                |acc, (j, &v)| if v > acc.1 { (j, v) } else { acc },
            );
        if r == 0 {
            first = best.sqrt();
        }
        if best.sqrt() <= 1e-9 * first.max(1e-300) {
            break;
        }
        for row in a.iter_mut() {
            row.swap(r, j);
        }
        norms.swap(r, j);
        let alpha = (r..m).map(|i| a[i][r] * a[i][r]).sum::<f64>().sqrt();
        let alpha = if a[r][r] > 0.0 { -alpha } else { alpha };
        let mut v: Vec<f64> = (r..m).map(|i| a[i][r]).collect();
        v[0] -= alpha;
        let vv: f64 = v.iter().map(|x| x * x).sum();
        if vv > 0.0 {
            for c in r..n {
                let dot: f64 = (r..m).map(|i| v[i - r] * a[i][c]).sum();
                let k = 2.0 * dot / vv;
                for i in r..m {
                    a[i][c] -= k * v[i - r];
                }
            }
        }
        for (c, norm) in norms.iter_mut().enumerate().skip(r + 1) {
            *norm = (r + 1..m).map(|i| a[i][c] * a[i][c]).sum();
        }
        r += 1;
    }
    r
}

/// The sketch with its curves renumbered by `perm` (curve `i` becomes
/// `perm[i]`), every relation's references following, relations in the
/// order given by `order` (indices into the relations).
pub fn renumbered(s: &SketchState, perm: &[usize], order: &[usize]) -> SketchState {
    let mut geometry = vec![None; s.geometry.len()];
    for (i, item) in s.geometry.iter().enumerate() {
        geometry[perm[i]] = Some(GeometryItem {
            id: GeoId(perm[i] as i32),
            ..item.clone()
        });
    }
    let map = |r: GeoRef| GeoRef {
        geo: if r.geo.0 >= 0 {
            GeoId(perm[r.geo.0 as usize] as i32)
        } else {
            r.geo
        },
        pos: r.pos,
    };
    let constraints = order
        .iter()
        .enumerate()
        .map(|(k, &i)| {
            let c = &s.constraints[i];
            Constraint {
                id: ConstraintId(k as u32),
                first: map(c.first),
                second: c.second.map(map),
                third: c.third.map(map),
                ..c.clone()
            }
        })
        .collect();
    SketchState {
        geometry: geometry.into_iter().map(Option::unwrap).collect(),
        constraints,
        ..s.clone()
    }
}
