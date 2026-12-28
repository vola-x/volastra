//! The solver on the slice's rectangle and on what breaks sketches:
//! conflicts, redundancy, malformed relations, freedom, perturbed starts,
//! and every relation's gradient against finite differences.

use cad_gcs::solve;
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind, GeoId, GeoRef, Geometry, GeometryItem, PointPos,
    SketchState, SolveStatus,
};
use proptest::prelude::*;

fn at(geo: i32, pos: PointPos) -> GeoRef {
    GeoRef {
        geo: GeoId(geo),
        pos,
    }
}

fn edge(geo: i32) -> GeoRef {
    at(geo, PointPos::None)
}

fn relation(
    id: u32,
    kind: ConstraintKind,
    first: GeoRef,
    second: Option<GeoRef>,
    value: Option<f64>,
) -> Constraint {
    Constraint {
        id: ConstraintId(id),
        kind,
        first,
        second,
        third: None,
        value,
        name: None,
        driving: true,
        active: true,
        label: None,
        expression: None,
    }
}

fn line(id: i32, a: [f64; 2], b: [f64; 2]) -> GeometryItem {
    GeometryItem {
        id: GeoId(id),
        geometry: Geometry::Line { start: a, end: b },
        construction: false,
    }
}

/// The slice's rectangle as a user draws it (corners a little off), with
/// coincident, horizontal and vertical relations, a width and a height,
/// and, when `anchored`, its first corner on the origin.
fn rectangle(w: f64, h: f64, anchored: bool) -> SketchState {
    let c = [[0.3, -0.2], [19.6, 0.4], [20.2, 10.3], [-0.1, 9.7]];
    let geometry = (0..4)
        .map(|i| line(i as i32, c[i], c[(i + 1) % 4]))
        .collect();
    let mut constraints = vec![];
    for i in 0..4 {
        constraints.push(relation(
            i as u32,
            ConstraintKind::Coincident,
            at(i, PointPos::End),
            Some(at((i + 1) % 4, PointPos::Start)),
            None,
        ));
    }
    let mut id = 4;
    let mut add = |c: &mut Vec<Constraint>, kind, first, second, value| {
        c.push(relation(id, kind, first, second, value));
        id += 1;
    };
    add(
        &mut constraints,
        ConstraintKind::Horizontal,
        edge(0),
        None,
        None,
    );
    add(
        &mut constraints,
        ConstraintKind::Horizontal,
        edge(2),
        None,
        None,
    );
    add(
        &mut constraints,
        ConstraintKind::Vertical,
        edge(1),
        None,
        None,
    );
    add(
        &mut constraints,
        ConstraintKind::Vertical,
        edge(3),
        None,
        None,
    );
    add(
        &mut constraints,
        ConstraintKind::Distance,
        edge(0),
        None,
        Some(w),
    );
    add(
        &mut constraints,
        ConstraintKind::Distance,
        edge(1),
        None,
        Some(h),
    );
    if anchored {
        add(
            &mut constraints,
            ConstraintKind::Coincident,
            at(0, PointPos::Start),
            Some(at(-1, PointPos::Start)),
            None,
        );
    }
    SketchState {
        geometry,
        constraints,
        ..Default::default()
    }
}

fn ends(s: &SketchState, i: usize) -> ([f64; 2], [f64; 2]) {
    match s.geometry[i].geometry {
        Geometry::Line { start, end } => (start, end),
        _ => panic!("a line"),
    }
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
}

#[test]
fn the_slices_rectangle_solves_fully_defined() {
    let mut s = rectangle(20.0, 10.0, true);
    solve(&mut s);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert_eq!(s.solve.dof, 0);
    assert!(s.solve.free.is_empty(), "{:?}", s.solve.free);
    let corners = [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]];
    for i in 0..4 {
        let (a, b) = ends(&s, i);
        assert!(
            near(a, corners[i]) && near(b, corners[(i + 1) % 4]),
            "{i}: {a:?} {b:?}"
        );
    }
    // its width changed: the far side moves, the anchored corner stays
    s.constraints[8].value = Some(30.0);
    solve(&mut s);
    assert_eq!(s.solve.status, SolveStatus::Ok);
    let (a, b) = ends(&s, 0);
    assert!(near(a, [0.0, 0.0]) && near(b, [30.0, 0.0]), "{a:?} {b:?}");
    let (_, top) = ends(&s, 1);
    assert!(near(top, [30.0, 10.0]));
}

#[test]
fn unanchored_it_has_two_degrees_of_freedom_and_says_what_is_free() {
    let mut s = rectangle(20.0, 10.0, false);
    solve(&mut s);
    assert_eq!(s.solve.status, SolveStatus::Ok);
    assert_eq!(s.solve.dof, 2, "it can slide anywhere");
    // every corner can move: each line's both ends are free
    let geos: std::collections::BTreeSet<i32> = s.solve.free.iter().map(|g| g.geo.0).collect();
    assert_eq!(geos.len(), 4, "{:?}", s.solve.free);
    // and it is a 20 by 10 rectangle wherever it went
    let (a, b) = ends(&s, 0);
    assert!(((b[0] - a[0]) - 20.0).abs() < 1e-9 && (b[1] - a[1]).abs() < 1e-9);
    let (c, d) = ends(&s, 1);
    assert!(((d[1] - c[1]) - 10.0).abs() < 1e-9 && (d[0] - c[0]).abs() < 1e-9);
}

/// Minimum-norm steps: what nothing holds moves as little as it can. A
/// free line made two longer grows one at each end, the least change.
#[test]
fn what_nothing_holds_moves_as_little_as_it_can() {
    let mut s = SketchState {
        geometry: vec![line(0, [0.0, 0.0], [10.0, 0.0])],
        constraints: vec![relation(
            0,
            ConstraintKind::Distance,
            edge(0),
            None,
            Some(12.0),
        )],
        ..Default::default()
    };
    solve(&mut s);
    assert_eq!(s.solve.status, SolveStatus::Ok);
    let (a, b) = ends(&s, 0);
    assert!(near(a, [-1.0, 0.0]) && near(b, [11.0, 0.0]), "{a:?} {b:?}");
    assert_eq!(s.solve.dof, 3);
}

#[test]
fn a_contradicting_dimension_conflicts_and_nothing_moves() {
    let mut s = rectangle(20.0, 10.0, true);
    solve(&mut s);
    let before = s.geometry.clone();
    s.constraints.push(relation(
        20,
        ConstraintKind::Distance,
        edge(2),
        None,
        Some(25.0),
    ));
    solve(&mut s);
    assert_eq!(s.solve.status, SolveStatus::Conflicting, "{:?}", s.solve);
    assert!(s.solve.conflicting.contains(&ConstraintId(20)));
    assert!(
        s.solve.conflicting.contains(&ConstraintId(8)),
        "the width it contradicts is blamed with it: {:?}",
        s.solve.conflicting
    );
    assert_eq!(s.geometry, before, "a conflicting sketch stays as it was");
}

#[test]
fn a_relation_that_repeats_others_is_redundant_and_the_sketch_still_solves() {
    let mut s = rectangle(20.0, 10.0, true);
    s.constraints.push(relation(
        20,
        ConstraintKind::Parallel,
        edge(0),
        Some(edge(2)),
        None,
    ));
    solve(&mut s);
    assert_eq!(s.solve.status, SolveStatus::Redundant, "{:?}", s.solve);
    assert_eq!(
        s.solve.redundant,
        vec![ConstraintId(20)],
        "the later one is blamed"
    );
    assert_eq!(s.solve.dof, 0);
    let (_, b) = ends(&s, 0);
    assert!(near(b, [20.0, 0.0]), "solved all the same");
}

#[test]
fn a_relation_on_geometry_that_is_not_there_is_malformed() {
    let mut s = rectangle(20.0, 10.0, true);
    s.constraints.push(relation(
        20,
        ConstraintKind::Horizontal,
        edge(9),
        None,
        None,
    ));
    let before = s.geometry.clone();
    solve(&mut s);
    assert_eq!(s.solve.status, SolveStatus::Malformed);
    assert_eq!(s.solve.malformed, vec![ConstraintId(20)]);
    // it holds nothing: the rest solves
    let _ = before;
    let (a, b) = ends(&s, 0);
    assert!(near(a, [0.0, 0.0]) && near(b, [20.0, 0.0]), "{a:?} {b:?}");
}

#[test]
fn a_reference_dimension_measures_and_holds_nothing() {
    let mut s = rectangle(20.0, 10.0, true);
    let mut diagonal = relation(
        20,
        ConstraintKind::Distance,
        at(0, PointPos::Start),
        Some(at(1, PointPos::End)),
        Some(1.0),
    );
    diagonal.driving = false;
    s.constraints.push(diagonal);
    solve(&mut s);
    assert_eq!(s.solve.status, SolveStatus::Ok);
    assert_eq!(s.solve.dof, 0, "it took no freedom");
    let v = s.constraints[11].value.unwrap();
    assert!((v - 500f64.sqrt()).abs() < 1e-9, "{v}");
}

#[test]
fn a_degenerate_rectangle_of_no_height_still_solves_or_says_why() {
    // the height dimension at zero collapses the rectangle onto a line:
    // horizontal and vertical lines meeting with no length. It must not
    // hang or report success with relations unmet.
    let mut s = rectangle(20.0, 0.0, true);
    solve(&mut s);
    match s.solve.status {
        SolveStatus::Ok | SolveStatus::Redundant | SolveStatus::PartiallyRedundant => {
            let (a, b) = ends(&s, 1);
            assert!((b[1] - a[1]).abs() < 1e-8);
        }
        SolveStatus::Conflicting | SolveStatus::Failed => {}
        other => panic!("{other:?}"),
    }
}

/// Every relation's exact gradient is the slope finite differences find,
/// at points away from any singularity.
#[test]
fn every_relations_gradient_is_exact() {
    use ConstraintKind::*;
    let geometry = vec![
        line(0, [0.3, -0.2], [19.6, 0.4]),
        line(1, [21.0, 1.0], [20.2, 10.3]),
        GeometryItem {
            id: GeoId(2),
            geometry: Geometry::Circle {
                center: [5.0, 4.0],
                radius: 2.5,
            },
            construction: false,
        },
        GeometryItem {
            id: GeoId(3),
            geometry: Geometry::Arc {
                center: [12.0, 6.0],
                radius: 3.0,
                start_angle: 0.3,
                end_angle: 2.1,
            },
            construction: false,
        },
        GeometryItem {
            id: GeoId(4),
            geometry: Geometry::Point { at: [7.5, -3.0] },
            construction: false,
        },
    ];
    let cases = vec![
        relation(
            0,
            Coincident,
            at(0, PointPos::End),
            Some(at(1, PointPos::Start)),
            None,
        ),
        relation(1, Horizontal, edge(0), None, None),
        relation(2, Vertical, edge(1), None, None),
        relation(3, Parallel, edge(0), Some(edge(1)), None),
        relation(4, Perpendicular, edge(0), Some(edge(1)), None),
        relation(5, Collinear, edge(0), Some(edge(1)), None),
        relation(6, Midpoint, at(4, PointPos::Start), Some(edge(0)), None),
        relation(7, Tangent, edge(0), Some(edge(2)), None),
        relation(8, Tangent, edge(2), Some(edge(3)), None),
        relation(9, Concentric, edge(2), Some(edge(3)), None),
        relation(10, Equal, edge(0), Some(edge(1)), None),
        relation(11, Equal, edge(2), Some(edge(3)), None),
        relation(
            12,
            PointOnCurve,
            at(4, PointPos::Start),
            Some(edge(0)),
            None,
        ),
        relation(
            13,
            PointOnCurve,
            at(4, PointPos::Start),
            Some(edge(3)),
            None,
        ),
        relation(14, Distance, edge(0), None, Some(20.0)),
        relation(
            15,
            Distance,
            at(4, PointPos::Start),
            Some(edge(1)),
            Some(3.0),
        ),
        relation(
            16,
            Distance,
            at(4, PointPos::Start),
            Some(edge(2)),
            Some(1.0),
        ),
        relation(
            17,
            Distance,
            at(0, PointPos::Start),
            Some(at(3, PointPos::End)),
            Some(4.0),
        ),
        relation(
            18,
            DistanceX,
            at(0, PointPos::Start),
            Some(at(3, PointPos::Mid)),
            Some(4.0),
        ),
        relation(19, DistanceY, edge(1), None, Some(4.0)),
        relation(20, Angle, edge(0), Some(edge(1)), Some(80.0)),
        relation(21, Radius, edge(3), None, Some(2.0)),
        relation(22, Diameter, edge(2), None, Some(2.0)),
        relation(
            23,
            Tangent,
            at(0, PointPos::End),
            Some(at(3, PointPos::Start)),
            None,
        ),
    ];
    let mut symmetric = relation(
        24,
        Symmetric,
        at(0, PointPos::Start),
        Some(at(4, PointPos::Start)),
        None,
    );
    symmetric.third = Some(edge(1));
    let mut cases = cases;
    cases.push(symmetric);
    for c in cases {
        let s = SketchState {
            geometry: geometry.clone(),
            constraints: vec![c.clone()],
            ..Default::default()
        };
        let worst = cad_gcs::testing::gradient_error(&s, 0);
        assert!(worst < 1e-6, "{:?}: gradient off by {worst}", c.kind);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    /// A fully defined rectangle drawn roughly (each point up to a fifth
    /// of its smaller side off) comes back to its solution. Further off it
    /// may fold into another one that meets every relation as well (lengths
    /// are unsigned): which is nearest the drawing, as planegcs does.
    #[test]
    fn a_fully_defined_rectangle_comes_back_from_a_rough_drawing(
        w in 0.01f64..2000.0, h in 0.01f64..2000.0,
        noise in proptest::collection::vec(-0.2f64..0.2, 16),
    ) {
        let noise: Vec<f64> = noise.iter().map(|n| n * w.min(h)).collect();
        let mut s = rectangle(w, h, true);
        for (i, item) in s.geometry.iter_mut().enumerate() {
            if let Geometry::Line { start, end } = &mut item.geometry {
                let corners = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
                *start = [corners[i][0] + noise[4 * i], corners[i][1] + noise[4 * i + 1]];
                let j = (i + 1) % 4;
                *end = [corners[j][0] + noise[4 * i + 2], corners[j][1] + noise[4 * i + 3]];
            }
        }
        solve(&mut s);
        prop_assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
        prop_assert_eq!(s.solve.dof, 0);
        let corners = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
        for i in 0..4 {
            let (a, b) = ends(&s, i);
            let tol = 1e-9 * (1.0 + w.max(h));
            prop_assert!((a[0] - corners[i][0]).abs() < tol && (a[1] - corners[i][1]).abs() < tol,
                "corner {}: {:?} want {:?}", i, a, corners[i]);
            let j = (i + 1) % 4;
            prop_assert!((b[0] - corners[j][0]).abs() < tol && (b[1] - corners[j][1]).abs() < tol);
        }
    }

    /// Solving what is solved moves nothing.
    #[test]
    fn solving_twice_moves_nothing(w in 1.0f64..500.0, h in 1.0f64..500.0) {
        let mut s = rectangle(w, h, false);
        solve(&mut s);
        let once = s.clone();
        solve(&mut s);
        prop_assert_eq!(&s.geometry, &once.geometry);
        prop_assert_eq!(s.solve.dof, 2);
    }
}
