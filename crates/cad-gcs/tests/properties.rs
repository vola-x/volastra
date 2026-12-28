//! Properties every solve has, over the whole corpus
//! (`cad_gcs::corpus`), FreeCAD or not:
//!
//! - a sketch solved, moved off a little and solved again comes back: to
//!   the same report, and where it is fully defined to the same geometry;
//! - its degrees of freedom are its unknowns less its Jacobian's rank,
//!   the rank found here by another way (dense QR with column pivoting
//!   over every row, the solver's merges and components left out).

use cad_gcs::corpus::{self, Case, Rng};
use cad_protocol::sketch::{ConstraintKind, SketchState, SolveStatus};

fn solvable(case: &Case) -> bool {
    !case.timed
}

/// The smallest thing a sketch is made of (a line's length, a round
/// curve's radius, an ellipse's minor radius): noise past a fraction of it
/// moves the drawing into another sketch, not off the same one.
fn feature_size(s: &SketchState) -> f64 {
    use cad_protocol::sketch::Geometry as G;
    let d = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    s.geometry
        .iter()
        .filter_map(|g| match &g.geometry {
            G::Line { start, end } => Some(d(*start, *end)),
            G::Circle { radius, .. } | G::Arc { radius, .. } => Some(*radius),
            G::Ellipse { minor_radius, .. } | G::EllipticalArc { minor_radius, .. } => {
                Some(*minor_radius)
            }
            _ => None,
        })
        .filter(|x| *x > 0.0)
        .fold(f64::MAX, f64::min)
}

fn solved(case: &Case) -> SketchState {
    let mut s = case.state.clone();
    cad_gcs::solve(&mut s);
    s
}

fn extent(s: &SketchState) -> f64 {
    let mut m: f64 = 1.0;
    for g in &s.geometry {
        if let Ok(v) = serde_json::to_value(&g.geometry) {
            walk(&v, &mut m);
        }
    }
    m
}

fn walk(v: &serde_json::Value, m: &mut f64) {
    match v {
        serde_json::Value::Number(n) => *m = m.max(n.as_f64().unwrap_or(0.0).abs()),
        serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, m)),
        serde_json::Value::Object(o) => o.values().for_each(|x| walk(x, m)),
        _ => {}
    }
}

/// Solved, moved off by noise of three sizes, solved again: the same
/// report, every relation met, and a fully defined sketch back where it
/// was.
#[test]
fn a_solved_sketch_moved_off_comes_back() {
    let mut bad = vec![];
    let mut checked = 0;
    for case in corpus::cases().iter().filter(|c| solvable(c)) {
        let first = solved(case);
        let report = &first.solve;
        if !matches!(report.status, SolveStatus::Ok | SolveStatus::Redundant)
            || !report.partially_redundant.is_empty()
        {
            continue;
        }
        let size = extent(&first);
        let mut rng = Rng::new(case.name.len() as u64 * 7919 + 13);
        let smallest = feature_size(&first);
        for noise in [1e-6, 1e-3, 0.05] {
            if noise > 0.2 * smallest {
                continue;
            }
            // what a Fix holds stays (it is held where it is): the rest
            // moves off
            let held: Vec<i32> = case
                .state
                .constraints
                .iter()
                .filter(|c| c.kind == ConstraintKind::Fix)
                .map(|c| c.first.geo.0)
                .collect();
            let mut moved = first.clone();
            for item in &mut moved.geometry {
                if !held.contains(&item.id.0) {
                    item.geometry = corpus::jitter(&item.geometry, noise, &mut rng);
                }
            }
            cad_gcs::solve(&mut moved);
            let again = &moved.solve;
            checked += 1;
            if again.status != report.status
                || again.dof != report.dof
                || again.redundant != report.redundant
                || again.conflicting != report.conflicting
            {
                bad.push(format!(
                    "{} (noise {noise}): {:?} dof {} redundant {:?}, then {:?} dof {} redundant {:?}",
                    case.name,
                    report.status,
                    report.dof,
                    report.redundant,
                    again.status,
                    again.dof,
                    again.redundant
                ));
                continue;
            }
            let left = corpus::worst_residual(&moved);
            if left > 1e-8 {
                bad.push(format!(
                    "{} (noise {noise}): {left:e} left unmet",
                    case.name
                ));
                continue;
            }
            if report.dof == 0 {
                let off = first
                    .geometry
                    .iter()
                    .zip(&moved.geometry)
                    .map(|(a, b)| {
                        corpus::curve_distance(&a.geometry, &b.geometry).unwrap_or(f64::INFINITY)
                    })
                    .fold(0.0, f64::max);
                if off > 1e-7 * size {
                    bad.push(format!("{} (noise {noise}): {off:e} away", case.name));
                }
            }
        }
    }
    assert!(checked > 1500, "only {checked} solves checked");
    assert!(bad.is_empty(), "{} of {checked}: {bad:#?}", bad.len());
}

/// The rank of `rows` (dense), by Householder QR with column pivoting:
/// a pivot under 1e-9 times the first ends it.
#[allow(clippy::needless_range_loop)] // a column of rows, by index
fn rank(rows: &[Vec<f64>]) -> usize {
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
        // the reflection taking column r below row r to its first entry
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

/// Degrees of freedom: the unknowns less the rank of every row's
/// gradient, at the solved geometry, wherever nothing conflicts.
#[test]
fn freedom_is_the_unknowns_less_the_rank() {
    let mut bad = vec![];
    let mut checked = 0;
    for case in corpus::cases().iter().filter(|c| solvable(c)) {
        let s = solved(case);
        let report = &s.solve;
        if !matches!(report.status, SolveStatus::Ok | SolveStatus::Redundant)
            && !matches!(report.status, SolveStatus::PartiallyRedundant)
        {
            continue;
        }
        let j = cad_gcs::testing::jacobian(&s);
        let unknowns = j.first().map_or(0, Vec::len);
        if unknowns > 400 {
            continue;
        }
        if j.is_empty() {
            continue;
        }
        checked += 1;
        let dof = unknowns as i32 - rank(&j) as i32;
        if dof != report.dof {
            bad.push(format!(
                "{}: {} unknowns, rank {} (dof {dof}), the solver's dof {}",
                case.name,
                unknowns,
                rank(&j),
                report.dof
            ));
        }
    }
    assert!(checked > 500, "only {checked} checked");
    assert!(bad.is_empty(), "{} of {checked}: {bad:#?}", bad.len());
}
