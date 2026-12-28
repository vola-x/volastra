//! What a solve must be, whatever was kept: where it says it solved, every
//! relation met; and a sketch built round a solution comes back to it.

use cad_baselines::sketches::{SketchRec, cases, solved};
use cad_gcs::corpus::{curve_distance, extent, solve, worst_residual};
use rayon::prelude::*;

#[test]
fn a_solve_meets_every_relation_and_finds_the_solution_a_sketch_was_built_round() {
    let wrong: Vec<String> = (cases().par_iter())
        .filter_map(|c| {
            let state = solve(c);
            let rec = SketchRec::of(c, &state);
            if !solved(&rec.status) {
                return None;
            }
            let left = worst_residual(&state);
            if left > 1e-8 {
                return Some(format!("{}: {left:e} left of a relation", c.name));
            }
            let built = c.solution.as_ref().filter(|_| rec.dof == 0)?;
            let off = (built.iter().zip(&state.geometry))
                .map(|(a, b)| curve_distance(&a.geometry, &b.geometry).unwrap_or(f64::INFINITY))
                .fold(0.0, f64::max);
            (off > 1e-6 * extent(&c.state)).then(|| format!("{}: {off:e} off", c.name))
        })
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}
