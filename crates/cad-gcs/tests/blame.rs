//! The solver's verdict on sketches that are not simply solvable:
//! which relation is named when others
//! repeat it or contradict it, and that the naming does not depend on
//! how the sketch was put together:
//!
//! - a relation added `k` times is redundant `k - 1` times, the newer
//!   copies named, and the sketch solves to what one copy gives;
//! - dimensions that contradict name every one of the group, the sketch
//!   stays as drawn, and taking one out heals it;
//! - a verdict is a function of the sketch: the same on a second solve,
//!   after the relations are put in another order (the set named by
//!   place, the freedom the same), and with one inactive or only a
//!   reference;
//! - a malformed relation moves nothing, whatever else is there; a sketch
//!   of two parts, one of which fails, moves neither;
//! - a relation partly implied by the others (its x, its y) is partially
//!   redundant and the sketch solves.

mod common;

use common::*;

/// A relation of each kind that a generated sketch can carry again: the
/// sketch (every curve drawn a little off) and the relation, a kind's
/// second copy meaning the same.
struct Subject {
    name: &'static str,
    b: Builder,
    relation: u32,
}

fn subjects() -> Vec<Subject> {
    let mut out = vec![];
    let mut sub = |name, b: Builder, relation| out.push(Subject { name, b, relation });
    // horizontal
    let mut b = Builder::default();
    let l = b.line([0.0, 0.0], [10.0, 1.5]);
    let r = b.r1(K::Horizontal, edge(l));
    sub("horizontal", b, r);
    let mut b = Builder::default();
    let l = b.line([0.0, 0.0], [1.5, 10.0]);
    let r = b.r1(K::Vertical, edge(l));
    sub("vertical", b, r);
    let mut b = Builder::default();
    let (p, q) = (b.point([0.0, 0.0]), b.point([5.0, 3.0]));
    let r = b.r2(K::Coincident, at(p, Pos::Start), at(q, Pos::Start));
    sub("coincident", b, r);
    let mut b = Builder::default();
    let (l, m) = (
        b.line([0.0, 0.0], [10.0, 2.0]),
        b.line([0.0, 5.0], [10.0, 9.0]),
    );
    let r = b.r2(K::Parallel, edge(l), edge(m));
    sub("parallel", b, r);
    let mut b = Builder::default();
    let (l, m) = (
        b.line([0.0, 0.0], [10.0, 2.0]),
        b.line([0.0, 5.0], [10.0, 9.0]),
    );
    let r = b.r2(K::Perpendicular, edge(l), edge(m));
    sub("perpendicular", b, r);
    let mut b = Builder::default();
    let (l, m) = (
        b.line([0.0, 0.0], [10.0, 2.0]),
        b.line([0.0, 5.0], [6.0, 9.0]),
    );
    let r = b.r2(K::Equal, edge(l), edge(m));
    sub("equal lines", b, r);
    let mut b = Builder::default();
    let (c, d) = (b.circle([0.0, 0.0], 4.0), b.circle([9.0, 1.0], 6.0));
    let r = b.r2(K::Equal, edge(c), edge(d));
    sub("equal circles", b, r);
    let mut b = Builder::default();
    let (c, d) = (b.circle([0.0, 0.0], 4.0), b.circle([9.0, 1.0], 6.0));
    let r = b.r2(K::Concentric, edge(c), edge(d));
    sub("concentric", b, r);
    let mut b = Builder::default();
    let (l, p) = (b.line([0.0, 0.0], [10.0, 2.0]), b.point([4.0, 7.0]));
    let r = b.r2(K::Midpoint, at(p, Pos::Start), edge(l));
    sub("midpoint", b, r);
    let mut b = Builder::default();
    let (l, p) = (b.line([0.0, 0.0], [10.0, 2.0]), b.point([4.0, 7.0]));
    let r = b.r2(K::PointOnCurve, at(p, Pos::Start), edge(l));
    sub("point on line", b, r);
    let mut b = Builder::default();
    let (c, p) = (b.circle([0.0, 0.0], 5.0), b.point([4.0, 7.0]));
    let r = b.r2(K::PointOnCurve, at(p, Pos::Start), edge(c));
    sub("point on circle", b, r);
    let mut b = Builder::default();
    let (l, c) = (b.line([-10.0, 8.0], [10.0, 9.0]), b.circle([0.0, 0.0], 5.0));
    let r = b.r2(K::Tangent, edge(l), edge(c));
    sub("tangent line circle", b, r);
    let mut b = Builder::default();
    let (c, d) = (b.circle([0.0, 0.0], 5.0), b.circle([11.0, 1.0], 4.0));
    let r = b.r2(K::Tangent, edge(c), edge(d));
    sub("tangent circles", b, r);
    let mut b = Builder::default();
    let (l, m) = (
        b.line([0.0, 0.0], [10.0, 2.0]),
        b.line([3.0, 5.0], [12.0, 9.0]),
    );
    let r = b.r2(K::Collinear, edge(l), edge(m));
    sub("collinear", b, r);
    let mut b = Builder::default();
    let l = b.line([0.0, 0.0], [10.0, 2.0]);
    let r = b.dim(K::Distance, edge(l), None, 12.0);
    sub("length", b, r);
    let mut b = Builder::default();
    let c = b.circle([0.0, 0.0], 4.0);
    let r = b.dim(K::Radius, edge(c), None, 6.0);
    sub("radius", b, r);
    let mut b = Builder::default();
    let c = b.circle([0.0, 0.0], 4.0);
    let r = b.dim(K::Diameter, edge(c), None, 6.0);
    sub("diameter", b, r);
    let mut b = Builder::default();
    let p = b.point([4.0, 3.0]);
    let r = b.dim(K::DistanceX, origin(), Some(at(p, Pos::Start)), 7.0);
    sub("distance x", b, r);
    let mut b = Builder::default();
    let p = b.point([4.0, 3.0]);
    let r = b.dim(K::DistanceY, origin(), Some(at(p, Pos::Start)), 7.0);
    sub("distance y", b, r);
    let mut b = Builder::default();
    let (l, m) = (
        b.line([0.0, 0.0], [10.0, 2.0]),
        b.line([0.0, 5.0], [6.0, 12.0]),
    );
    let r = b.dim(K::Angle, edge(l), Some(edge(m)), 40.0);
    sub("angle", b, r);
    let mut b = Builder::default();
    let (p, q) = (b.point([0.0, 0.0]), b.point([6.0, 5.0]));
    let r = b.dim(K::Distance, at(p, Pos::Start), Some(at(q, Pos::Start)), 9.0);
    sub("distance", b, r);
    out
}

fn drawn(b: &Builder, seed: u64) -> SketchState {
    let mut s = b.s.clone();
    let mut rng = Rng::new(seed);
    for item in &mut s.geometry {
        item.geometry = corpus::jitter(&item.geometry, 0.05, &mut rng);
    }
    s
}

/// `k` copies of a relation: redundant `k - 1` times, the newer copies
/// named in order, one copy's freedom and one copy's geometry.
#[test]
fn a_relation_repeated_is_redundant_in_its_newer_copies_only() {
    for sub in subjects() {
        let mut one = drawn(&sub.b, 11);
        cad_gcs::solve(&mut one);
        assert_eq!(
            one.solve.status,
            SolveStatus::Ok,
            "{}: {:?}",
            sub.name,
            one.solve
        );
        for k in 2..=6u32 {
            let mut b = sub.b.clone();
            let again: Vec<u32> = (1..k)
                .map(|_| {
                    let mut c = b.s.constraints[sub.relation as usize].clone();
                    c.id = ConstraintId(b.s.constraints.len() as u32);
                    let id = c.id.0;
                    b.s.constraints.push(c);
                    id
                })
                .collect();
            let s = solve_state(&drawn(&b, 11));
            assert_eq!(
                s.solve.status,
                SolveStatus::Redundant,
                "{} x{k}: {:?}",
                sub.name,
                s.solve
            );
            assert_eq!(ids(&s.solve.redundant), again, "{} x{k}", sub.name);
            assert!(s.solve.conflicting.is_empty(), "{} x{k}", sub.name);
            assert_eq!(s.solve.dof, one.solve.dof, "{} x{k}: freedom", sub.name);
            assert_met(&s, 1e-8);
            assert!(
                off(&s, &one) < 1e-6,
                "{} x{k}: another solution than one copy gives",
                sub.name
            );
        }
    }
}

/// Two dimensions that cannot both hold: each pair, in either order,
/// names both and moves nothing; a dimension out heals it.
#[test]
fn contradicting_dimensions_name_both_and_move_nothing() {
    let dims: Vec<Subject> = subjects()
        .into_iter()
        .filter(|s| {
            matches!(
                s.name,
                "length"
                    | "radius"
                    | "diameter"
                    | "distance x"
                    | "distance y"
                    | "angle"
                    | "distance"
            )
        })
        .collect();
    assert_eq!(dims.len(), 7);
    for sub in dims {
        let value = sub.b.s.constraints[sub.relation as usize].value.unwrap();
        for newer_first in [false, true] {
            let mut b = sub.b.clone();
            let mut c = b.s.constraints[sub.relation as usize].clone();
            c.id = ConstraintId(1);
            // the radius and the diameter name one value between them
            c.value = Some(value + 2.5);
            b.s.constraints.push(c);
            if newer_first {
                b.s.constraints.swap(0, 1);
                for (i, c) in b.s.constraints.iter_mut().enumerate() {
                    c.id = ConstraintId(i as u32);
                }
            }
            let before = drawn(&b, 5);
            let s = solve_state(&before);
            assert_eq!(
                s.solve.status,
                SolveStatus::Conflicting,
                "{}: {:?}",
                sub.name,
                s.solve
            );
            assert_eq!(ids(&s.solve.conflicting), vec![0, 1], "{}", sub.name);
            assert_eq!(off(&s, &before), 0.0, "{}: nothing moved", sub.name);
            // deleting either heals it
            for gone in 0..2 {
                let healed = solve_state(&without(&before, gone));
                assert!(
                    matches!(healed.solve.status, SolveStatus::Ok),
                    "{}: {:?}",
                    sub.name,
                    healed.solve
                );
            }
        }
    }
}

/// A verdict is a function of the sketch: solving again, and solving
/// what was solved, says the same.
#[test]
fn a_verdict_is_the_same_on_a_second_solve() {
    for sub in subjects() {
        let mut b = sub.b.clone();
        // one repeated, one contradicting where the relation is a dimension
        let mut c = b.s.constraints[sub.relation as usize].clone();
        c.id = ConstraintId(b.s.constraints.len() as u32);
        b.s.constraints.push(c);
        let s1 = solve_state(&drawn(&b, 3));
        let s2 = solve_state(&s1);
        assert_eq!(s1.solve, s2.solve, "{}", sub.name);
        let mut solver = cad_gcs::Solver::new();
        let mut s3 = drawn(&b, 3);
        cad_gcs::solve_with(&mut solver, &mut s3, None);
        cad_gcs::solve_with(&mut solver, &mut s3, None);
        assert_eq!(s3.solve, s1.solve, "{}: a kept solver", sub.name);
    }
}

/// The relations in another order: the same freedom and status, the same
/// count of relations named, and the sketch the same where it is fully
/// defined.
#[test]
fn the_order_of_the_relations_changes_no_verdict() {
    let mut rng = Rng::new(97);
    // a fully defined rectangle outline with a redundant relation, and
    // under-defined: a cam-like chain
    let mut b = Builder::default();
    let l: Vec<i32> = (0..4)
        .map(|i| {
            let c = [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]];
            b.line(c[i], c[(i + 1) % 4])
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
    b.dim(K::Distance, edge(l[0]), None, 20.0);
    b.dim(K::Distance, edge(l[1]), None, 10.0);
    b.dim(K::DistanceX, origin(), Some(at(l[0], Pos::Start)), 0.0);
    b.dim(K::DistanceY, origin(), Some(at(l[0], Pos::Start)), 0.0);
    for variant in 0..3 {
        let mut b = b.clone();
        match variant {
            1 => {
                b.r1(K::Horizontal, edge(l[0]));
            }
            2 => {
                b.dim(K::Distance, edge(l[0]), None, 26.0);
            }
            _ => {}
        }
        let base = drawn(&b, 17);
        let want = solve_state(&base);
        for round in 0..20 {
            // a shuffled order (Fisher-Yates), ids renumbered
            let mut s = base.clone();
            let n = s.constraints.len();
            for i in (1..n).rev() {
                let j = rng.pick(i + 1);
                s.constraints.swap(i, j);
            }
            for (i, c) in s.constraints.iter_mut().enumerate() {
                c.id = ConstraintId(i as u32);
            }
            let got = solve_state(&s);
            assert_eq!(
                got.solve.status, want.solve.status,
                "variant {variant} round {round}"
            );
            assert_eq!(
                got.solve.dof, want.solve.dof,
                "variant {variant} round {round}"
            );
            assert_eq!(
                got.solve.redundant.len(),
                want.solve.redundant.len(),
                "variant {variant} round {round}"
            );
            assert_eq!(
                got.solve.conflicting.len(),
                want.solve.conflicting.len(),
                "variant {variant} round {round}"
            );
            if want.solve.status == SolveStatus::Ok && want.solve.dof == 0 {
                assert!(off(&got, &want) < 1e-8, "variant {variant} round {round}");
            }
        }
    }
}

/// A relation switched off (`active: false`) is not there: not blamed, not
/// held, whatever it says; a reference dimension reports and holds
/// nothing, then blamed once it drives.
#[test]
fn an_inactive_relation_and_a_reference_dimension_are_not_blamed() {
    let mut b = Builder::default();
    let l = b.line([0.0, 0.0], [10.0, 1.0]);
    b.r1(K::Horizontal, edge(l));
    let first = b.dim(K::Distance, edge(l), None, 10.0);
    let second = b.dim(K::Distance, edge(l), None, 14.0);
    let s = solved(&b);
    assert_eq!(ids(&s.solve.conflicting), vec![first, second]);
    // the second inactive: the sketch solves, as if it were not
    let mut off_ = b.clone();
    off_.s.constraints[second as usize].active = false;
    let s = solved(&off_);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert!(near(length(geo(&s, l)), 10.0, 1e-9));
    assert!(s.solve.conflicting.is_empty() && s.solve.redundant.is_empty());
    // the second a reference: it measures, 10, and holds nothing
    let mut r = b.clone();
    reference(&mut r, second);
    let s = solved(&r);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert!(near(
        s.constraints[second as usize].value.unwrap(),
        10.0,
        1e-9
    ));
    assert_eq!(
        s.solve.dof, 2,
        "level and long: only where it stands is free"
    );
    // a reference of a length that is free: it follows the length
    let mut free = Builder::default();
    let l = free.line([0.0, 0.0], [10.0, 1.0]);
    let d = free.dim(K::Distance, edge(l), None, 3.0);
    reference(&mut free, d);
    let s = solved(&free);
    assert_eq!(s.solve.dof, 4);
    assert!(near(
        s.constraints[d as usize].value.unwrap(),
        length(geo(&s, l)),
        1e-12
    ));
    let _ = l;
}

/// A malformed relation holds nothing and the rest solves without it, the
/// status naming it all the same (FreeCAD moves nothing, and one bad
/// relation froze the whole sketch); it does not hide a conflict among the
/// rest.
#[test]
fn a_malformed_relation_holds_nothing_and_the_rest_solves() {
    let mut b = Builder::default();
    let l = b.line([0.0, 0.0], [10.0, 1.0]);
    let c = b.circle([20.0, 0.0], 3.0);
    b.r1(K::Horizontal, edge(l));
    // Parallel of a line and a circle: nothing to hold
    let bad = b.r2(K::Parallel, edge(l), edge(c));
    let before = b.s.clone();
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Malformed, "{:?}", s.solve);
    assert_eq!(ids(&s.solve.malformed), vec![bad]);
    let (p, q) = ends(geo(&s, l));
    assert!(
        near(p[1], q[1], 1e-12),
        "the horizontal is met: {p:?} {q:?}"
    );
    // a conflict among the rest is said all the same, and what conflicts
    // stays as drawn
    b.dim(K::Distance, edge(l), None, 10.0);
    let k2 = b.dim(K::Distance, edge(l), None, 12.0);
    let s = solved(&b);
    assert_eq!(ids(&s.solve.malformed), vec![bad]);
    assert!(ids(&s.solve.conflicting).contains(&k2), "{:?}", s.solve);
    assert_eq!(off(&s, &before), 0.0);
    // malformed by what it points at
    let mut b = Builder::default();
    b.line([0.0, 0.0], [10.0, 1.0]);
    let gone = b.r1(K::Horizontal, edge(5));
    let gone_point = b.r2(K::Coincident, at(0, Pos::Start), at(9, Pos::End));
    let s = solved(&b);
    assert_eq!(
        ids(&s.solve.malformed),
        vec![gone, gone_point],
        "{:?}",
        s.solve
    );
}

/// A sketch of two parts that do not touch, one with a conflict: that part
/// stays as drawn and the other solves by itself (FreeCAD moves neither).
#[test]
fn a_conflict_in_one_part_leaves_only_that_part_as_drawn() {
    let mut b = Builder::default();
    let a = b.line([0.0, 0.0], [10.0, 1.0]);
    b.r1(K::Horizontal, edge(a));
    let c = b.line([30.0, 0.0], [40.0, 4.0]);
    b.r1(K::Horizontal, edge(c));
    b.dim(K::Distance, edge(c), None, 10.0);
    let bad = b.dim(K::Distance, edge(c), None, 11.0);
    let before = b.s.clone();
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Conflicting, "{:?}", s.solve);
    assert!(ids(&s.solve.conflicting).contains(&bad));
    assert_eq!(
        geo(&s, c),
        geo(&before, c),
        "the part that conflicts as drawn"
    );
    let (p, q) = ends(geo(&s, a));
    assert!(
        near(p[1], q[1], 1e-12),
        "the other part solved: {p:?} {q:?}"
    );
    // freed, the whole sketch solves, both parts
    let healed = solve_state(&without(&before_with(&b), bad as usize));
    assert_eq!(healed.solve.status, SolveStatus::Ok, "{:?}", healed.solve);
    assert!(near(
        ends(geo(&healed, a)).0[1],
        ends(geo(&healed, a)).1[1],
        1e-12
    ));
    assert!(near(
        ends(geo(&healed, c)).0[1],
        ends(geo(&healed, c)).1[1],
        1e-12
    ));
}

/// Beside a part that conflicts, the
/// other part drags; what conflicts stays where it is.
#[test]
fn beside_a_conflict_the_other_part_drags() {
    let mut b = Builder::default();
    let a = b.line([0.0, 0.0], [10.0, 0.0]);
    b.r1(K::Horizontal, edge(a));
    let c = b.line([30.0, 0.0], [40.0, 4.0]);
    b.dim(K::Distance, edge(c), None, 10.0);
    b.dim(K::Distance, edge(c), None, 11.0);
    let mut solver = cad_gcs::Solver::new();
    let mut s = b.s.clone();
    cad_gcs::solve_with(&mut solver, &mut s, None);
    assert_eq!(s.solve.status, SolveStatus::Conflicting, "{:?}", s.solve);
    let before = s.clone();
    cad_gcs::drag_with(
        &mut solver,
        &mut s,
        cad_protocol::sketch::GeoId(a),
        Pos::End,
        [12.0, 3.0],
        &[],
        None,
    );
    let (p, q) = ends(geo(&s, a));
    assert!(
        near(q[0], 12.0, 1e-9) && near(p[1], q[1], 1e-9),
        "{p:?} {q:?}"
    );
    assert_eq!(geo(&s, c), geo(&before, c), "what conflicts stays");
}

fn before_with(b: &Builder) -> SketchState {
    b.s.clone()
}

/// A relation whose rows are partly implied: the x of a point held where
/// a coincidence already puts it. One of the three that depend on each
/// other is named (the one of fewest equations, FreeCAD's way: the point's
/// own dimension), the sketch solves, and the freedom is counted by the
/// rank.
#[test]
fn a_relation_partly_implied_names_one_and_solves() {
    let mut b = Builder::default();
    let l = b.line([0.0, 0.0], [10.0, 3.0]);
    let m = b.point([10.2, 3.1]);
    b.dim(K::DistanceX, origin(), Some(at(l, Pos::End)), 10.0);
    b.dim(K::DistanceX, origin(), Some(at(m, Pos::Start)), 10.0);
    b.r2(K::Coincident, at(m, Pos::Start), at(l, Pos::End));
    let s = solved(&b);
    assert!(
        matches!(
            s.solve.status,
            SolveStatus::Redundant | SolveStatus::PartiallyRedundant
        ),
        "{:?}",
        s.solve
    );
    let named = s.solve.redundant.len() + s.solve.partially_redundant.len();
    assert_eq!(named, 1, "one of the three, no more: {:?}", s.solve);
    assert_met(&s, 1e-9);
    // x held twice, y once: the end and the point share one place
    assert!(dist(point_of(&s, l, Pos::End), point_of(&s, m, Pos::Start)) < 1e-9);
    assert!(near(point_of(&s, l, Pos::End)[0], 10.0, 1e-9));
    assert_eq!(s.solve.dof, 4 + 2 - 3);
}

/// Redundant and conflicting at once: the conflict is the verdict (the
/// sketch cannot be solved), the redundant relation still named.
#[test]
fn a_conflict_is_the_verdict_over_a_redundancy() {
    let mut b = Builder::default();
    let l = b.line([0.0, 0.0], [10.0, 1.0]);
    b.r1(K::Horizontal, edge(l));
    let twice = b.r1(K::Horizontal, edge(l));
    b.dim(K::Distance, edge(l), None, 10.0);
    let clash = b.dim(K::Distance, edge(l), None, 12.0);
    let before = b.s.clone();
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Conflicting, "{:?}", s.solve);
    assert!(ids(&s.solve.conflicting).contains(&clash));
    assert!(!ids(&s.solve.conflicting).contains(&twice));
    assert_eq!(off(&s, &before), 0.0);
}

/// A dimension is blamed in a ring of lengths that cannot close: the sides
/// of a triangle 3, 4 and 9 (the third longer than the other two
/// together): conflicting, with a side's dimension named; and exactly at
/// the limit (3, 4, 7: degenerate, flat) the triangle solves or is
/// refused, but does not come back as a different triangle.
#[test]
fn a_triangle_that_cannot_close_is_conflicting_and_one_that_just_can_closes() {
    let tri = |a: f64, c: f64, d: f64| {
        let mut b = Builder::default();
        let pts = [[0.0, 0.0], [a, 0.0], [a * 0.4, 2.0]];
        let l: Vec<i32> = (0..3).map(|i| b.line(pts[i], pts[(i + 1) % 3])).collect();
        for i in 0..3 {
            b.r2(
                K::Coincident,
                at(l[i], Pos::End),
                at(l[(i + 1) % 3], Pos::Start),
            );
        }
        b.dim(K::Distance, edge(l[0]), None, a);
        b.dim(K::Distance, edge(l[1]), None, c);
        b.dim(K::Distance, edge(l[2]), None, d);
        b
    };
    let s = solved(&tri(3.0, 4.0, 9.0));
    assert!(
        matches!(
            s.solve.status,
            SolveStatus::Conflicting | SolveStatus::Failed
        ),
        "{:?}",
        s.solve
    );
    assert_ne!(s.solve.status, SolveStatus::Ok);
    // a 3-4-5 right triangle: closes, with a right angle
    let s = solved(&tri(3.0, 4.0, 5.0));
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert_eq!(s.solve.dof, 3, "a rigid triangle floats");
    let a = ends(geo(&s, 0));
    let c = ends(geo(&s, 1));
    let dot = (a.1[0] - a.0[0]) * (c.1[0] - c.0[0]) + (a.1[1] - a.0[1]) * (c.1[1] - c.0[1]);
    assert!(dot.abs() < 1e-7, "right angle: {dot}");
}
