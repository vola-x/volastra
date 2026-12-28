//! A piece of a Cut deleted by a point, found again after edits before the Cut,
//! the pieces' names lasting through them.

use cad_baselines::features::{build_case, named_ids};
use cad_baselines::script::Case;

/// A piece deleted by a point, then the box grown and the line moved past
/// the point: the point names the piece holding it each time (the left one
/// while the line is right of it, then the right one), the kept piece is
/// the box's body.
#[test]
fn a_deleted_piece_is_found_again_by_its_point_after_edits_before_the_cut() {
    let cases: Vec<Case> = cad_baselines::cases("surfaceops");
    let case = (cases.into_iter())
        .find(|c| c.name == "cut/a deleted piece found again after edits before the cut")
        .expect("the case");
    for n in 1..=case.states.len() {
        let mut partial = case.clone();
        partial.states.truncate(n);
        let (part, bodies) = build_case(&partial).expect("it builds");
        assert_eq!(bodies.len(), 1, "state {n}: one piece kept");
        let ids = named_ids(&part, &part.bodies());
        assert_eq!(ids[0].0, "e1", "state {n}: the kept piece is the box");
        let m = bodies[0].1.shape.mass_properties().unwrap();
        // the line at 8 keeps the right (x 8 to the box's end); at 2, the
        // point at x = 3 is in the right piece, so the left (0 to 2) stays
        let (lo, hi) = match n {
            1 => (8.0, 20.0),
            2 => (8.0, 30.0),
            _ => (0.0, 2.0),
        };
        assert!(
            (m.low[0] - lo).abs() < 1e-6 && (m.high[0] - hi).abs() < 1e-6,
            "state {n}: {m:?}"
        );
    }
}
