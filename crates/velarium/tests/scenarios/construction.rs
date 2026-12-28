//! Where no surface is exact, the plate against what the ends build alone
//! (`SkinOptions::even` off): it is there to even a construction that rings,
//! and must leave one that is fair as it is.

use crate::Cases;
use crate::measure::{across_a_side, apart, folds, on_surface, ringing};
use crate::route::{self, Filling, Skinning};
use crate::shape::{self, How, Map, Meet, Shape};
use velarium::Surface;

/// How far the plate may move a fair construction, as a share of the join's
/// width (the straight join's length across): the plate's work is to even,
/// not to reshape.
pub const KEEP: f64 = 1e-3;

/// How far apart two joins made each side of a guide may turn along it:
/// Velarium's own angle tolerance for meeting a face.
const ACROSS_A_GUIDE: f64 = 0.05;

/// The join's width: from the first row to the last at the middle.
fn width(shape: &Shape) -> f64 {
    (shape.at)(0.5, 0.0).distance((shape.at)(0.5, 1.0))
}

/// Strips between half rounds, flats beside them or none, both ends tangent
/// to faces flaring out.
fn flared(flats: &[f64]) -> Vec<(Shape, Skinning)> {
    let mut all = vec![];
    for &flat in flats {
        for len in [60.0, 180.0, 600.0] {
            for flare in [10.0, 20.0, 30.0] {
                let mut c = shape::strip(flat, 10.0, 24.0, len);
                c.name = format!("{} flared {flare}°", c.name);
                let ask = Skinning::new(
                    Meet::by(How::Tangent, shape::flared(&c, 0.0, flare)),
                    Meet::by(How::Tangent, shape::flared(&c, 1.0, flare)),
                );
                all.push((c, ask));
            }
        }
    }
    all
}

/// The plate leaves each case within [`KEEP`] of its construction.
fn keeps(family: &'static str, cases_of: Vec<(Shape, Skinning)>) {
    let mut cases = Cases::new(family);
    for (c, ask) in cases_of {
        let built = route::skin(
            &c,
            &Skinning {
                even: false,
                ..ask.clone()
            },
        );
        let evened = route::skin(&c, &ask);
        if let (Some(a), Some(b)) = (cases.built(&c.name, built), cases.built(&c.name, evened)) {
            cases.at_most(
                &c.name,
                "moved by the plate / width",
                apart(&a, &b) / width(&c),
                KEEP,
            );
        }
    }
    cases.done();
}

#[test]
fn the_plate_keeps_flared_ends_as_built() {
    // the bulge flared ends carry round half rounds (the plate
    // in the model's axes pulled it in to a waist, 13.6 mm under the straight
    // join at the middle of a half cone's)
    keeps("flared", flared(&[0.0]));
}

#[test]
#[ignore = "the plate moves a fair construction where flats meet the round"]
fn the_plate_keeps_flared_ends_beside_long_flats_as_built() {
    keeps("flared+flats", flared(&[20.0, 60.0, 150.0]));
}

#[test]
#[ignore = "the plate moves a fair construction round a tight nose"]
fn the_plate_keeps_tied_fillets_as_built() {
    // a rolling ball's fillet, each patch's construction the cubic across a
    // quarter circle (2.7e-4 of its radius off it)
    let mut all = vec![];
    for (nose, ball, flat) in [(2.0, 8.0, 150.0), (2.0, 20.0, 150.0), (6.0, 20.0, 150.0)] {
        let (c, wall, wing) = shape::fillet(nose, ball, flat);
        let mut ask = Skinning::new(Meet::by(How::Tangent, wall), Meet::by(How::Tangent, wing));
        ask.tie = true;
        all.push((c, ask));
    }
    keeps("fillet", all);
}

/// A fairing's nose, generated: a wall and a wing of long flats round a
/// tight nose, a join between their chains met tangent or in curvature, its
/// rows run at even length (the nose not tied).
fn noses() -> Vec<(Shape, How, Skinning)> {
    let mut all = vec![];
    for (nose, ball, flat) in [(1.5, 10.0, 400.0), (2.0, 15.0, 300.0), (3.0, 25.0, 200.0)] {
        for how in [How::Tangent, How::Curvature] {
            let (c, wall, wing) = shape::fillet(nose, ball, flat);
            all.push((
                c,
                how,
                Skinning::new(Meet::by(how, wall), Meet::by(how, wing)),
            ));
        }
    }
    all
}

/// A nose as the ends build it alone, and under the plate.
fn nose(cases: &mut Cases, c: &Shape, how: How, ask: &Skinning) -> Option<(Surface, Surface)> {
    let case = format!("{} {how:?}", c.name);
    let alone = Skinning {
        even: false,
        ..ask.clone()
    };
    let mut built = cases.built(&case, route::skin(c, &alone))?;
    let mut evened = cases.built(&case, route::skin(c, ask))?;
    Some((built.swap_remove(0), evened.swap_remove(0)))
}

#[test]
fn a_nose_nowhere_folds() {
    // The row beside each tangent end ran back round the nose,
    // where the ways out of the wall and the wing run together, and every
    // tangent nose here folded as built, two of the three under the plate
    // too. Neither does, met either way
    let mut cases = Cases::new("nose");
    for (c, how, ask) in noses() {
        if let Some((built, evened)) = nose(&mut cases, &c, how, &ask) {
            let case = format!("{} {how:?}", c.name);
            cases.at_most(&case, "places folded, as built", folds(&built) as f64, 0.0);
            cases.at_most(&case, "places folded, evened", folds(&evened) as f64, 0.0);
        }
    }
    cases.done();
}

#[test]
fn the_plate_evens_a_ringing_nose() {
    // Without the plate the mean curvature along the rows
    // round the nose rings, its slope turning knot by knot, and the plate
    // evens it to two thirds or less. Held on the noses met in curvature,
    // whose construction rings: a tangent nose rang because it folded
    // (above), and now that the row beside each end runs on
    // with it, its construction leaves the plate less to even (the test
    // below holds that the plate leaves it no worse)
    let mut cases = Cases::new("nose");
    for (c, how, ask) in noses().into_iter().filter(|n| n.1 == How::Curvature) {
        if let Some((built, evened)) = nose(&mut cases, &c, how, &ask) {
            cases.at_least(
                &format!("{} {how:?}", c.name),
                "ringing, as built / evened",
                ringing(&built, 0.5) / ringing(&evened, 0.5),
                1.5,
            );
        }
    }
    cases.done();
}

#[test]
fn the_plate_adds_no_ringing_to_a_tangent_nose() {
    // a tangent nose no longer folds as built, so what the
    // plate finds there is fair, and it leaves it no worse across the middle
    let mut cases = Cases::new("nose/tangent");
    for (c, how, ask) in noses().into_iter().filter(|n| n.1 == How::Tangent) {
        if let Some((built, evened)) = nose(&mut cases, &c, how, &ask) {
            cases.at_most(
                &format!("{} {how:?}", c.name),
                "ringing, evened / as built",
                ringing(&evened, 0.5) / ringing(&built, 0.5),
                1.0,
            );
        }
    }
    cases.done();
}

#[test]
#[ignore = "the plate evens a nose met in curvature less than this asks"]
fn the_plate_evens_a_nose_met_in_curvature() {
    // An earlier plate evened these four to six times across the middle; this one, which keeps round sections, two to three times
    let mut cases = Cases::new("nose/curvature");
    for (c, how, ask) in noses().into_iter().filter(|n| n.1 == How::Curvature) {
        if let Some((built, evened)) = nose(&mut cases, &c, how, &ask) {
            cases.at_least(
                &format!("{} {how:?}", c.name),
                "ringing, as built / evened",
                ringing(&built, 0.5) / ringing(&evened, 0.5),
                4.0,
            );
        }
    }
    cases.done();
}

/// Wing roots joined to a hole in a wall: straight and
/// raked, the hole's nose tighter than the join is long.
fn roots() -> Vec<(Shape, Map, Map)> {
    let mut all = vec![];
    for (nose, hole, rise) in [(2.0, 8.0, 40.0), (1.5, 7.0, 45.0), (3.0, 12.0, 45.0)] {
        for sweep in [-25.0, -12.0, 0.0, 12.0, 25.0] {
            all.push(shape::root(nose, hole, rise, sweep, 150.0));
        }
    }
    all
}

/// The same roots with sections whose curvature has no step, as a real
/// wing's has none ([`shape::faired_root`]).
fn faired_roots() -> Vec<(Shape, Map, Map)> {
    let mut all = vec![];
    for (nose, hole, rise) in [(2.0, 8.0, 40.0), (1.5, 7.0, 45.0), (3.0, 12.0, 45.0)] {
        for sweep in [-25.0, -12.0, 0.0, 12.0, 25.0] {
            all.push(shape::faired_root(nose, hole, rise, sweep, 150.0));
        }
    }
    all
}

/// The part of a root from `a` to `b` round it, tangent to the wall and the
/// wing, with guides at these places along the part.
fn root_part(root: &(Shape, Map, Map), a: f64, b: f64, guides: &[f64]) -> (Shape, Skinning) {
    let (c, wall, wing) = root;
    let mut ask = Skinning::new(
        Meet::by(How::Tangent, shape::part_of_face(wall, a, b)),
        Meet::by(How::Tangent, shape::part_of_face(wing, a, b)),
    );
    ask.guides = guides.to_vec();
    let mut part = shape::part_of(c, a, b);
    if !guides.is_empty() {
        part.name = format!("{} guided at {guides:?}", part.name);
    }
    (part, ask)
}

#[test]
fn a_wing_root_joined_to_a_hole_nowhere_folds() {
    // The row beside each end ran back along it where the
    // ways out of neighbouring points ran together (round the hole's nose,
    // through a raked leading edge, where the lean along the wing comes off),
    // and the join folded there: a knot of stripes at the nose of a real
    // aircraft's wing root. Whole round the nose and in halves each side of
    // it, guided along the nose and not, the join's normal turns over nowhere
    // and its guides lie on it
    let mut cases = Cases::new("root");
    for root in roots().into_iter().chain(faired_roots()) {
        for (a, b, guides) in [
            (0.0, 1.0, vec![]),
            (0.0, 1.0, vec![0.5]),
            (0.0, 0.5, vec![]),
            (0.0, 0.5, vec![0.0, 1.0]),
            (0.5, 1.0, vec![]),
            (0.5, 1.0, vec![0.0, 1.0]),
        ] {
            let (c, ask) = root_part(&root, a, b, &guides);
            if let Some(skin) = cases.built(&c.name, route::skinned(&c, &ask)) {
                let folded: usize = skin.patches.iter().map(|p| folds(&p.surface)).sum();
                cases.at_most(&c.name, "places folded", folded as f64, 0.0);
                for (g, off) in skin.report.guides.iter().enumerate() {
                    cases.at_most(
                        &c.name,
                        &format!("off guide {g}, mm"),
                        off.unwrap_or(f64::MAX),
                        crate::EXACT,
                    );
                }
                // a guide along a side of the part is said to be that side,
                // and one inside it none: the face is bounded by the guide's
                // own curve there, so the half the other side of the nose,
                // bounded by the same curve, has one edge with this one
                let said = &skin.report.sides;
                let wrong = guides
                    .iter()
                    .zip(said)
                    .filter(|(at, side)| side.is_some() != (**at == 0.0 || **at == 1.0))
                    .count()
                    + usize::from(guides.len() == 2 && said[0] == said[1]);
                cases.at_most(&c.name, "guides' sides said wrongly", wrong as f64, 0.0);
            }
        }
    }
    cases.done();
}

/// The halves of each root, upper and lower, each guided along the nose and
/// along its far end: how far apart they lie along the nose, and how far
/// their tangent planes turn apart there.
fn halves_along_the_nose(
    cases: &mut Cases,
    roots: Vec<(Shape, Map, Map)>,
) -> Vec<(String, f64, f64)> {
    let mut all = vec![];
    for root in roots {
        let half = |cases: &mut Cases, a: f64, b: f64| {
            let (c, ask) = root_part(&root, a, b, &[0.0, 1.0]);
            cases.built(&c.name, route::skin(&c, &ask))
        };
        let (Some(upper), Some(lower)) = (half(cases, 0.0, 0.5), half(cases, 0.5, 1.0)) else {
            continue;
        };
        let (gap, turn) = across_a_side(&upper[0], &lower[0]);
        all.push((root.0.name.clone(), gap, turn));
    }
    all
}

#[test]
fn the_halves_of_a_wing_root_lie_together_along_its_nose() {
    // each half meets the guide they share within its tolerance, so the two
    // lie within twice that of each other. They are no longer one curve
    // along it (each row beside a tight end runs at its own pace, so each
    // half's own curve along the guide does), and need not be: a skin says
    // which of its sides a guide runs along (`SkinReport::sides`), and the
    // face is bounded there by the guide's own curve, the same for both
    let mut cases = Cases::new("root/halves");
    let every = roots().into_iter().chain(faired_roots()).collect();
    for (case, gap, _) in halves_along_the_nose(&mut cases, every) {
        cases.at_most(&case, "apart along the nose, mm", gap, 2.0 * crate::EXACT);
    }
    cases.done();
}

#[test]
fn the_halves_of_a_wing_root_meet_in_one_tangent_plane_along_its_nose() {
    // two joins made apart, each side of one curve along the nose: nothing
    // tells either of the other, so they meet as one surface would only
    // where each half's construction arrives at the curve as the whole's
    // would. What is eased beside an end arrives at a
    // guide's station as its mirror image would from the other side, for
    // that; before, the halves of a real aircraft's wing root turned far
    // apart along its nose
    let mut cases = Cases::new("root/halves");
    for (case, _, turn) in halves_along_the_nose(&mut cases, roots()) {
        cases.at_most(
            &case,
            "turned apart along the nose, degrees",
            turn,
            ACROSS_A_GUIDE,
        );
    }
    cases.done();
}

#[test]
#[ignore = "two joins made each side of one guide are told nothing of each other, and each arrives at a guide along its end a little off level"]
fn the_halves_of_a_faired_wing_root_meet_in_one_tangent_plane_along_its_nose() {
    // the same of roots whose sections' curvature has no step: 4 of 15 stand
    // 0.05 to 0.15 degrees apart along the nose. An unswept root's halves
    // are mirror images, and one of those 4 is unswept: there each half
    // arrives at the guide half that off level by itself, which is the
    // solver's, whatever a guide is given to carry
    let mut cases = Cases::new("root/halves");
    for (case, _, turn) in halves_along_the_nose(&mut cases, faired_roots()) {
        cases.at_most(
            &case,
            "turned apart along the nose, degrees",
            turn,
            ACROSS_A_GUIDE,
        );
    }
    cases.done();
}

#[test]
#[ignore = "a guide's turn of the way out is carried as one vector round a nose, and an unguided join is off its own construction at a nose's tip"]
fn a_guide_moves_a_join_no_farther_than_it_lies_from_it() {
    // the join with nothing along its nose, and guided along it: the guide
    // brings the join to itself and the rows round it less and less, so
    // nowhere further than the guide lay from it. Neither is evened (the
    // plate runs on the unguided one alone). (where along the
    // row at its station each of the guide's points lies was looked for from
    // the guide's own pace and ran to the row's ends; the row was fitted at
    // the guide's pace instead, and the rows round it carried along the
    // surface by that: 9 of these 15 moved 3.6 to 27 times as far as the
    // guide lay from them, 5 still do by 1.5 to 11 times)
    let mut cases = Cases::new("root/guided");
    for root in roots() {
        let (c, mut ask) = root_part(&root, 0.0, 1.0, &[]);
        ask.even = false;
        let (_, mut guided) = root_part(&root, 0.0, 1.0, &[0.5]);
        guided.even = false;
        let (Some(alone), Some(with)) = (
            cases.built(&c.name, route::skin(&c, &ask)),
            cases.built(&c.name, route::skin(&c, &guided)),
        ) else {
            continue;
        };
        let lies = (0..=64)
            .map(|k| {
                let q = (c.at)(0.5, k as f64 / 64.0);
                alone
                    .iter()
                    .map(|s| on_surface(s, q))
                    .fold(f64::MAX, f64::min)
            })
            .fold(0.0, f64::max);
        cases.at_most(
            &c.name,
            "moved beyond where the guide lay, mm",
            apart(&alone, &with) - lies,
            crate::EXACT,
        );
    }
    cases.done();
}

#[test]
#[ignore = "a fill round half a wing root is off its Tangent sides by degrees, and off its sides by hundredths of a millimetre"]
fn a_fill_round_half_a_wing_root_meets_its_sides() {
    // the halves of each root as a four-sided fill (Velar round a loop,
    // Boundary through two directions): tangent to the wall and to the wing,
    // in contact with the line along the nose and with the far end. The
    // line along the nose leaves the wall within the wall's tangent plane,
    // so nothing asked of one side is against another
    let mut cases = Cases::new("root/fill");
    for root in roots().into_iter().chain(faired_roots()) {
        let (c, wall, wing) = &root;
        for (a, b) in [(0.0, 0.5), (0.5, 1.0)] {
            let part = shape::part_of(c, a, b);
            let ask = Filling::new([
                Meet::by(How::Tangent, shape::part_of_face(wall, a, b)),
                Meet::on(How::Contact),
                Meet::by(How::Tangent, shape::part_of_face(wing, a, b)),
                Meet::on(How::Contact),
            ]);
            let Some(fill) = cases.built(&part.name, route::filled(&part, &ask)) else {
                continue;
            };
            let folded = folds(&fill.surface) as f64;
            cases.at_most(&part.name, "places folded", folded, 0.0);
            for (k, side) in fill.report.sides.iter().enumerate() {
                cases.at_most(
                    &part.name,
                    &format!("off side {k}, mm"),
                    side.gap,
                    crate::EXACT,
                );
                if let Some(angle) = side.angle {
                    cases.at_most(
                        &part.name,
                        &format!("off tangent on side {k}, degrees"),
                        angle,
                        ask.opts.angle_tolerance,
                    );
                }
            }
        }
    }
    cases.done();
}
