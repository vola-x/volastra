//! A sketch pattern's copies held to their original: each
//! copy is the original moved along the step line, or turned about the
//! step arc's centre, as many steps as its place. The ties follow a
//! change to the original or to the step, add no freedom and nothing
//! redundant, and a change to the step moves the copies, never the
//! original.

use cad_gcs::solve;
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind, GeoId, GeoRef, Geometry, GeometryItem, Point2,
    PointPos, SketchState, SolveStatus,
};
use std::f64::consts::FRAC_PI_2;

fn at(geo: i32, pos: PointPos) -> GeoRef {
    GeoRef {
        geo: GeoId(geo),
        pos,
    }
}

fn edge(geo: i32) -> GeoRef {
    at(geo, PointPos::None)
}

/// Adds a relation as the next one.
fn push(s: &mut SketchState, kind: ConstraintKind, refs: &[GeoRef], value: Option<f64>) {
    s.constraints.push(Constraint {
        id: ConstraintId(s.constraints.len() as u32),
        kind,
        first: refs[0],
        second: refs.get(1).copied(),
        third: refs.get(2).copied(),
        value,
        name: None,
        driving: true,
        active: true,
        label: None,
        expression: None,
    });
}

fn item(id: i32, geometry: Geometry, construction: bool) -> GeometryItem {
    GeometryItem {
        id: GeoId(id),
        geometry,
        construction,
    }
}

fn line(a: Point2, b: Point2) -> Geometry {
    Geometry::Line { start: a, end: b }
}

fn ends(s: &SketchState, i: usize) -> (Point2, Point2) {
    match s.geometry[i].geometry {
        Geometry::Line { start, end } => (start, end),
        _ => panic!("a line"),
    }
}

fn circle(s: &SketchState, i: usize) -> (Point2, f64) {
    match s.geometry[i].geometry {
        Geometry::Circle { center, radius } => (center, radius),
        _ => panic!("a circle"),
    }
}

fn near(a: Point2, b: Point2) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

fn settled(s: &SketchState) {
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert!(s.solve.redundant.is_empty(), "{:?}", s.solve);
    assert!(s.solve.conflicting.is_empty(), "{:?}", s.solve);
}

/// A horizontal line 10 long, copied twice 20 up a step line from its
/// start, the step's length and direction dimensioned: only the
/// original's place is free; its length changed, the copies take it;
/// the spacing changed, the copies move and the original stays.
#[test]
fn copies_follow_their_original_along_the_step() {
    let mut s = SketchState {
        geometry: vec![
            item(0, line([0.0, 0.0], [10.0, 0.0]), false),
            item(1, line([0.0, 20.0], [10.0, 20.0]), false),
            item(2, line([0.0, 40.0], [10.0, 40.0]), false),
            item(3, line([0.0, 0.0], [0.0, 20.0]), true),
        ],
        ..Default::default()
    };
    push(&mut s, ConstraintKind::Horizontal, &[edge(0)], None);
    push(&mut s, ConstraintKind::Distance, &[edge(0)], Some(10.0));
    push(
        &mut s,
        ConstraintKind::Coincident,
        &[at(3, PointPos::Start), at(0, PointPos::Start)],
        None,
    );
    push(&mut s, ConstraintKind::Distance, &[edge(3)], Some(20.0));
    push(&mut s, ConstraintKind::Vertical, &[edge(3)], None);
    push(
        &mut s,
        ConstraintKind::Pattern,
        &[edge(0), edge(1), edge(3)],
        Some(1.0),
    );
    push(
        &mut s,
        ConstraintKind::Pattern,
        &[edge(0), edge(2), edge(3)],
        Some(2.0),
    );
    solve(&mut s);
    settled(&s);
    assert_eq!(s.solve.dof, 2, "the original's place alone is free");

    s.constraints[1].value = Some(14.0);
    solve(&mut s);
    settled(&s);
    let (a, b) = ends(&s, 0);
    for (copy, k) in [(1, 1.0), (2, 2.0)] {
        let (c, d) = ends(&s, copy);
        assert!(near(c, [a[0], a[1] + 20.0 * k]), "{c:?}");
        assert!(near(d, [b[0], b[1] + 20.0 * k]), "{d:?}");
    }

    s.constraints[3].value = Some(25.0);
    solve(&mut s);
    settled(&s);
    let (a2, b2) = ends(&s, 0);
    assert!(
        near(a2, a) && near(b2, b),
        "the original stays: {a2:?} {b2:?}"
    );
    let (c, _) = ends(&s, 2);
    assert!(near(c, [a[0], a[1] + 50.0]), "{c:?}");
}

/// A circle at (10, 0) copied a quarter turn and a half turn about the
/// origin, through a step arc from its centre, the arc's sweep
/// dimensioned: its radius changed, the copies take it; the sweep made
/// 60°, the copies turn to 60° and 120° and the original stays.
#[test]
fn copies_follow_their_original_round_the_step_arc() {
    let round = |c: Point2| Geometry::Circle {
        center: c,
        radius: 2.0,
    };
    let mut s = SketchState {
        geometry: vec![
            item(0, round([10.0, 0.0]), false),
            item(1, round([0.0, 10.0]), false),
            item(2, round([-10.0, 0.0]), false),
            item(
                3,
                Geometry::Arc {
                    center: [0.0, 0.0],
                    radius: 10.0,
                    start_angle: 0.0,
                    end_angle: FRAC_PI_2,
                },
                true,
            ),
        ],
        ..Default::default()
    };
    push(&mut s, ConstraintKind::Radius, &[edge(0)], Some(2.0));
    push(
        &mut s,
        ConstraintKind::Coincident,
        &[at(3, PointPos::Mid), at(GeoId::H_AXIS.0, PointPos::Start)],
        None,
    );
    push(
        &mut s,
        ConstraintKind::Coincident,
        &[at(3, PointPos::Start), at(0, PointPos::Mid)],
        None,
    );
    push(&mut s, ConstraintKind::Angle, &[edge(3)], Some(90.0));
    push(
        &mut s,
        ConstraintKind::Pattern,
        &[edge(0), edge(1), edge(3)],
        Some(1.0),
    );
    push(
        &mut s,
        ConstraintKind::Pattern,
        &[edge(0), edge(2), edge(3)],
        Some(2.0),
    );
    solve(&mut s);
    settled(&s);
    assert_eq!(s.solve.dof, 2, "the original's centre alone is free");

    s.constraints[0].value = Some(3.0);
    solve(&mut s);
    settled(&s);
    for copy in [1, 2] {
        assert!((circle(&s, copy).1 - 3.0).abs() < 1e-6);
    }

    let (o, _) = circle(&s, 0);
    s.constraints[3].value = Some(60.0);
    solve(&mut s);
    settled(&s);
    assert!(near(circle(&s, 0).0, o), "the original stays");
    let turned = |deg: f64| {
        let (sin, cos) = deg.to_radians().sin_cos();
        [o[0] * cos - o[1] * sin, o[0] * sin + o[1] * cos]
    };
    assert!(near(circle(&s, 1).0, turned(60.0)), "{:?}", circle(&s, 1));
    assert!(near(circle(&s, 2).0, turned(120.0)), "{:?}", circle(&s, 2));
}
