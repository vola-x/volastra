//! The timed sketches' solves and drag steps, medians of many runs: a
//! quick look (`make baselines-speed` compares with the times kept).
//!
//!     cargo run --release -p cad-gcs --example speed_probe [sizes] [seconds to loop]

use cad_gcs::corpus::Builder;
use cad_protocol::sketch::{ConstraintKind, GeoId, GeoRef, Geometry, PointPos, SketchState};
use std::time::Instant;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// A drag step's median with every curve of `state` selected and dragged by
/// the first line's end.
fn all_together(state: &cad_protocol::sketch::SketchState) -> Option<f64> {
    let mut solver = cad_gcs::Solver::new();
    let mut d = state.clone();
    cad_gcs::solve_with(&mut solver, &mut d, None);
    let Geometry::Line { start, end } = d.geometry[0].geometry else {
        return None;
    };
    let along: Vec<_> = (1..d.geometry.len() as i32)
        .map(|g| GeoRef {
            geo: GeoId(g),
            pos: PointPos::None,
        })
        .collect();
    let mid = [(start[0] + end[0]) / 2.0, (start[1] + end[1]) / 2.0];
    let steps = (1..12)
        .map(|k| {
            let to = [mid[0] + 0.5 * k as f64, mid[1] + 0.3 * k as f64];
            let t = Instant::now();
            cad_gcs::drag_with(
                &mut solver,
                &mut d,
                GeoId(0),
                PointPos::None,
                to,
                &along,
                None,
            );
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    Some(median(steps))
}

/// Sketches of `n` lines many relations of which read one line, and one of
/// lines nothing ties.
fn hubs(n: usize) -> Vec<(String, SketchState)> {
    let at = |geo: i32, pos| GeoRef {
        geo: GeoId(geo),
        pos,
    };
    let edge = |geo: i32| at(geo, PointPos::None);
    let hub = |b: &mut Builder| b.line([0.0, 0.0], [3.0, 90.0]);
    let mut mirrored = Builder::default();
    let c = hub(&mut mirrored);
    for i in 0..n / 2 {
        let y = i as f64 * 0.3;
        let l = mirrored.line([10.0, y], [20.0, y + 2.0]);
        let r = mirrored.line([-10.0, y], [-20.0, y + 2.0]);
        for pos in [PointPos::Start, PointPos::End] {
            let k = mirrored.r2(ConstraintKind::Symmetric, at(l, pos), at(r, pos));
            mirrored.s.constraints[k as usize].third = Some(edge(c));
        }
    }
    let mut alike = Builder::default();
    let c = hub(&mut alike);
    for i in 0..n {
        let x = 5.0 + i as f64;
        let l = alike.line([x, 0.0], [x + 2.0, 70.0]);
        alike.r2(ConstraintKind::Equal, edge(l), edge(c));
        alike.r2(ConstraintKind::Parallel, edge(l), edge(c));
    }
    let mut loose = Builder::default();
    for i in 0..n {
        loose.line([i as f64, 0.0], [i as f64 + 2.0, 7.0]);
    }
    vec![
        (format!("mirrored/{n}"), mirrored.s),
        (format!("alike/{n}"), alike.s),
        (format!("unrelated/{n}"), loose.s),
    ]
}

/// Those sketches' solves and drag steps, the second line's end dragged.
fn time_hubs(n: usize) {
    for (name, state) in hubs(n) {
        let mut solver = cad_gcs::Solver::new();
        let mut d = state.clone();
        let t = Instant::now();
        cad_gcs::solve_with(&mut solver, &mut d, None);
        let solve = t.elapsed().as_secs_f64() * 1e3;
        let Geometry::Line { end, .. } = d.geometry[1].geometry else {
            continue;
        };
        let steps = (1..10)
            .map(|k| {
                let to = [end[0] + 0.5 * k as f64, end[1] + 0.3 * k as f64];
                let t = Instant::now();
                cad_gcs::drag_with(&mut solver, &mut d, GeoId(1), PointPos::End, to, &[], None);
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        println!(
            "{name:<22} solve {solve:>10.4} ms ({:?} dof {})  drag step {:>8.4} ms, everything {:>8.4} ms",
            d.solve.status,
            d.solve.dof,
            median(steps),
            all_together(&state).unwrap_or(f64::NAN)
        );
    }
}

fn main() {
    let sizes: Vec<usize> = std::env::args()
        .nth(1)
        .map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect())
        .unwrap_or_else(|| vec![10, 100, 1000, 5000]);
    let spin: f64 = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0.0);
    for &n in &sizes {
        time_hubs(n);
    }
    for case in cad_gcs::corpus::speed_cases(&sizes) {
        let runs = if case.state.geometry.len() > 1000 {
            9
        } else {
            201
        };
        let mut solves = vec![];
        let mut s = case.state.clone();
        let until = Instant::now();
        loop {
            for _ in 0..runs {
                s = case.state.clone();
                let t = Instant::now();
                cad_gcs::solve(&mut s);
                solves.push(t.elapsed().as_secs_f64() * 1e3);
            }
            if until.elapsed().as_secs_f64() >= spin {
                break;
            }
        }
        let mut solver = cad_gcs::Solver::new();
        let mut d = case.state.clone();
        cad_gcs::solve_with(&mut solver, &mut d, None);
        let Geometry::Line { end, .. } = d.geometry[0].geometry else {
            continue;
        };
        let steps: Vec<f64> = (0..21)
            .map(|k| {
                let to = [end[0] + 0.05 * k as f64, end[1] + 0.03 * k as f64];
                let t = Instant::now();
                cad_gcs::drag_with(&mut solver, &mut d, GeoId(0), PointPos::End, to, &[], None);
                t.elapsed().as_secs_f64() * 1e3
            })
            .skip(1)
            .collect();
        println!(
            "{:<22} solve {:>10.4} ms ({:?} dof {})  drag step {:>8.4} ms",
            case.name,
            median(solves),
            s.solve.status,
            s.solve.dof,
            median(steps)
        );
        // the same without its sizes: free to move, one end dragged and
        // everything selected
        let mut loose = case.state.clone();
        loose.constraints.retain(|c| {
            !matches!(
                c.kind,
                ConstraintKind::Distance
                    | ConstraintKind::DistanceX
                    | ConstraintKind::DistanceY
                    | ConstraintKind::Angle
            )
        });
        let mut solver = cad_gcs::Solver::new();
        cad_gcs::solve_with(&mut solver, &mut loose, None);
        let mut d = loose.clone();
        let steps = (0..12)
            .map(|k| {
                let to = [end[0] + 0.5 * k as f64, end[1] + 0.3 * k as f64];
                let t = Instant::now();
                cad_gcs::drag_with(&mut solver, &mut d, GeoId(0), PointPos::End, to, &[], None);
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        println!(
            "{:<22} loose (dof {}): drag step {:>8.4} ms, everything {:>8.4} ms",
            "",
            loose.solve.dof,
            median(steps),
            all_together(&loose).unwrap_or(f64::NAN)
        );
    }
}
