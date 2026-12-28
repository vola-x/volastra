//! What breaks a solver: geometry of no
//! length, no radius, no size; sketches far from the origin and very
//! small or very large; lines a hair from parallel; angles a turn and more
//! round; dimensions of zero and below; input that is not a number.
//! The verdict wanted is the sensible one (met, or said not to be) and
//! never a panic, a hang, a NaN written back, or "solved" with a relation
//! unmet.

mod common;

use common::*;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// Every number of the state's geometry is finite.
fn finite(s: &SketchState) -> bool {
    s.geometry.iter().all(|g| match &g.geometry {
        Geometry::Point { at } => at.iter().all(|x| x.is_finite()),
        Geometry::Line { start, end } => start.iter().chain(end).all(|x| x.is_finite()),
        Geometry::Circle { center, radius } => {
            center.iter().all(|x| x.is_finite()) && radius.is_finite()
        }
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            center.iter().all(|x| x.is_finite())
                && [radius, start_angle, end_angle]
                    .iter()
                    .all(|x| x.is_finite())
        }
        _ => true,
    })
}

#[test]
fn an_empty_sketch_and_a_lone_point_are_solved() {
    let s = solve_state(&SketchState::default());
    assert_eq!(s.solve.status, SolveStatus::Ok);
    assert_eq!(s.solve.dof, 0);
    let mut b = Builder::default();
    let p = b.point([3.0, 4.0]);
    let s = solved(&b);
    assert_eq!((s.solve.status, s.solve.dof), (SolveStatus::Ok, 2));
    b.r2(K::Coincident, at(p, Pos::Start), origin());
    let s = solved(&b);
    assert_eq!((s.solve.status, s.solve.dof), (SolveStatus::Ok, 0));
    assert!(dist(point_of(&s, p, Pos::Start), [0.0, 0.0]) < 1e-12);
}

/// A datum that is not a number, or a curve with one that a relation
/// holds, is not solved, and nothing panics; a good curve apart from it
/// solves all the same.
#[test]
fn a_datum_or_a_held_curve_that_is_not_a_number_is_not_solved() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        // a dimension that is not a number
        let mut b = Builder::default();
        let l = b.line([0.0, 0.0], [10.0, 1.0]);
        b.dim(K::Distance, edge(l), None, bad);
        let s = std::panic::catch_unwind(|| solve_state(&b.s)).expect("a panic");
        assert_ne!(s.solve.status, SolveStatus::Ok, "{bad}: {:?}", s.solve);
        assert!(finite(&s), "{bad}");
        // a line that is not one, dimensioned: held where it is
        let mut b = Builder::default();
        let good = b.line([0.0, 0.0], [10.0, 1.0]);
        b.r1(K::Horizontal, edge(good));
        let l = b.line([bad, 0.0], [5.0, 5.0]);
        b.dim(K::Distance, edge(l), None, 6.0);
        let before = b.s.clone();
        let s = std::panic::catch_unwind(|| solve_state(&b.s)).expect("a panic");
        assert_ne!(s.solve.status, SolveStatus::Ok, "{bad}: {:?}", s.solve);
        let (p, q) = ends(geo(&s, good));
        assert!(
            (p[1] - q[1]).abs() < 1e-9 && off_good(&s, &before, good).is_finite(),
            "{bad}: the good curve solves: {p:?} {q:?}"
        );
    }
}

fn off_good(a: &SketchState, b: &SketchState, i: i32) -> f64 {
    corpus::curve_distance(geo(a, i), geo(b, i)).unwrap_or(f64::INFINITY)
}

/// A solved sketch carries no number that is not one: a curve with a NaN
/// that nothing holds is refused, whatever else is held.
#[test]
fn a_number_that_is_not_one_is_never_written_back_in_a_solved_sketch() {
    for bad in [f64::NAN, f64::INFINITY] {
        // a line's start under a relation that holds only its end
        let mut b = Builder::default();
        let l = b.line([bad, 0.0], [5.0, 5.0]);
        b.r2(K::Coincident, at(l, Pos::End), origin());
        // an arc's angles under a Radius
        let a = b.arc([0.0, 0.0], 3.0, bad, 1.0);
        b.dim(K::Radius, edge(a), None, 4.0);
        let s = solved(&b);
        assert!(
            finite(&s) || s.solve.status != SolveStatus::Ok,
            "{bad}: {:?} with {:?} and {:?}",
            s.solve.status,
            geo(&s, l),
            geo(&s, a)
        );
    }
}

/// Relations on a line of no length: there is no direction to hold, so
/// the others of the relation move, and nothing comes back as NaN.
#[test]
fn relations_on_a_line_of_no_length_solve_to_finite_geometry() {
    let kinds = [
        K::Horizontal,
        K::Vertical,
        K::Parallel,
        K::Perpendicular,
        K::Equal,
        K::Collinear,
        K::Midpoint,
        K::Tangent,
        K::PointOnCurve,
    ];
    for kind in kinds {
        let mut b = Builder::default();
        let a = b.line([5.0, 5.0], [5.0, 5.0]);
        let c = b.line([0.0, 0.0], [12.0, 3.0]);
        let d = b.circle([20.0, 20.0], 4.0);
        let p = b.point([7.0, 9.0]);
        match kind {
            K::Horizontal | K::Vertical => {
                b.r1(kind, edge(a));
            }
            K::Midpoint => {
                b.r2(kind, at(p, Pos::Start), edge(a));
            }
            K::Tangent => {
                b.r2(kind, edge(a), edge(d));
            }
            K::PointOnCurve => {
                b.r2(kind, at(p, Pos::Start), edge(a));
            }
            _ => {
                b.r2(kind, edge(a), edge(c));
            }
        }
        let s = std::panic::catch_unwind(|| solve_state(&b.s)).expect("a panic");
        assert!(finite(&s), "{kind:?}: {s:?}");
        if matches!(
            s.solve.status,
            SolveStatus::Ok | SolveStatus::Redundant | SolveStatus::PartiallyRedundant
        ) {
            assert_met(&s, 1e-7);
        }
    }
}

/// A circle of no radius given a radius grows.
#[test]
fn a_circle_with_no_radius_grows() {
    for r in [5.0, 1e-3, 1e3] {
        let mut b = Builder::default();
        let c = b.circle([2.0, 3.0], 0.0);
        b.dim(K::Radius, edge(c), None, r);
        let s = solved(&b);
        assert_eq!(s.solve.status, SolveStatus::Ok, "{r}: {:?}", s.solve);
        assert!(near(radius(geo(&s, c)), r, 1e-9 * r.max(1.0)), "{r}");
    }
}

/// A line whose ends coincide, or two points on one place, given a length
/// or a distance (they grow from nothing; there is no direction to grow
/// along, so any will do).
#[test]
fn a_line_with_no_length_and_two_points_on_one_place_can_be_given_a_size() {
    for len in [5.0, 1e-3, 1e3] {
        let mut b = Builder::default();
        let l = b.line([2.0, 3.0], [2.0, 3.0]);
        b.dim(K::Distance, edge(l), None, len);
        let s = solved(&b);
        assert_eq!(s.solve.status, SolveStatus::Ok, "{len}: {:?}", s.solve);
        assert!(near(length(geo(&s, l)), len, 1e-9 * len.max(1.0)), "{len}");
        let mut b = Builder::default();
        let p = b.point([1.0, 1.0]);
        let q = b.point([1.0, 1.0]);
        b.dim(K::Distance, at(p, Pos::Start), Some(at(q, Pos::Start)), len);
        let s = solved(&b);
        assert_eq!(s.solve.status, SolveStatus::Ok, "{len}: {:?}", s.solve);
        assert!(near(
            dist(point_of(&s, p, Pos::Start), point_of(&s, q, Pos::Start)),
            len,
            1e-9 * len.max(1.0)
        ));
    }
}

/// A rectangle fully defined at every scale and every distance from the
/// origin the model can be at: met to a relative nine places.
#[test]
fn a_rectangle_is_solved_at_every_scale_and_far_from_the_origin() {
    for (scale, far) in [
        (1e-4, 0.0),
        (1e-2, 0.0),
        (1.0, 0.0),
        (1e3, 0.0),
        (1e6, 0.0),
        (1.0, 1e3),
        (1.0, 1e5),
        (1e-2, 1e4),
        (10.0, 1e6),
    ] {
        let (w, h) = (3.0 * scale, 2.0 * scale);
        let c = [
            [far, far],
            [far + w, far],
            [far + w, far + h],
            [far, far + h],
        ];
        let mut b = Builder::default();
        // drawn a tenth of the size off
        let l: Vec<i32> = (0..4)
            .map(|i| {
                let j = (i + 1) % 4;
                let k = 0.1 * scale;
                b.line(
                    [
                        c[i][0] + k * (i as f64 - 1.5),
                        c[i][1] - k * (i as f64 - 1.0),
                    ],
                    [
                        c[j][0] - k * (j as f64 - 1.0),
                        c[j][1] + k * (j as f64 - 1.5),
                    ],
                )
            })
            .collect();
        for i in 0..4 {
            b.r2(
                K::Coincident,
                at(l[i], Pos::End),
                at(l[(i + 1) % 4], Pos::Start),
            );
        }
        b.r1(K::Horizontal, edge(l[0]));
        b.r1(K::Horizontal, edge(l[2]));
        b.r1(K::Vertical, edge(l[1]));
        b.r1(K::Vertical, edge(l[3]));
        b.dim(K::Distance, edge(l[0]), None, w);
        b.dim(K::Distance, edge(l[1]), None, h);
        b.dim(K::DistanceX, origin(), Some(at(l[0], Pos::Start)), far);
        b.dim(K::DistanceY, origin(), Some(at(l[0], Pos::Start)), far);
        let s = solved(&b);
        let tag = format!("scale {scale}, far {far}");
        assert_eq!(
            (s.solve.status, s.solve.dof),
            (SolveStatus::Ok, 0),
            "{tag}: {:?}",
            s.solve
        );
        // exact to the number's own spacing there, and to nine places of
        // the size where the size is the larger
        let tol = (1e-9 * scale).max(8.0 * far.abs().max(1.0) * f64::EPSILON);
        assert!(
            near(length(geo(&s, l[0])), w, tol),
            "{tag}: width {}",
            length(geo(&s, l[0]))
        );
        assert!(
            near(length(geo(&s, l[1])), h, tol),
            "{tag}: height {}",
            length(geo(&s, l[1]))
        );
        assert!(
            dist(point_of(&s, l[0], Pos::Start), [far, far]) < tol,
            "{tag}"
        );
        assert!(
            dist(point_of(&s, l[2], Pos::Start), [far + w, far + h]) < 4.0 * tol,
            "{tag}"
        );
    }
}

/// Two lines a hair from parallel (and from collinear), made parallel and
/// collinear: the relation met, and the lines not collapsed.
#[test]
fn lines_a_hair_from_parallel_are_made_parallel_and_collinear() {
    for eps in [1e-3, 1e-6, 1e-9, 1e-12, 0.0] {
        for kind in [K::Parallel, K::Collinear] {
            let mut b = Builder::default();
            let a = b.line([0.0, 0.0], [10.0, 0.0]);
            let off = if kind == K::Collinear { 1e-4 } else { 4.0 };
            let c = b.line([2.0, off], [12.0, off + 10.0 * eps]);
            b.r2(kind, edge(a), edge(c));
            let s = solved(&b);
            let tag = format!("{kind:?} eps {eps}");
            assert!(
                matches!(s.solve.status, SolveStatus::Ok | SolveStatus::Redundant),
                "{tag}: {:?}",
                s.solve
            );
            assert_met(&s, 1e-8);
            assert!(
                length(geo(&s, a)) > 5.0 && length(geo(&s, c)) > 5.0,
                "{tag}: collapsed"
            );
        }
    }
}

/// Lines a hair from parallel, made perpendicular, and a hair from
/// perpendicular, made parallel: solved with the relation met and the
/// lines their lengths, or not solved; never solved with the relation
/// unmet because both lines were shrunk.
#[test]
fn lines_a_hair_from_the_other_way_are_turned_not_shrunk() {
    for eps in [1e-3, 1e-6, 1e-9, 0.0] {
        for (kind, from_perp) in [(K::Perpendicular, false), (K::Parallel, true)] {
            let mut b = Builder::default();
            let a = b.line([0.0, 0.0], [10.0, 0.0]);
            let c = if from_perp {
                b.line([2.0, 4.0], [2.0 + 10.0 * eps, 14.0])
            } else {
                b.line([2.0, 4.0], [12.0, 4.0 + 10.0 * eps])
            };
            b.r2(kind, edge(a), edge(c));
            let before = b.s.clone();
            let s = solved(&b);
            let tag = format!("{kind:?} eps {eps}");
            if matches!(s.solve.status, SolveStatus::Ok | SolveStatus::Redundant) {
                let (u, v) = (heading(geo(&s, a)), heading(geo(&s, c)));
                let wanted = if kind == K::Perpendicular { 1.0 } else { 0.0 };
                assert!(
                    (((u - v).sin()).abs() - wanted).abs() < 1e-8,
                    "{tag}: not met"
                );
                assert!(
                    length(geo(&s, a)) > 9.0 && length(geo(&s, c)) > 9.0,
                    "{tag}: shrunk to {} and {}",
                    length(geo(&s, a)),
                    length(geo(&s, c))
                );
            } else {
                assert_eq!(off(&s, &before), 0.0, "{tag}: refused, but moved");
            }
        }
    }
}

/// The measure of an angle between two lines, as the relation reads it:
/// degrees from the first's direction to the second's, in (-180, 180].
fn between(s: &SketchState, a: i32, b: i32) -> f64 {
    let d = (heading(geo(s, b)) - heading(geo(s, a))).to_degrees();
    ((d + 180.0).rem_euclid(360.0)) - 180.0
}

/// An angle datum anywhere on the circle and past it, from any start: the
/// lines turn to it by the way the datum says, and by a whole turn more
/// or less read the same.
#[test]
fn an_angle_between_lines_reaches_any_value_a_turn_and_more_round() {
    for datum in [
        0.0, 1.0, 45.0, 90.0, 135.0, 179.0, 180.0, -179.0, -90.0, 270.0, 359.0, 360.0, 450.0,
        -450.0, 720.0,
    ] {
        let mut b = Builder::default();
        let a = b.line([0.0, 0.0], [10.0, 0.0]);
        let c = b.line([0.0, 5.0], [7.0, 9.0]);
        b.r1(K::Fix, edge(a));
        b.dim(K::Angle, edge(a), Some(edge(c)), datum);
        let s = solved(&b);
        assert!(
            matches!(s.solve.status, SolveStatus::Ok | SolveStatus::Redundant),
            "angle {datum}: {:?}",
            s.solve
        );
        assert_met(&s, 1e-8);
        let want = ((datum + 180.0).rem_euclid(360.0)) - 180.0;
        let got = between(&s, a, c);
        // a whole turn more or less is the same angle (180 and -180 are one)
        let d = ((got - want + 180.0).rem_euclid(360.0) - 180.0).abs();
        assert!(d < 1e-6, "angle {datum}: read {got}, wanted {want}");
        assert!(length(geo(&s, c)) > 6.0, "angle {datum}: collapsed");
    }
}

/// Lines already at the angle, or exactly opposite, or on top of each
/// other: held at it where they are, turned where they are not, nothing
/// moved that need not.
#[test]
fn an_angle_already_met_moves_nothing_and_one_exactly_opposite_turns_the_half() {
    let mut b = Builder::default();
    let a = b.line([0.0, 0.0], [10.0, 0.0]);
    let c = b.line([0.0, 0.0], [0.0, 7.0]);
    b.dim(K::Angle, edge(a), Some(edge(c)), 90.0);
    let before = b.s.clone();
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok);
    assert!(off(&s, &before) < 1e-12, "already 90 degrees");
    // directions antiparallel, the datum 0: one of them turns the half
    let mut b = Builder::default();
    let a = b.line([0.0, 0.0], [10.0, 0.0]);
    let c = b.line([20.0, 3.0], [12.0, 3.0]);
    b.r1(K::Fix, edge(a));
    b.dim(K::Angle, edge(a), Some(edge(c)), 0.0);
    let s = solved(&b);
    assert!(matches!(s.solve.status, SolveStatus::Ok), "{:?}", s.solve);
    assert!(between(&s, a, c).abs() < 1e-6);
    assert!(near(length(geo(&s, c)), 8.0, 1e-6) || length(geo(&s, c)) > 4.0);
    // on top of each other, Parallel: nothing to do
    let mut b = Builder::default();
    let a = b.line([0.0, 0.0], [10.0, 0.0]);
    let c = b.line([0.0, 0.0], [10.0, 0.0]);
    b.r2(K::Parallel, edge(a), edge(c));
    let before = b.s.clone();
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok);
    assert_eq!(off(&s, &before), 0.0);
}

/// A distance of nothing puts two points on one place.
#[test]
fn a_distance_of_nothing_joins_two_points() {
    let mut b = Builder::default();
    let p = b.point([1.0, 2.0]);
    let q = b.point([4.0, 6.0]);
    b.dim(K::Distance, at(p, Pos::Start), Some(at(q, Pos::Start)), 0.0);
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert!(dist(point_of(&s, p, Pos::Start), point_of(&s, q, Pos::Start)) < 1e-6);
    // a negative line length is read as a length
    let mut b = Builder::default();
    let l = b.line([0.0, 0.0], [10.0, 0.0]);
    b.dim(K::Distance, edge(l), None, -6.0);
    let s = std::panic::catch_unwind(|| solve_state(&b.s)).expect("a panic");
    assert!(finite(&s));
    if s.solve.status == SolveStatus::Ok {
        assert!(
            near(length(geo(&s, l)), 6.0, 1e-9),
            "{}",
            length(geo(&s, l))
        );
    }
}

/// A radius of 0 or below is refused, not turned into a circle of no size.
#[test]
fn a_radius_of_nothing_or_less_is_refused_and_the_circle_left_as_drawn() {
    for v in [0.0, -1.0, -1e-9] {
        for kind in [K::Radius, K::Diameter] {
            let mut b = Builder::default();
            let c = b.circle([0.0, 0.0], 5.0);
            b.dim(kind, edge(c), None, v);
            let before = b.s.clone();
            let s = std::panic::catch_unwind(|| solve_state(&b.s)).expect("a panic");
            let tag = format!("{kind:?} {v}");
            assert!(finite(&s), "{tag}");
            if matches!(s.solve.status, SolveStatus::Ok | SolveStatus::Redundant) {
                assert!(
                    radius(geo(&s, c)) > 0.0,
                    "{tag}: a circle of radius {}",
                    radius(geo(&s, c))
                );
            } else {
                assert_eq!(off(&s, &before), 0.0, "{tag}: moved while refusing");
            }
        }
    }
}

/// A relation of a point with itself, a curve with itself: nothing to
/// hold, said as something, never a panic, nothing moved.
#[test]
fn a_relation_of_a_curve_with_itself_holds_nothing_and_breaks_nothing() {
    let mut b = Builder::default();
    let l = b.line([0.0, 0.0], [10.0, 2.0]);
    let c = b.circle([4.0, 4.0], 3.0);
    let rels = [
        (K::Coincident, at(l, Pos::Start), at(l, Pos::Start)),
        (K::Parallel, edge(l), edge(l)),
        (K::Equal, edge(l), edge(l)),
        (K::Concentric, edge(c), edge(c)),
        (K::Tangent, edge(c), edge(c)),
        (K::Collinear, edge(l), edge(l)),
        (K::PointOnCurve, at(l, Pos::Start), edge(l)),
        (K::Midpoint, at(l, Pos::Mid), edge(l)),
        (K::Perpendicular, edge(l), edge(l)),
    ];
    for (kind, x, y) in rels {
        let mut t = b.clone();
        t.r2(kind, x, y);
        let before = t.s.clone();
        let s = std::panic::catch_unwind(|| solve_state(&t.s)).expect("a panic");
        assert!(finite(&s), "{kind:?}");
        if s.solve.status != SolveStatus::Ok {
            // refused: where it was
            if !matches!(
                s.solve.status,
                SolveStatus::Redundant | SolveStatus::PartiallyRedundant
            ) {
                assert_eq!(
                    off(&s, &before),
                    0.0,
                    "{kind:?}: moved while refusing: {:?}",
                    s.solve
                );
            }
        }
    }
}

/// Arcs given by angles a turn or several out: the same arc, held and
/// solved as one; the solved sketch is the same whatever turns the numbers
/// carry.
#[test]
fn an_arc_with_angles_past_a_turn_is_the_same_arc() {
    let mut want: Option<SketchState> = None;
    for shift in [0.0, TAU, -TAU, 3.0 * TAU, -5.0 * TAU] {
        let mut b = Builder::default();
        let arc = b.arc([5.0, 5.0], 4.0, 0.5 + shift, 2.0 + shift);
        let l = b.line([9.0, 5.1], [20.0, 9.0]);
        b.r2(K::Coincident, at(arc, Pos::Start), at(l, Pos::Start));
        b.dim(K::Radius, edge(arc), None, 4.0);
        // the sweep held: 1.5 radians, in degrees
        b.dim(K::Angle, edge(arc), None, 1.5f64.to_degrees());
        let s = solved(&b);
        assert!(
            matches!(s.solve.status, SolveStatus::Ok),
            "shift {shift}: {:?}",
            s.solve
        );
        assert_met(&s, 1e-8);
        let (a0, a1) = arc_ends(geo(&s, arc));
        assert!(
            dist(a0, point_of(&s, l, Pos::Start)) < 1e-8,
            "shift {shift}"
        );
        let Geometry::Arc {
            start_angle,
            end_angle,
            ..
        } = *geo(&s, arc)
        else {
            panic!()
        };
        let sweep = (end_angle - start_angle).rem_euclid(TAU);
        assert!(near(sweep, 1.5, 1e-6), "shift {shift}: sweep {sweep}");
        match &want {
            None => want = Some(s),
            Some(w) => {
                let (w0, w1) = arc_ends(geo(w, arc));
                assert!(
                    dist(a0, w0) < 1e-8 && dist(a1, w1) < 1e-8,
                    "shift {shift}: another arc"
                );
                assert!(dist(point_of(&s, l, Pos::End), point_of(w, l, Pos::End)) < 1e-8);
            }
        }
    }
    let _ = (PI, FRAC_PI_2);
}

/// A thousand copies of one relation: redundant 999 times, fast, one
/// copy's geometry.
#[test]
fn a_thousand_copies_of_a_relation_are_redundant_and_cost_little() {
    let mut b = Builder::default();
    let l = b.line([0.0, 0.0], [10.0, 1.0]);
    b.r1(K::Horizontal, edge(l));
    for _ in 0..999 {
        b.r1(K::Horizontal, edge(l));
    }
    let t0 = std::time::Instant::now();
    let s = solved(&b);
    let took = t0.elapsed();
    assert_eq!(
        s.solve.status,
        SolveStatus::Redundant,
        "{:?}",
        s.solve.status
    );
    assert_eq!(s.solve.redundant.len(), 999);
    assert_eq!(s.solve.dof, 3);
    assert!(took.as_millis() < 500, "{took:?}");
    assert!(near(ends(geo(&s, l)).0[1], ends(geo(&s, l)).1[1], 1e-12));
}

/// Relations that all hold at a point where the curves have no direction
/// (three lines through one point, one of them of no length) are
/// redundant or fine, not a conflict.
#[test]
fn lines_meeting_at_one_point_hold_without_a_conflict() {
    let mut b = Builder::default();
    let ls: Vec<i32> = (0..3)
        .map(|i| {
            let a = i as f64 * 2.0;
            b.line([0.0, 0.0], [10.0 * a.cos(), 10.0 * a.sin()])
        })
        .collect();
    b.r2(K::Coincident, at(ls[0], Pos::Start), at(ls[1], Pos::Start));
    b.r2(K::Coincident, at(ls[1], Pos::Start), at(ls[2], Pos::Start));
    b.r2(K::Coincident, at(ls[2], Pos::Start), at(ls[0], Pos::Start));
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Redundant, "{:?}", s.solve);
    assert_eq!(
        s.solve.redundant.len(),
        1,
        "the third repeats the first two"
    );
    assert_met(&s, 1e-9);
}

/// Two points made symmetric about a line leave the line its length
/// (the axis is not the one to give way): met without shrinking it, or not
/// solved. The corpus's matrix/Symmetric-point-Start-line-End-line-None
/// (its generic curves, exactly: rounded, they did not show it).
#[test]
fn symmetry_about_a_line_does_not_shrink_the_line() {
    let mut b = Builder::default();
    let p = b.point([3.0, 2.0]);
    let (t1, t2) = (1.0f64, 1.23f64);
    let l = b.line(
        [40.0, 40.0],
        [40.0 + 9.0 * t1.cos() + 3.0, 40.0 + 9.0 * t1.sin() + 1.0],
    );
    let axis = b.line([80.0, 0.0], [83.0 + 9.0 * t2.cos(), 1.0 + 9.0 * t2.sin()]);
    b.rel(
        K::Symmetric,
        at(p, Pos::Start),
        Some(at(l, Pos::End)),
        Some(edge(axis)),
        None,
    );
    let before = b.s.clone();
    let s = solved(&b);
    if matches!(s.solve.status, SolveStatus::Ok | SolveStatus::Redundant) {
        assert!(
            length(geo(&s, axis)) > 0.9 * length(geo(&before, axis)),
            "the axis is {}",
            length(geo(&s, axis))
        );
        let again = solve_state(&s);
        assert!(
            matches!(again.solve.status, SolveStatus::Ok),
            "{:?}",
            again.solve
        );
    } else {
        assert_eq!(off(&s, &before), 0.0);
    }
}
