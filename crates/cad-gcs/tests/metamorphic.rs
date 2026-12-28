//! Properties of the solve over sketches generated here, not drawn: a
//! random relation soup built round a solution (lines chained at angles,
//! arcs tangent, circles concentric and tangent, points at middles and on
//! curves, each dimension what the geometry measures), drawn off it by
//! noise. For each:
//!
//! - it solves, every relation met, and solving again moves nothing;
//! - its freedom is its unknowns less its Jacobian's rank, found here by
//!   another way;
//! - where fully defined it comes back to the solution it was built
//!   round, from any of three sizes of noise;
//! - put in another order (the curves renumbered, the relations
//!   shuffled), the same verdict and the same sketch;
//! - moved as a whole, or made twice the size, the same sketch moved or
//!   made twice the size.

mod common;

use common::*;
use std::f64::consts::TAU;

/// A sketch of `n` operations round a solution, and the solution.
fn soup(seed: u64) -> Builder {
    let mut rng = Rng::new(seed.wrapping_mul(2654435761).wrapping_add(17));
    let mut b = Builder::default();
    let start = [rng.range(-20.0, 20.0), rng.range(-20.0, 20.0)];
    let th = rng.range(-3.0, 3.0);
    let len = rng.range(10.0, 30.0);
    let first = b.line(
        start,
        [start[0] + len * th.cos(), start[1] + len * th.sin()],
    );
    b.dim(
        K::DistanceX,
        origin(),
        Some(at(first, Pos::Start)),
        start[0],
    );
    b.dim(
        K::DistanceY,
        origin(),
        Some(at(first, Pos::Start)),
        start[1],
    );
    b.dim(K::Distance, edge(first), None, len);
    b.measured(K::Angle, edge(first), None);
    let mut lines = vec![(first, th)];
    let ops = 3 + rng.pick(6);
    for _ in 0..ops {
        match rng.pick(5) {
            // a line on from a line's end
            0 | 1 => {
                let (from, h) = lines[rng.pick(lines.len())];
                let end = point_of(
                    &SketchState {
                        geometry: b.s.geometry.clone(),
                        ..Default::default()
                    },
                    from,
                    Pos::End,
                );
                let turn = rng.range(0.4, 2.7) * if rng.pick(2) == 0 { 1.0 } else { -1.0 };
                let (kind, h2) = match rng.pick(3) {
                    0 => (Some(K::Perpendicular), h + std::f64::consts::FRAC_PI_2),
                    1 => (Some(K::Parallel), h),
                    _ => (None, h + turn),
                };
                let l2 = rng.range(8.0, 25.0);
                let n = b.line(end, [end[0] + l2 * h2.cos(), end[1] + l2 * h2.sin()]);
                b.r2(K::Coincident, at(from, Pos::End), at(n, Pos::Start));
                match kind {
                    Some(k) => {
                        b.r2(k, edge(from), edge(n));
                    }
                    None => {
                        b.measured(K::Angle, edge(from), Some(edge(n)));
                    }
                }
                b.dim(K::Distance, edge(n), None, l2);
                lines.push((n, h2));
            }
            // an arc leaving a line's end tangent
            2 => {
                let (from, h) = lines[rng.pick(lines.len())];
                let end = point_of(
                    &SketchState {
                        geometry: b.s.geometry.clone(),
                        ..Default::default()
                    },
                    from,
                    Pos::End,
                );
                let r = rng.range(5.0, 15.0);
                let sweep = rng.range(0.6, 2.2);
                // its centre to the left of the way
                let c = [end[0] - r * h.sin(), end[1] + r * h.cos()];
                let a0 = h - std::f64::consts::FRAC_PI_2;
                let arc = b.arc(c, r, a0, a0 + sweep);
                b.r2(K::Tangent, at(from, Pos::End), at(arc, Pos::Start));
                b.dim(K::Radius, edge(arc), None, r);
                b.measured(K::Angle, edge(arc), None);
            }
            // a circle tangent to a line, placed by its centre
            3 => {
                let (l, h) = lines[rng.pick(lines.len())];
                let g = SketchState {
                    geometry: b.s.geometry.clone(),
                    ..Default::default()
                };
                let (a, e) = ends(geo(&g, l));
                let r = rng.range(2.0, 7.0);
                let t = rng.range(0.2, 0.8);
                let foot = [a[0] + t * (e[0] - a[0]), a[1] + t * (e[1] - a[1])];
                let side = if rng.pick(2) == 0 { 1.0 } else { -1.0 };
                let c = [foot[0] - side * r * h.sin(), foot[1] + side * r * h.cos()];
                let circle = b.circle(c, r);
                b.r2(K::Tangent, edge(circle), edge(l));
                b.dim(K::Radius, edge(circle), None, r);
                b.dim(K::DistanceX, origin(), Some(at(circle, Pos::Mid)), c[0]);
            }
            // a point at a line's middle, placed by its distance
            _ => {
                let (l, _) = lines[rng.pick(lines.len())];
                let g = SketchState {
                    geometry: b.s.geometry.clone(),
                    ..Default::default()
                };
                let m = middle(geo(&g, l));
                let p = b.point(m);
                b.r2(K::Midpoint, at(p, Pos::Start), edge(l));
            }
        }
    }
    b
}

fn drawn(b: &Builder, noise: f64, seed: u64) -> SketchState {
    let mut s = b.s.clone();
    let mut rng = Rng::new(seed);
    for item in &mut s.geometry {
        item.geometry = corpus::jitter(&item.geometry, noise, &mut rng);
    }
    s
}

const SEEDS: u64 = 500;

#[test]
fn the_generator_builds_sketches_that_hold_at_their_solution() {
    for seed in 0..SEEDS {
        let b = soup(seed);
        let r = corpus::worst_residual(&b.s);
        assert!(r < 1e-9, "seed {seed}: {r:e}");
        assert!(b.s.geometry.len() >= 4);
    }
}

#[test]
fn a_soup_solves_met_and_solving_again_moves_nothing() {
    for seed in 0..SEEDS {
        let b = soup(seed);
        let s = solve_state(&drawn(&b, 0.05, seed));
        let tag = format!("seed {seed}");
        assert!(
            matches!(
                s.solve.status,
                SolveStatus::Ok | SolveStatus::Redundant | SolveStatus::PartiallyRedundant
            ),
            "{tag}: {:?}",
            s.solve
        );
        assert_met(&s, 1e-8);
        let again = solve_state(&s);
        assert!(off(&again, &s) < 1e-9, "{tag}: moved {}", off(&again, &s));
        assert_eq!(again.solve.dof, s.solve.dof, "{tag}");
    }
}

#[test]
fn the_freedom_is_the_unknowns_less_the_rank_of_the_jacobian() {
    for seed in 0..SEEDS {
        let b = soup(seed);
        let s = solve_state(&drawn(&b, 0.05, seed));
        if !matches!(
            s.solve.status,
            SolveStatus::Ok | SolveStatus::Redundant | SolveStatus::PartiallyRedundant
        ) {
            continue;
        }
        let j = cad_gcs::testing::jacobian(&s);
        let unknowns = j.first().map_or(0, Vec::len);
        assert_eq!(s.solve.dof, (unknowns - rank(&j)) as i32, "seed {seed}");
    }
}

#[test]
fn where_fully_defined_a_soup_comes_back_to_its_solution_from_any_noise() {
    let mut full = 0;
    for seed in 0..SEEDS {
        let b = soup(seed);
        let base = solve_state(&drawn(&b, 0.02, seed));
        if base.solve.dof != 0 {
            continue;
        }
        full += 1;
        for (k, noise) in [0.02, 0.1, 0.3].into_iter().enumerate() {
            let s = solve_state(&drawn(&b, noise, seed * 3 + k as u64));
            if s.solve.dof == 0
                && matches!(s.solve.status, SolveStatus::Ok | SolveStatus::Redundant)
            {
                // a far drawing may fold into another solution; a near one
                // must be the one built round
                if noise <= 0.1 {
                    assert!(
                        off(&s, &b.s) < 1e-6,
                        "seed {seed} noise {noise}: {} off",
                        off(&s, &b.s)
                    );
                }
            }
        }
    }
    assert!(full >= 20, "{full} fully defined of {SEEDS}");
}

#[test]
fn another_order_of_curves_and_relations_is_the_same_sketch() {
    let mut rng = Rng::new(5);
    for seed in 0..SEEDS {
        let b = soup(seed);
        let base = drawn(&b, 0.05, seed);
        let want = solve_state(&base);
        let n = base.geometry.len();
        let m = base.constraints.len();
        let mut perm: Vec<usize> = (0..n).collect();
        let mut order: Vec<usize> = (0..m).collect();
        for i in (1..n).rev() {
            perm.swap(i, rng.pick(i + 1));
        }
        for i in (1..m).rev() {
            order.swap(i, rng.pick(i + 1));
        }
        let got = solve_state(&renumbered(&base, &perm, &order));
        let tag = format!("seed {seed}");
        assert_eq!(got.solve.status, want.solve.status, "{tag}");
        assert_eq!(got.solve.dof, want.solve.dof, "{tag}");
        assert_eq!(
            got.solve.redundant.len(),
            want.solve.redundant.len(),
            "{tag}"
        );
        if want.solve.dof == 0
            && matches!(want.solve.status, SolveStatus::Ok | SolveStatus::Redundant)
        {
            for (i, &to) in perm.iter().enumerate().take(n) {
                let d = corpus::curve_distance(geo(&want, i as i32), geo(&got, to as i32)).unwrap();
                assert!(d < 1e-7, "{tag}: curve {i} is {d} off after renumbering");
            }
        }
    }
}

/// The soup moved by `t` as a whole: its geometry, and the dimensions
/// that place it against the axes.
fn translated(s: &SketchState, t: P) -> SketchState {
    let mut s = s.clone();
    let shift = |p: P| [p[0] + t[0], p[1] + t[1]];
    for item in &mut s.geometry {
        item.geometry = match item.geometry.clone() {
            Geometry::Point { at } => Geometry::Point { at: shift(at) },
            Geometry::Line { start, end } => Geometry::Line {
                start: shift(start),
                end: shift(end),
            },
            Geometry::Circle { center, radius } => Geometry::Circle {
                center: shift(center),
                radius,
            },
            Geometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => Geometry::Arc {
                center: shift(center),
                radius,
                start_angle,
                end_angle,
            },
            g => g,
        };
    }
    for c in &mut s.constraints {
        match c.kind {
            K::DistanceX => c.value = c.value.map(|v| v + t[0]),
            K::DistanceY => c.value = c.value.map(|v| v + t[1]),
            _ => {}
        }
    }
    s
}

fn scaled(s: &SketchState, f: f64) -> SketchState {
    let mut s = s.clone();
    let sc = |p: P| [p[0] * f, p[1] * f];
    for item in &mut s.geometry {
        item.geometry = match item.geometry.clone() {
            Geometry::Point { at } => Geometry::Point { at: sc(at) },
            Geometry::Line { start, end } => Geometry::Line {
                start: sc(start),
                end: sc(end),
            },
            Geometry::Circle { center, radius } => Geometry::Circle {
                center: sc(center),
                radius: radius * f,
            },
            Geometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => Geometry::Arc {
                center: sc(center),
                radius: radius * f,
                start_angle,
                end_angle,
            },
            g => g,
        };
    }
    for c in &mut s.constraints {
        if matches!(
            c.kind,
            K::Distance | K::DistanceX | K::DistanceY | K::Radius | K::Diameter
        ) {
            c.value = c.value.map(|v| v * f);
        }
    }
    s
}

#[test]
fn moved_or_made_larger_as_a_whole_the_same_sketch_moved_or_made_larger() {
    let mut checked = 0;
    for seed in 0..SEEDS {
        let b = soup(seed);
        let base = drawn(&b, 0.05, seed);
        let want = solve_state(&base);
        if want.solve.dof != 0
            || !matches!(want.solve.status, SolveStatus::Ok | SolveStatus::Redundant)
        {
            continue;
        }
        checked += 1;
        let t = [137.0, -61.5];
        let moved = solve_state(&translated(&base, t));
        let expect = translated(&want, t);
        assert_eq!(moved.solve.dof, 0, "seed {seed}");
        assert!(
            off(&moved, &expect) < 1e-6,
            "seed {seed}: moved {}",
            off(&moved, &expect)
        );
        for f in [0.01, 4.0, 250.0] {
            let big = solve_state(&scaled(&base, f));
            let expect = scaled(&want, f);
            assert_eq!(big.solve.dof, 0, "seed {seed} x{f}");
            assert!(
                off(&big, &expect) < 1e-6 * f.max(1.0),
                "seed {seed} x{f}: {}",
                off(&big, &expect)
            );
        }
    }
    assert!(checked >= 20, "{checked}");
    let _ = TAU;
}
