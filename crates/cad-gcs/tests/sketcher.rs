//! What the sketch tools ask of the solver, first held by the mock
//! kernel's own solver (`mock_solver.rs`) and kept here when the mock came
//! to solve with this one: a rectangle's relations
//! and its freedom, dimensions that move geometry and references that
//! measure, the relation named when one repeats or contradicts others,
//! drags (the dragged point on the pointer, only what it is tied to
//! following, fixed geometry held, a step keeping the last verdict),
//! B-splines by their poles and their control points, externals, and
//! distances to a rim.

use cad_gcs::{Solver, drag_with, solve, solve_with};
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind, GeoId, GeoRef, Geometry, GeometryItem, Point2,
    PointPos, SketchState, SolveStatus,
};

fn r(geo: i32, pos: PointPos) -> GeoRef {
    GeoRef {
        geo: GeoId(geo),
        pos,
    }
}

fn c(
    kind: ConstraintKind,
    first: GeoRef,
    second: Option<GeoRef>,
    value: Option<f64>,
) -> Constraint {
    Constraint {
        id: ConstraintId(0),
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

fn line(id: i32, a: Point2, b: Point2) -> GeometryItem {
    GeometryItem {
        id: GeoId(id),
        geometry: Geometry::Line { start: a, end: b },
        construction: false,
    }
}

/// Adds a relation as the next one and solves, as an edit does.
fn add(state: &mut SketchState, mut con: Constraint) {
    con.id = ConstraintId(state.constraints.len() as u32);
    state.constraints.push(con);
    solve(state);
}

fn renumber(s: &mut SketchState) {
    for (i, con) in s.constraints.iter_mut().enumerate() {
        con.id = ConstraintId(i as u32);
    }
}

/// A slightly skewed rectangle with the tool's relations: its corners
/// joined, its sides horizontal and vertical.
fn rectangle() -> SketchState {
    let pts = [[0.0, 0.0], [10.0, 0.3], [10.2, 5.0], [0.1, 5.1]];
    let mut s = SketchState::default();
    for i in 0..4 {
        s.geometry
            .push(line(i, pts[i as usize], pts[(i as usize + 1) % 4]));
    }
    for i in 0..4 {
        s.constraints.push(c(
            ConstraintKind::Coincident,
            r(i, PointPos::End),
            Some(r((i + 1) % 4, PointPos::Start)),
            None,
        ));
    }
    for (i, k) in [
        ConstraintKind::Horizontal,
        ConstraintKind::Vertical,
        ConstraintKind::Horizontal,
        ConstraintKind::Vertical,
    ]
    .into_iter()
    .enumerate()
    {
        s.constraints
            .push(c(k, r(i as i32, PointPos::None), None, None));
    }
    renumber(&mut s);
    solve(&mut s);
    s
}

fn ends(s: &SketchState, i: usize) -> (Point2, Point2) {
    match s.geometry[i].geometry {
        Geometry::Line { start, end } => (start, end),
        _ => panic!("a line"),
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn sub(a: Point2, b: Point2) -> Point2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn len(a: Point2) -> f64 {
    a[0].hypot(a[1])
}

fn dot(a: Point2, b: Point2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// Distances to an arc's or circle's rim hold as planegcs
/// holds them (a rim to a line, to another rim, a point to a rim), and
/// each, made a reference, measures what it held.
#[test]
fn distances_to_a_rim_hold() {
    let circle = |id, center, radius| GeometryItem {
        id: GeoId(id),
        geometry: Geometry::Circle { center, radius },
        construction: false,
    };
    let mut s = SketchState::default();
    s.geometry.push(line(0, [0.0, 0.0], [40.0, 0.0]));
    s.geometry.push(circle(1, [20.0, 15.0], 5.0));
    s.geometry.push(circle(2, [50.0, 15.0], 3.0));
    for con in [
        c(ConstraintKind::Fix, r(0, PointPos::None), None, None),
        c(
            ConstraintKind::Radius,
            r(1, PointPos::None),
            None,
            Some(5.0),
        ),
        c(
            ConstraintKind::Radius,
            r(2, PointPos::None),
            None,
            Some(3.0),
        ),
    ] {
        add(&mut s, con);
    }
    let rim = |s: &SketchState, i: usize| match s.geometry[i].geometry {
        Geometry::Circle { center, radius } => (center, radius),
        _ => panic!("a circle"),
    };
    add(
        &mut s,
        c(
            ConstraintKind::Distance,
            r(1, PointPos::None),
            Some(r(0, PointPos::None)),
            Some(6.0),
        ),
    );
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert!(near(rim(&s, 1).0[1], 11.0), "{:?}", rim(&s, 1));
    add(
        &mut s,
        c(
            ConstraintKind::Distance,
            r(1, PointPos::None),
            Some(r(2, PointPos::None)),
            Some(20.0),
        ),
    );
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    let gap = len(sub(rim(&s, 2).0, rim(&s, 1).0)) - 8.0;
    assert!(near(gap, 20.0), "{gap}");
    add(
        &mut s,
        c(
            ConstraintKind::Distance,
            r(0, PointPos::End),
            Some(r(2, PointPos::None)),
            Some(10.0),
        ),
    );
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert!(near(len(sub(rim(&s, 2).0, [40.0, 0.0])), 13.0));
    // each, a reference, reads what it held
    let held: Vec<f64> = s.constraints[3..]
        .iter()
        .map(|k| k.value.unwrap())
        .collect();
    for k in &mut s.constraints[3..] {
        k.driving = false;
        k.value = Some(1.0);
    }
    solve(&mut s);
    for (k, want) in s.constraints[3..].iter().zip(held) {
        assert!(near(k.value.unwrap(), want), "{k:?}: {want}");
    }
}

#[test]
fn a_rectangles_relations_leave_it_four_freedoms_every_corner_free() {
    let s = rectangle();
    assert_eq!(s.solve.status, SolveStatus::Ok);
    assert_eq!(s.solve.dof, 4);
    let (a, b) = ends(&s, 0);
    assert!(near(a[1], b[1]), "the bottom is horizontal: {a:?} {b:?}");
    let (a, b) = ends(&s, 1);
    assert!(near(a[0], b[0]), "the right side is vertical");
    assert!(near(ends(&s, 0).1[0], ends(&s, 1).0[0]), "the corners meet");
    assert_eq!(
        s.solve.free.len(),
        8,
        "each side's both ends free: {:?}",
        s.solve.free
    );
}

/// A drag step moves what the dragged point is tied to,
/// nothing else, and keeps the last solve's verdict (a step diagnoses
/// nothing, as FreeCAD's drag); the drag's end solves again.
#[test]
fn a_drag_step_moves_only_what_is_tied_to_it_and_keeps_the_verdict() {
    let mut s = rectangle();
    let first = s.geometry.len();
    let other = rectangle();
    for (k, mut item) in other.geometry.into_iter().enumerate() {
        item.id = GeoId((first + k) as i32);
        s.geometry.push(item);
    }
    for mut con in other.constraints {
        for g in [
            Some(&mut con.first),
            con.second.as_mut(),
            con.third.as_mut(),
        ]
        .into_iter()
        .flatten()
        {
            g.geo = GeoId(g.geo.0 + first as i32);
        }
        s.constraints.push(con);
    }
    renumber(&mut s);
    let mut solver = Solver::new();
    solve_with(&mut solver, &mut s, None);
    assert_eq!(s.solve.dof, 8);
    let before = s.clone();
    drag_with(
        &mut solver,
        &mut s,
        GeoId(1),
        PointPos::End,
        [14.0, 8.0],
        &[],
        None,
    );
    assert_eq!(s.solve, before.solve, "the verdict kept");
    let (a, b) = ends(&s, 1);
    assert!(
        near(b[0], 14.0) && near(b[1], 8.0),
        "the corner followed: {b:?}"
    );
    assert!(near(a[0], b[0]), "the side still vertical");
    for i in first..s.geometry.len() {
        assert_eq!(ends(&s, i), ends(&before, i), "the other rectangle held");
    }
    solve_with(&mut solver, &mut s, None);
    assert_eq!(s.solve.dof, 8, "the end counts again");
    assert!(near(ends(&s, 1).1[0], 14.0), "and moves nothing");
}

#[test]
fn dimensions_then_the_origin_fully_define_a_rectangle() {
    let mut s = rectangle();
    add(
        &mut s,
        c(
            ConstraintKind::Distance,
            r(0, PointPos::None),
            None,
            Some(40.0),
        ),
    );
    add(
        &mut s,
        c(
            ConstraintKind::Distance,
            r(1, PointPos::None),
            None,
            Some(25.0),
        ),
    );
    assert_eq!(s.solve.dof, 2);
    let (a, b) = ends(&s, 0);
    assert!(near(b[0] - a[0], 40.0), "the width: {a:?} {b:?}");
    add(
        &mut s,
        c(
            ConstraintKind::Coincident,
            r(0, PointPos::Start),
            Some(r(GeoId::H_AXIS.0, PointPos::Start)),
            None,
        ),
    );
    assert_eq!(s.solve.status, SolveStatus::Ok);
    assert_eq!(s.solve.dof, 0);
    assert!(s.solve.free.is_empty(), "{:?}", s.solve.free);
    assert!(near(ends(&s, 0).0[0], 0.0) && near(ends(&s, 0).0[1], 0.0));
    assert!(near(ends(&s, 2).0[0], 40.0) && near(ends(&s, 2).0[1], 25.0));
}

#[test]
fn a_second_horizontal_is_redundant_and_moves_nothing() {
    let mut s = rectangle();
    let before = s.geometry.clone();
    add(
        &mut s,
        c(ConstraintKind::Horizontal, r(0, PointPos::None), None, None),
    );
    assert_eq!(s.solve.status, SolveStatus::Redundant);
    assert_eq!(s.solve.redundant, vec![ConstraintId(8)]);
    assert_eq!(s.solve.dof, 4);
    assert_eq!(s.geometry, before);
}

/// Of relations that repeat each other, the one named is
/// the one of fewest equations, the newest of those; a relation with an
/// equation still its own is only partly redundant.
#[test]
fn the_relation_named_redundant_is_the_newest_of_fewest_equations() {
    let two = || {
        let mut s = SketchState::default();
        s.geometry.push(line(0, [0.0, 0.0], [10.0, 0.0]));
        s.geometry.push(line(1, [10.0, 0.0], [15.0, 1.0]));
        s
    };
    let collinear = || {
        c(
            ConstraintKind::Collinear,
            r(0, PointPos::None),
            Some(r(1, PointPos::None)),
            None,
        )
    };
    // a line's end on the other, then the two collinear: the end's
    let mut s = two();
    add(
        &mut s,
        c(
            ConstraintKind::PointOnCurve,
            r(1, PointPos::Start),
            Some(r(0, PointPos::None)),
            None,
        ),
    );
    add(&mut s, collinear());
    assert_eq!(s.solve.status, SolveStatus::Redundant, "{:?}", s.solve);
    assert_eq!(s.solve.redundant, vec![ConstraintId(0)]);
    // joined end to end, then collinear: partly the newest
    let mut s = two();
    add(
        &mut s,
        c(
            ConstraintKind::Coincident,
            r(1, PointPos::Start),
            Some(r(0, PointPos::End)),
            None,
        ),
    );
    add(&mut s, collinear());
    assert_eq!(
        s.solve.status,
        SolveStatus::PartiallyRedundant,
        "{:?}",
        s.solve
    );
    assert!(s.solve.redundant.is_empty(), "{:?}", s.solve.redundant);
    assert_eq!(s.solve.partially_redundant, vec![ConstraintId(1)]);
}

#[test]
fn contradicting_dimensions_conflict_nothing_moves_and_deleting_one_heals() {
    let mut s = rectangle();
    add(
        &mut s,
        c(
            ConstraintKind::Distance,
            r(0, PointPos::None),
            None,
            Some(40.0),
        ),
    );
    let before = s.geometry.clone();
    add(
        &mut s,
        c(
            ConstraintKind::Distance,
            r(2, PointPos::None),
            None,
            Some(30.0),
        ),
    );
    assert_eq!(s.solve.status, SolveStatus::Conflicting, "{:?}", s.solve);
    assert!(s.solve.conflicting.contains(&ConstraintId(9)));
    assert!(s.solve.conflicting.contains(&ConstraintId(8)));
    assert_eq!(s.geometry, before);
    s.constraints.pop();
    solve(&mut s);
    assert_eq!(s.solve.status, SolveStatus::Ok);
}

#[test]
fn a_changed_dimension_moves_geometry_and_a_reference_measures_it() {
    let mut s = rectangle();
    add(
        &mut s,
        c(
            ConstraintKind::Distance,
            r(0, PointPos::None),
            None,
            Some(40.0),
        ),
    );
    let mut reference = c(
        ConstraintKind::Distance,
        r(2, PointPos::None),
        None,
        Some(1.0),
    );
    reference.driving = false;
    add(&mut s, reference);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert!(near(s.constraints[9].value.unwrap(), 40.0));
    assert_eq!(s.solve.dof, 3, "a reference dimension takes no freedom");
    s.constraints[8].value = Some(55.0);
    solve(&mut s);
    let (a, b) = ends(&s, 0);
    assert!(near(b[0] - a[0], 55.0));
    assert!(near(s.constraints[9].value.unwrap(), 55.0));
}

#[test]
fn a_free_corner_dragged_lands_on_the_pointer() {
    let mut s = rectangle();
    let mut solver = Solver::new();
    solve_with(&mut solver, &mut s, None);
    drag_with(
        &mut solver,
        &mut s,
        GeoId(2),
        PointPos::Start,
        [17.0, 9.0],
        &[],
        None,
    );
    assert_eq!(s.solve.status, SolveStatus::Ok);
    let (corner, _) = ends(&s, 2);
    assert!(near(corner[0], 17.0) && near(corner[1], 9.0), "{corner:?}");
    let (a, b) = ends(&s, 1);
    assert!(near(a[0], b[0]) && near(a[0], 17.0), "still vertical");
    // a whole line by its middle
    let mut one = SketchState::default();
    one.geometry.push(line(0, [0.0, 0.0], [10.0, 2.0]));
    let mut solver = Solver::new();
    drag_with(
        &mut solver,
        &mut one,
        GeoId(0),
        PointPos::None,
        [10.0, 10.0],
        &[],
        None,
    );
    let (a, b) = ends(&one, 0);
    assert!(
        near(a[0], 5.0) && near(a[1], 9.0) && near(b[0], 15.0) && near(b[1], 11.0),
        "{a:?} {b:?}"
    );
}

#[test]
fn a_point_held_on_the_origin_stays_there_when_dragged() {
    let mut s = rectangle();
    add(
        &mut s,
        c(
            ConstraintKind::Coincident,
            r(0, PointPos::Start),
            Some(r(GeoId::H_AXIS.0, PointPos::Start)),
            None,
        ),
    );
    let mut solver = Solver::new();
    solve_with(&mut solver, &mut s, None);
    drag_with(
        &mut solver,
        &mut s,
        GeoId(0),
        PointPos::Start,
        [5.0, 5.0],
        &[],
        None,
    );
    let (a, _) = ends(&s, 0);
    assert!(
        near(a[0], 0.0) && near(a[1], 0.0),
        "held on the origin: {a:?}"
    );
}

/// A B-spline's poles are what it moves by, and its ends take relations:
/// joined to a fixed line's end, its start goes there; dragged by its end,
/// the end lands on the pointer and the start stays held. Its weights are
/// no freedoms while it is plain: a line and
/// this curve count 4 and 8.
#[test]
fn a_spline_moves_by_its_poles_and_its_ends_take_relations() {
    let mut s = SketchState::default();
    s.geometry.push(line(0, [0.0, 0.0], [10.0, 0.0]));
    s.geometry.push(GeometryItem {
        id: GeoId(1),
        geometry: Geometry::BSpline {
            poles: vec![[12.0, 1.0], [15.0, 6.0], [22.0, 4.0], [30.0, 0.0]],
            weights: vec![1.0; 4],
            knots: vec![0.0, 1.0],
            multiplicities: vec![4, 4],
            degree: 3,
            periodic: false,
        },
        construction: false,
    });
    solve(&mut s);
    assert!(s.solve.free.contains(&r(1, PointPos::Start)));
    assert!(s.solve.free.contains(&r(1, PointPos::End)));
    let free = s.solve.dof;
    assert_eq!(free, 12, "the line's 4, the poles' 8, no weight");
    s.constraints.push(c(
        ConstraintKind::Coincident,
        r(1, PointPos::Start),
        Some(r(0, PointPos::End)),
        None,
    ));
    s.constraints
        .push(c(ConstraintKind::Fix, r(0, PointPos::None), None, None));
    renumber(&mut s);
    let mut solver = Solver::new();
    solve_with(&mut solver, &mut s, None);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    let poles = |s: &SketchState| match &s.geometry[1].geometry {
        Geometry::BSpline { poles, .. } => poles.clone(),
        _ => panic!("a spline"),
    };
    let p = poles(&s);
    assert!(near(p[0][0], 10.0) && near(p[0][1], 0.0), "{p:?}");
    assert_eq!(
        s.solve.dof,
        free - 4 - 2,
        "the line held and the start on its end"
    );
    drag_with(
        &mut solver,
        &mut s,
        GeoId(1),
        PointPos::End,
        [40.0, 5.0],
        &[],
        None,
    );
    let p = poles(&s);
    assert!(near(p[3][0], 40.0) && near(p[3][1], 5.0), "{p:?}");
    assert!(near(p[0][0], 10.0), "the start stays held");
}

fn spline(poles: &[Point2], weights: Vec<f64>) -> Geometry {
    let n = poles.len();
    Geometry::BSpline {
        poles: poles.to_vec(),
        weights,
        knots: vec![0.0, 1.0],
        multiplicities: vec![n as u32, n as u32],
        degree: n as u32 - 1,
        periodic: false,
    }
}

/// A B-spline's weights are no
/// freedoms unless it is rational. A plain curve (every weight 1, or none
/// given) counts its control points' 2 each; one with a weight changed
/// counts its weights too; one whose control points are shown has its
/// weights held by their circles (each circle's radius its weight, the
/// first's a dimension, the others equal to it), which take the
/// freedom they add, so it counts as the plain curve does. FreeCAD's
/// `Sketch::addBSpline` makes every weight an unknown: 12 for the first.
#[test]
fn a_splines_weights_are_freedoms_only_where_it_is_rational() {
    let poles = [[0.0, 0.0], [10.0, 15.0], [20.0, 15.0], [30.0, 0.0]];
    for weights in [vec![], vec![1.0; 4]] {
        let mut s = SketchState::default();
        s.geometry.push(GeometryItem {
            id: GeoId(0),
            geometry: spline(&poles, weights.clone()),
            construction: false,
        });
        solve(&mut s);
        assert_eq!(s.solve.status, SolveStatus::Ok);
        assert_eq!(s.solve.dof, 8, "{weights:?}: the control points' alone");
        // a weight changed: rational, its weights counted
        s.geometry[0].geometry = spline(&poles, vec![1.0, 1.5, 1.0, 1.0]);
        solve(&mut s);
        assert_eq!(s.solve.status, SolveStatus::Ok);
        assert_eq!(s.solve.dof, 12, "rational: the weights' 4 too");
    }
    // its control points shown: the circles hold the weights
    let mut s = SketchState::default();
    s.geometry.push(GeometryItem {
        id: GeoId(0),
        geometry: spline(&poles, vec![1.0; 4]),
        construction: false,
    });
    for (k, p) in poles.iter().enumerate() {
        let id = s.geometry.len() as i32;
        s.geometry.push(GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Circle {
                center: *p,
                radius: 1.0,
            },
            construction: true,
        });
        s.constraints.push(c(
            ConstraintKind::InternalAlignment,
            r(id, PointPos::Mid),
            Some(r(0, PointPos::None)),
            None,
        ));
        s.constraints.push(if k == 0 {
            c(
                ConstraintKind::Other,
                r(id, PointPos::None),
                None,
                Some(1.0),
            )
        } else {
            c(
                ConstraintKind::Equal,
                r(id, PointPos::None),
                Some(r(1, PointPos::None)),
                None,
            )
        });
    }
    renumber(&mut s);
    solve(&mut s);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert_eq!(s.solve.dof, 8, "the control points' alone");
    // the weight made 2: every weight follows the first's circle, held
    s.constraints[1].value = Some(2.0);
    solve(&mut s);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert_eq!(s.solve.dof, 8);
    let Geometry::BSpline { weights, .. } = &s.geometry[0].geometry else {
        panic!("a spline")
    };
    assert!(weights.iter().all(|w| near(*w, 2.0)), "{weights:?}");
    // its first weight let go: the weights' one freedom (the others
    // equal to it)
    s.constraints.remove(1);
    renumber(&mut s);
    solve(&mut s);
    assert_eq!(s.solve.dof, 9);
}

/// A plain B-spline through points (the Spline tool's, its
/// control points not shown) can be fully defined: its
/// ends on held points and a held point on it for each control point's
/// freedom left. The verdict says so, and nothing is free.
#[test]
fn a_spline_through_points_can_be_fully_defined() {
    let poles = [[0.0, 0.0], [12.0, 20.0], [28.0, -6.0], [40.0, 10.0]];
    let curve = spline(&poles, vec![]);
    let on = |u: f64| -> Point2 {
        // de Casteljau: the cubic's point at u
        let mut q: Vec<Point2> = poles.to_vec();
        for k in 1..q.len() {
            for i in 0..q.len() - k {
                q[i] = [
                    (1.0 - u) * q[i][0] + u * q[i + 1][0],
                    (1.0 - u) * q[i][1] + u * q[i + 1][1],
                ];
            }
        }
        q[0]
    };
    let mut s = SketchState::default();
    s.geometry.push(GeometryItem {
        id: GeoId(0),
        geometry: curve,
        construction: false,
    });
    let origin = r(GeoId::H_AXIS.0, PointPos::Start);
    // its start on the origin, its end placed
    s.constraints.push(c(
        ConstraintKind::Coincident,
        r(0, PointPos::Start),
        Some(origin),
        None,
    ));
    let place = |s: &mut SketchState, at: Point2| -> i32 {
        let id = s.geometry.len() as i32;
        s.geometry.push(GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Point { at },
            construction: false,
        });
        for (kind, v) in [
            (ConstraintKind::DistanceX, at[0]),
            (ConstraintKind::DistanceY, at[1]),
        ] {
            s.constraints
                .push(c(kind, origin, Some(r(id, PointPos::Start)), Some(v)));
        }
        id
    };
    let end = place(&mut s, poles[3]);
    s.constraints.push(c(
        ConstraintKind::Coincident,
        r(0, PointPos::End),
        Some(r(end, PointPos::Start)),
        None,
    ));
    renumber(&mut s);
    solve(&mut s);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert_eq!(s.solve.dof, 4, "its two inner control points");
    // four points on it, each held: one freedom each
    for (k, u) in [0.2, 0.4, 0.6, 0.8].into_iter().enumerate() {
        let p = place(&mut s, on(u));
        s.constraints.push(c(
            ConstraintKind::PointOnCurve,
            r(p, PointPos::Start),
            Some(r(0, PointPos::None)),
            None,
        ));
        renumber(&mut s);
        solve(&mut s);
        assert_eq!(s.solve.status, SolveStatus::Ok, "{k}: {:?}", s.solve);
        assert_eq!(s.solve.dof, 3 - k as i32, "{k}");
    }
    assert!(s.fully_constrained(), "{:?}", s.solve);
    assert!(s.solve.free.is_empty(), "{:?}", s.solve.free);
    let Geometry::BSpline { poles: p, .. } = &s.geometry[0].geometry else {
        panic!("a spline")
    };
    for (a, b) in p.iter().zip(&poles) {
        assert!(near(a[0], b[0]) && near(a[1], b[1]), "{p:?}");
    }
}

/// A B-spline as ShowControlPoints leaves it (FreeCAD 26.3's internal
/// geometry): a circle on each pole, the first's radius its weight, the
/// others equal to it, a point on each end knot. Its freedom is its
/// control points', and a control point dragged moves its pole alone.
#[test]
fn a_curves_control_points_drag_it_and_are_its_freedom() {
    let mut s = SketchState::default();
    let poles = [[0.0, 0.0], [10.0, 15.0], [20.0, 15.0], [30.0, 0.0]];
    s.geometry.push(GeometryItem {
        id: GeoId(0),
        geometry: Geometry::BSpline {
            poles: poles.to_vec(),
            weights: vec![1.0; 4],
            knots: vec![0.0, 1.0],
            multiplicities: vec![4, 4],
            degree: 3,
            periodic: false,
        },
        construction: false,
    });
    for (k, p) in poles.iter().enumerate() {
        let id = s.geometry.len() as i32;
        s.geometry.push(GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Circle {
                center: *p,
                radius: 1.0,
            },
            construction: true,
        });
        s.constraints.push(c(
            ConstraintKind::InternalAlignment,
            r(id, PointPos::Mid),
            Some(r(0, PointPos::None)),
            None,
        ));
        s.constraints.push(if k == 0 {
            c(
                ConstraintKind::Other,
                r(id, PointPos::None),
                None,
                Some(1.0),
            )
        } else {
            c(
                ConstraintKind::Equal,
                r(id, PointPos::None),
                Some(r(1, PointPos::None)),
                None,
            )
        });
    }
    for at in [poles[0], poles[3]] {
        let id = s.geometry.len() as i32;
        s.geometry.push(GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Point { at },
            construction: true,
        });
        s.constraints.push(c(
            ConstraintKind::InternalAlignment,
            r(id, PointPos::Start),
            Some(r(0, PointPos::None)),
            None,
        ));
    }
    renumber(&mut s);
    let mut solver = Solver::new();
    solve_with(&mut solver, &mut s, None);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert_eq!(s.solve.dof, 8, "four control points");
    drag_with(
        &mut solver,
        &mut s,
        GeoId(2),
        PointPos::Mid,
        [10.0, 30.0],
        &[],
        None,
    );
    let Geometry::BSpline { poles: p, .. } = &s.geometry[0].geometry else {
        panic!("a spline")
    };
    assert!(near(p[1][0], 10.0) && near(p[1][1], 30.0), "{p:?}");
    assert!(
        near(p[3][0], 30.0) && near(p[3][1], 0.0),
        "the others stay: {p:?}"
    );
}

#[test]
fn relations_between_lines_and_points_hold() {
    let mut s = SketchState::default();
    s.geometry.push(line(0, [0.0, 0.0], [10.0, 1.0]));
    s.geometry.push(line(1, [2.0, 3.0], [9.0, 7.0]));
    s.geometry.push(GeometryItem {
        id: GeoId(2),
        geometry: Geometry::Point { at: [3.0, 3.0] },
        construction: false,
    });
    add(
        &mut s,
        c(
            ConstraintKind::Perpendicular,
            r(0, PointPos::None),
            Some(r(1, PointPos::None)),
            None,
        ),
    );
    let (a, b) = ends(&s, 0);
    let (p, q) = ends(&s, 1);
    assert!(near(dot(sub(b, a), sub(q, p)), 0.0));
    add(
        &mut s,
        c(
            ConstraintKind::Equal,
            r(0, PointPos::None),
            Some(r(1, PointPos::None)),
            None,
        ),
    );
    let (a, b) = ends(&s, 0);
    let (p, q) = ends(&s, 1);
    assert!(near(len(sub(b, a)), len(sub(q, p))));
    add(
        &mut s,
        c(
            ConstraintKind::Midpoint,
            r(2, PointPos::Start),
            Some(r(0, PointPos::None)),
            None,
        ),
    );
    let (a, b) = ends(&s, 0);
    let Geometry::Point { at } = s.geometry[2].geometry else {
        panic!("a point")
    };
    assert!(near((a[0] + b[0]) / 2.0, at[0]) && near((a[1] + b[1]) / 2.0, at[1]));
    add(
        &mut s,
        c(
            ConstraintKind::DistanceX,
            r(GeoId::H_AXIS.0, PointPos::Start),
            Some(r(2, PointPos::Start)),
            Some(7.0),
        ),
    );
    add(
        &mut s,
        c(
            ConstraintKind::Angle,
            r(0, PointPos::None),
            None,
            Some(30.0),
        ),
    );
    let (a, b) = ends(&s, 0);
    assert!(near((b[1] - a[1]).atan2(b[0] - a[0]).to_degrees(), 30.0));
    let Geometry::Point { at } = s.geometry[2].geometry else {
        panic!("a point")
    };
    assert!(near(at[0], 7.0));
    add(
        &mut s,
        c(
            ConstraintKind::PointOnCurve,
            r(2, PointPos::Start),
            Some(r(GeoId::H_AXIS.0, PointPos::None)),
            None,
        ),
    );
    let Geometry::Point { at } = s.geometry[2].geometry else {
        panic!("a point")
    };
    assert!(near(at[1], 0.0));
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
}

/// Externals (ids -3, -4, ...) are fixed geometry relations can use, as
/// in a sketch with projected edges (`sketch.solve_state`): they have no
/// freedom, nothing moves them, a drag included.
#[test]
fn externals_are_fixed_and_take_relations() {
    let mut s = SketchState::default();
    s.external.push(line(-3, [0.0, 0.0], [10.0, 0.0]));
    s.external.push(GeometryItem {
        id: GeoId(-4),
        geometry: Geometry::Point { at: [5.0, 5.0] },
        construction: true,
    });
    s.geometry.push(line(0, [10.5, 0.5], [15.0, 8.0]));
    solve(&mut s);
    assert_eq!(s.solve.dof, 4, "externals have no freedom");
    add(
        &mut s,
        c(
            ConstraintKind::Coincident,
            r(0, PointPos::Start),
            Some(r(-3, PointPos::End)),
            None,
        ),
    );
    add(
        &mut s,
        c(
            ConstraintKind::Distance,
            r(0, PointPos::None),
            None,
            Some(7.0),
        ),
    );
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert_eq!(s.solve.dof, 1, "only the angle is left");
    let (a, b) = ends(&s, 0);
    assert!(
        near(a[0], 10.0) && near(a[1], 0.0),
        "on the external's end: {a:?}"
    );
    assert!(near(len(sub(b, a)), 7.0));
    let held = Geometry::Line {
        start: [0.0, 0.0],
        end: [10.0, 0.0],
    };
    assert_eq!(s.external[0].geometry, held, "the external did not move");
    // parallel to the external: fully defined
    add(
        &mut s,
        c(
            ConstraintKind::Parallel,
            r(0, PointPos::None),
            Some(r(-3, PointPos::None)),
            None,
        ),
    );
    assert_eq!(s.solve.dof, 0);
    assert!(s.solve.free.is_empty(), "{:?}", s.solve.free);
    let (_, b) = ends(&s, 0);
    assert!(near(b[0], 17.0) && near(b[1], 0.0), "{b:?}");

    // a point at a distance from the external point, straight above it,
    // and a reference distance to the external line
    s.geometry.push(GeometryItem {
        id: GeoId(1),
        geometry: Geometry::Point { at: [6.0, 8.0] },
        construction: false,
    });
    add(
        &mut s,
        c(
            ConstraintKind::Distance,
            r(1, PointPos::Start),
            Some(r(-4, PointPos::Start)),
            Some(2.0),
        ),
    );
    add(
        &mut s,
        c(
            ConstraintKind::Vertical,
            r(1, PointPos::Start),
            Some(r(-4, PointPos::Start)),
            None,
        ),
    );
    let mut to_line = c(
        ConstraintKind::Distance,
        r(1, PointPos::Start),
        Some(r(-3, PointPos::None)),
        Some(1.0),
    );
    to_line.driving = false;
    add(&mut s, to_line);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert_eq!(s.solve.dof, 0);
    let Geometry::Point { at } = s.geometry[1].geometry else {
        panic!("a point")
    };
    assert!(near(at[0], 5.0) && near(at[1], 7.0), "{at:?}");
    assert!(near(s.constraints[5].value.unwrap(), 7.0));

    // a drag cannot move an external, nor what it holds
    let mut solver = Solver::new();
    solve_with(&mut solver, &mut s, None);
    let before = s.geometry.clone();
    drag_with(
        &mut solver,
        &mut s,
        GeoId(-3),
        PointPos::End,
        [3.0, 3.0],
        &[],
        None,
    );
    assert_eq!(s.external[0].geometry, held);
    assert_eq!(s.geometry, before);
    // a second length on the held line conflicts; nothing moves
    add(
        &mut s,
        c(
            ConstraintKind::Distance,
            r(0, PointPos::None),
            None,
            Some(8.0),
        ),
    );
    assert_eq!(s.solve.status, SolveStatus::Conflicting, "{:?}", s.solve);
    assert_eq!(s.geometry, before);
}

/// An arc's own ends symmetric about the vertical axis are held
/// level as well as either side of it, wherever its centre is drawn: with its
/// radius and one end placed nothing is left free. Drawn on the axis, its
/// centre put there as well is taken without a word: the half of the symmetry
/// it repeats is dropped, as what a Fix holds is.
#[test]
fn an_arcs_own_ends_symmetric_about_an_axis_are_held_level() {
    for centre in [[0.0, -2.3], [0.4, -2.3]] {
        let mut s = SketchState::default();
        s.geometry.push(GeometryItem {
            id: GeoId(0),
            geometry: Geometry::Arc {
                center: centre,
                radius: 10.3,
                start_angle: 0.25,
                end_angle: 2.9,
            },
            construction: false,
        });
        let mut sym = c(
            ConstraintKind::Symmetric,
            r(0, PointPos::Start),
            Some(r(0, PointPos::End)),
            None,
        );
        sym.third = Some(r(GeoId::V_AXIS.0, PointPos::None));
        add(&mut s, sym);
        add(
            &mut s,
            c(
                ConstraintKind::Radius,
                r(0, PointPos::None),
                None,
                Some(12.0),
            ),
        );
        let origin = r(GeoId::H_AXIS.0, PointPos::Start);
        let end = r(0, PointPos::End);
        add(
            &mut s,
            c(ConstraintKind::DistanceY, origin, Some(end), Some(0.0)),
        );
        add(
            &mut s,
            c(ConstraintKind::DistanceX, origin, Some(end), Some(-9.0)),
        );
        assert_eq!(s.solve.dof, 0, "drawn at {centre:?}: {:?}", s.solve);
        let Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } = s.geometry[0].geometry
        else {
            panic!("an arc");
        };
        let at = |t: f64| [center[0] + radius * t.cos(), center[1] + radius * t.sin()];
        let (a, b) = (at(start_angle), at(end_angle));
        assert!(near(a[1], b[1]) && near(a[0], -b[0]), "{a:?} {b:?}");
        if centre[0] != 0.0 {
            continue;
        }
        let on = c(
            ConstraintKind::PointOnCurve,
            r(0, PointPos::Mid),
            Some(r(GeoId::V_AXIS.0, PointPos::None)),
            None,
        );
        add(&mut s, on);
        assert_eq!(
            (s.solve.status, s.solve.dof),
            (SolveStatus::Ok, 0),
            "{:?}",
            s.solve
        );
    }
}
