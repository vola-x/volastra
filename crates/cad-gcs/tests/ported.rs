//! FreeCAD's own Sketcher tests that test what the app does, ported
//! (`src/Mod/Sketcher/SketcherTests/ TestSketcherSolver.py`,
//! `TestSketchSolverFaults.py`, `TestSketchRedundant.py`,
//! `TestSketchCurvature.py`, `TestSketchEqualBSpline.py`, and the gtest
//! `planegcs/Constraints.cpp`),
//! each with FreeCAD's expectation: the box and the slot plate built the
//! way the tests build them; a rim's distance to a line that keeps the side
//! it was drawn on when a datum changes by a factor of ten; a tangent that
//! keeps its quadrant; a Block (Fix) that a dimension may still move; and
//! the defects the app's FreeCAD patches fixed (a part that did not solve
//! masked by one that did, a free line's two points reported, a rational
//! B-spline's weights kept), here the engine's to keep fixed.
//!
//! FreeCAD's numbers are kept; its `Block` is a `Fix`, its point ids 1, 2,
//! 3 are `start`, `end`, `mid`, its geometry ids the position in the
//! sketch.

mod common;

use cad_gcs::{Solver, drag_with, solve_with};
use common::*;
use std::f64::consts::{FRAC_PI_2, PI};

fn ln(b: &mut Builder, a: P, c: P) -> i32 {
    b.line(a, c)
}

/// `testBoxCase`: four lines with corners joined and sides level, two
/// lengths; a corner dragged; then the corner dimensioned from the origin.
#[test]
fn the_box_case_drags_then_is_fully_defined_by_a_corner() {
    let mut b = Builder::default();
    let top = ln(&mut b, [-99.230339, 36.960674], [69.432587, 36.960674]);
    let right = ln(&mut b, [69.432587, 36.960674], [69.432587, -53.196629]);
    let bottom = ln(&mut b, [69.432587, -53.196629], [-99.230339, -53.196629]);
    let left = ln(&mut b, [-99.230339, -53.196629], [-99.230339, 36.960674]);
    for (a, c) in [(top, right), (right, bottom), (bottom, left), (left, top)] {
        b.r2(K::Coincident, at(a, Pos::End), at(c, Pos::Start));
    }
    b.r1(K::Horizontal, edge(top));
    b.r1(K::Horizontal, edge(bottom));
    b.r1(K::Vertical, edge(right));
    b.r1(K::Vertical, edge(left));
    b.dim(K::Distance, edge(right), None, 81.370787);
    b.dim(K::Distance, edge(top), None, 187.573036);
    let mut s = solved(&b);
    assert_solved(&s);
    assert_eq!(s.solve.dof, 2, "the box floats");
    assert!(near(length(geo(&s, right)), 81.370787, 1e-9));
    assert!(near(length(geo(&s, top)), 187.573036, 1e-9));

    // moving a point of the sketch: the top right corner to a point
    let mut solver = Solver::new();
    solve_with(&mut solver, &mut s, None);
    drag_with(
        &mut solver,
        &mut s,
        GeoId(top),
        Pos::End,
        [88.342697, 28.174158],
        &[],
        None,
    );
    let c = point_of(&s, top, Pos::End);
    assert!(dist(c, [88.342697, 28.174158]) < 1e-6, "{c:?}");
    assert!(
        near(length(geo(&s, right)), 81.370787, 1e-6),
        "lengths held"
    );
    // fully constrained by the bottom right corner's place
    let end = b.dim(K::DistanceX, origin(), Some(at(right, Pos::End)), 90.0);
    let _ = end;
    b.dim(K::DistanceY, origin(), Some(at(right, Pos::End)), -50.0);
    let mut full = b.s.clone();
    full.geometry = s.geometry.clone();
    cad_gcs::solve(&mut full);
    assert_eq!(full.solve.status, SolveStatus::Ok, "{:?}", full.solve);
    assert_eq!(full.solve.dof, 0);
    assert!(dist(point_of(&full, right, Pos::End), [90.0, -50.0]) < 1e-9);
    assert!(dist(point_of(&full, top, Pos::End), [90.0, -50.0 + 81.370787]) < 1e-9);
    assert!(
        dist(
            point_of(&full, left, Pos::Start),
            [90.0 - 187.573036, -50.0]
        ) < 1e-9
    );
}

/// `testSlotCase`: a plate of three lines and an arc, then an inner
/// outline of a circle, three lines and an arc. The datums as the test
/// sets them (200, 40, 50 degrees, the end of the first line at the
/// origin): the plate is fully defined and tangent where it says.
#[test]
fn the_slot_plate_is_fully_defined_and_tangent() {
    let mut b = Builder::default();
    let l0 = ln(&mut b, [60.029362, -30.279360], [-120.376335, -30.279360]);
    let l1 = ln(&mut b, [-120.376335, -30.279360], [-70.193062, 38.113884]);
    let l2 = ln(&mut b, [-70.193062, 38.113884], [60.241116, 37.478645]);
    let arc = b.arc([60.039921, 3.811391], 35.127132, -1.403763, 1.419522);
    b.r1(K::Horizontal, edge(l0));
    b.r2(K::Coincident, at(l0, Pos::End), at(l1, Pos::Start));
    b.r2(K::Coincident, at(l1, Pos::End), at(l2, Pos::Start));
    b.r1(K::Horizontal, edge(l2));
    b.r2(K::Tangent, at(l2, Pos::End), at(arc, Pos::End));
    b.r2(K::Tangent, at(l0, Pos::Start), at(arc, Pos::Start));
    let angle = b.rel(
        K::Angle,
        at(l0, Pos::End),
        Some(at(l1, Pos::Start)),
        None,
        Some(50.0),
    );
    let _ = angle;
    b.dim(K::Distance, edge(l0), None, 200.0);
    b.dim(K::Radius, edge(arc), None, 40.0);
    b.dim(K::DistanceX, origin(), Some(at(l0, Pos::End)), 0.0);
    b.dim(K::DistanceY, origin(), Some(at(l0, Pos::End)), 0.0);
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert_eq!(s.solve.dof, 0, "17 equations for 17 unknowns");
    assert_met(&s, 1e-9);
    assert!(dist(point_of(&s, l0, Pos::End), [0.0, 0.0]) < 1e-9);
    assert!(near(length(geo(&s, l0)), 200.0, 1e-9));
    assert!(near(radius(geo(&s, arc)), 40.0, 1e-9));
    // tangent where the lines meet the arc: the line's direction is
    // perpendicular to the radius there
    let (c, _, _) = (centre(geo(&s, arc)), 0, 0);
    let (arc_start, arc_end) = arc_ends(geo(&s, arc));
    assert!(dist(arc_start, point_of(&s, l0, Pos::Start)) < 1e-9);
    assert!(dist(arc_end, point_of(&s, l2, Pos::End)) < 1e-9);
    for (p, line) in [(arc_start, l0), (arc_end, l2)] {
        let r = [p[0] - c[0], p[1] - c[1]];
        let (a, e) = ends(geo(&s, line));
        let d = [e[0] - a[0], e[1] - a[1]];
        let cos = (r[0] * d[0] + r[1] * d[1]) / (dist(p, c) * length(geo(&s, line)));
        assert!(cos.abs() < 1e-9, "line {line} meets the arc square: {cos}");
    }
    // the inner outline: a circle and an outline of three lines and an arc,
    // joined end to end (its dependent freedoms counted as FreeCAD's rows)
    let mut inner = b.clone();
    inner.circle([195.055893, 39.562252], 29.846098);
    let i1 = ln(&mut inner, [150.319031, 13.449363], [36.700474, 13.139774]);
    let i2 = ln(&mut inner, [36.700474, 13.139774], [77.566010, 63.292927]);
    let i3 = ln(&mut inner, [77.566010, 63.292927], [148.151917, 63.602505]);
    inner.r1(K::Horizontal, edge(i1));
    inner.r2(K::Coincident, at(i1, Pos::End), at(i2, Pos::Start));
    inner.r2(K::Coincident, at(i2, Pos::End), at(i3, Pos::Start));
    inner.r1(K::Horizontal, edge(i3));
    inner.r2(K::Parallel, edge(l1), edge(i2));
    let a2 = inner.arc([192.422913, 38.216347], 45.315174, 2.635158, 3.602228);
    inner.r2(K::Coincident, at(i3, Pos::End), at(a2, Pos::Start));
    inner.r2(K::Coincident, at(a2, Pos::End), at(i1, Pos::Start));
    let t = solved(&inner);
    assert_solved(&t);
    // 20 unknowns less 11 rows: nine freedoms, the plate's none
    assert_eq!(t.solve.dof, 9, "{:?}", t.solve);
    assert!(!t.solve.free.iter().any(|g| g.geo.0 <= arc));
}

/// `testCircleToLineDistance_Driving_Passant`: a line 40 off a circle of
/// radius 20 about the origin, made 10 from its rim (FreeCAD checks the
/// shapes' distance): the circle and the line both move, the rim to the
/// line 10 apart, the line not touching the circle.
#[test]
fn a_line_made_a_distance_from_a_circles_rim_is_that_far() {
    let mut b = Builder::default();
    let c = b.circle([0.0, 0.0], 20.0);
    let l = b.line([-20.0, 40.0], [20.0, 40.0]);
    b.dim(K::Distance, edge(c), Some(edge(l)), 10.0);
    let s = solved(&b);
    assert_solved(&s);
    assert_eq!(s.solve.dof, 3 + 4 - 1, "{:?}", s.solve);
    let (a, e) = ends(geo(&s, l));
    let d = [e[0] - a[0], e[1] - a[1]];
    let m = centre(geo(&s, c));
    let off = ((m[0] - a[0]) * d[1] - (m[1] - a[1]) * d[0]).abs() / length(geo(&s, l));
    assert!(
        near(off - radius(geo(&s, c)), 10.0, 1e-9),
        "rim to line {}",
        off - radius(geo(&s, c))
    );
}

/// `testCircleToLineDistance_Reference_Secant` and `_Legacy_Negative`: a
/// line crossing the circle, both held, reports the unsigned distance
/// from the rim as a reference; a driving negative distance means the line
/// is inside.
#[test]
fn a_secants_reference_distance_is_unsigned_and_a_negative_one_drives_inside() {
    let mut b = Builder::default();
    let c = b.circle([0.0, 0.0], 20.0);
    let l = b.line([-20.0, 10.0], [20.0, 10.0]);
    b.r1(K::Fix, edge(c));
    b.r1(K::Fix, edge(l));
    let d = b.dim(K::Distance, edge(c), Some(edge(l)), 0.0);
    reference(&mut b, d);
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    let got = s.constraints[d as usize].value.unwrap();
    assert!(near(got, 10.0, 1e-9), "unsigned: {got}");
    // a driving -10: the line is 10 inside the rim, where it is
    let mut b = Builder::default();
    let c = b.circle([0.0, 0.0], 20.0);
    let l = b.line([-20.0, 10.0], [20.0, 10.0]);
    b.r1(K::Fix, edge(c));
    b.r1(K::Fix, edge(l));
    b.dim(K::Distance, edge(c), Some(edge(l)), -10.0);
    let r = b.dim(K::Distance, edge(c), Some(edge(l)), 0.0);
    reference(&mut b, r);
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert!(near(s.constraints[r as usize].value.unwrap(), 10.0, 1e-9));
    assert!(near(length(geo(&s, l)), 40.0, 1e-12));
}

/// `testCircleToLineDistanceOriented`: four vertical lines, two outside
/// and two inside a circle of radius 20 about the origin, each made a
/// quarter radius from its rim; then the radius made 200, which must not
/// turn any line to the other side of the rim.
#[test]
fn lines_stay_inside_or_outside_a_circle_whose_radius_grows_tenfold() {
    let mut b = Builder::default();
    let c = b.circle([0.0, 0.0], 20.0);
    b.r2(K::Coincident, at(c, Pos::Mid), origin());
    let mk = |b: &mut Builder, x: f64| b.line([x, -20.0], [x, 20.0]);
    let left_ext = mk(&mut b, -40.0);
    let left_int = mk(&mut b, -10.0);
    let right_ext = mk(&mut b, 40.0);
    let right_int = mk(&mut b, 10.0);
    for l in [left_ext, left_int, right_ext, right_int] {
        b.r1(K::Vertical, edge(l));
        b.dim(K::Distance, edge(c), Some(edge(l)), 5.0);
    }
    let radius_k = b.dim(K::Radius, edge(c), None, 20.0);
    let s = solved(&b);
    assert_solved(&s);
    let x = |s: &SketchState, l: i32| ends(geo(s, l)).0[0];
    assert!(x(&s, left_ext) < -20.0 && x(&s, right_ext) > 20.0);
    assert!(x(&s, left_int) < 0.0 && x(&s, left_int) > -20.0);
    assert!(x(&s, right_int) > 0.0 && x(&s, right_int) < 20.0);
    for r in [200.0, 20.0, 6.0, 3000.0] {
        let mut t = s.clone();
        t.constraints[radius_k as usize].value = Some(r);
        cad_gcs::solve(&mut t);
        assert_solved(&t);
        // outside stays outside, inside stays inside
        assert!(x(&t, left_ext) < -r && x(&t, right_ext) > r, "radius {r}");
        assert!(
            x(&t, left_int) < 0.0 && x(&t, left_int) > -r,
            "radius {r}: {}",
            x(&t, left_int)
        );
        assert!(x(&t, right_int) > 0.0 && x(&t, right_int) < r, "radius {r}");
        // and by the distance asked for
        assert!(near(x(&t, right_ext), r + 5.0, 1e-7 * r.max(1.0)), "{r}");
        assert!(near(x(&t, right_int), r - 5.0, 1e-7 * r.max(1.0)), "{r}");
    }
}

/// `testPointToLineDistanceSigned`: a point 5 from a slanted line on the
/// clockwise side stays there when a distance elsewhere in the sketch
/// grows from 25 to 100 (the line's length), which would flip a distance
/// that forgot its side.
#[test]
fn a_point_keeps_its_side_of_a_line_when_the_sketch_is_stretched() {
    let mut b = Builder::default();
    let lv = b.line([0.0, -25.0], [0.0, 0.0]);
    let lh = b.line([0.0, 0.0], [25.0, 0.0]);
    let ln_ = b.line([0.0, -25.0], [25.0, 0.0]);
    let pt = b.point([20.0, -20.0]);
    b.r2(K::PointOnCurve, at(lv, Pos::Start), edge(-2));
    b.r2(K::Coincident, at(lv, Pos::End), origin());
    b.r2(K::Coincident, at(lh, Pos::Start), at(lv, Pos::End));
    b.r2(K::PointOnCurve, at(lh, Pos::End), edge(-1));
    b.r2(K::Coincident, at(ln_, Pos::Start), at(lv, Pos::Start));
    b.r2(K::Coincident, at(ln_, Pos::End), at(lh, Pos::End));
    b.r2(K::Equal, edge(lv), edge(lh));
    let width = b.dim(
        K::DistanceX,
        at(lh, Pos::Start),
        Some(at(lh, Pos::End)),
        25.0,
    );
    b.dim(K::Distance, at(pt, Pos::Start), Some(edge(ln_)), 5.0);
    let s = solved(&b);
    assert_solved(&s);
    let side = |s: &SketchState| {
        let (a, c) = ends(geo(s, ln_));
        let p = point_of(s, pt, Pos::Start);
        (c[0] - a[0]) * (p[1] - a[1]) - (c[1] - a[1]) * (p[0] - a[0])
    };
    let before = side(&s);
    for w in [100.0, 7.0, 1.0, 400.0] {
        let mut t = s.clone();
        t.constraints[width as usize].value = Some(w);
        cad_gcs::solve(&mut t);
        assert_solved(&t);
        assert!(
            side(&t) * before > 0.0,
            "width {w}: the point crossed the line"
        );
        let d = side(&t).abs() / length(geo(&t, ln_));
        assert!(near(d, 5.0, 1e-8), "width {w}: {d}");
    }
}

/// `testCircleToCircleDistanceOriented`: four pairs of a small circle in
/// or beside a big one, a distance between each; the small ones' diameter
/// made 100 (past the big ones) must leave every small one the smaller.
#[test]
fn a_small_circle_stays_the_smaller_when_its_diameter_grows_past_the_big() {
    let mut b = Builder::default();
    let mk = |b: &mut Builder, c: P, r: f64| b.circle(c, r);
    let sm1 = mk(&mut b, [-27.105705, 20.597332], 9.964653);
    let bg1 = mk(&mut b, [-27.105705, 20.597332], 19.924598);
    let sm2 = mk(&mut b, [-21.745829, -21.056572], 9.019634);
    let bg2 = mk(&mut b, [-27.871407, -22.434828], 18.524801);
    let sm3 = mk(&mut b, [27.565046, 20.750475], 12.809815);
    let bg3 = mk(&mut b, [27.565046, 20.750475], 22.553629);
    let sm4 = mk(&mut b, [20.980043, -21.822269], 10.010452);
    let bg4 = mk(&mut b, [29.249569, -24.272499], 22.875263);
    b.r2(K::Coincident, at(bg1, Pos::Mid), at(sm1, Pos::Mid));
    b.r2(K::Coincident, at(sm3, Pos::Mid), at(bg3, Pos::Mid));
    b.r2(K::Equal, edge(sm1), edge(sm2));
    b.r2(K::Equal, edge(sm2), edge(sm3));
    b.r2(K::Equal, edge(sm3), edge(sm4));
    let diameter = b.dim(K::Diameter, edge(sm1), None, 20.0);
    b.dim(K::Distance, edge(sm2), Some(edge(bg2)), 3.0);
    b.dim(K::Distance, edge(sm4), Some(edge(bg4)), 4.0);
    b.dim(K::Distance, edge(bg3), Some(edge(sm3)), 5.0);
    b.dim(K::Distance, edge(bg1), Some(edge(sm1)), 6.0);
    let s = solved(&b);
    assert_solved(&s);
    for d in [100.0, 36.0, 5.0] {
        let mut t = s.clone();
        t.constraints[diameter as usize].value = Some(d);
        cad_gcs::solve(&mut t);
        assert_solved(&t);
        for (small, big) in [(sm1, bg1), (sm2, bg2), (sm3, bg3), (sm4, bg4)] {
            assert!(
                radius(geo(&t, big)) > radius(geo(&t, small)),
                "diameter {d}: circle {big} is not bigger than {small}"
            );
        }
    }
}

/// `testCircleLineTangentOriented` (FreeCAD issue 29007): arcs and
/// circles tangent to the axes stay in the quadrant they are drawn in.
#[test]
fn a_circle_tangent_to_an_axis_keeps_its_quadrant() {
    let mut b = Builder::default();
    let q1 = b.arc([25.0, 25.0], 10.0, -1.403763, 1.419522);
    let q2 = b.arc([-25.0, 25.0], 10.0, -1.403763, 1.419522);
    let q3 = b.circle([-25.0, -25.0], 10.0);
    let q4 = b.circle([25.0, -25.0], 10.0);
    b.r2(K::Tangent, edge(q1), edge(-2));
    b.r2(K::Tangent, edge(q2), edge(-2));
    b.r2(K::Tangent, edge(q3), edge(-1));
    b.r2(K::Tangent, edge(q4), edge(-1));
    let s = solved(&b);
    assert_solved(&s);
    let c = |i| centre(geo(&s, i));
    assert!(c(q1)[0] > 0.0 && c(q1)[1] > 0.0);
    assert!(c(q2)[0] < 0.0 && c(q2)[1] > 0.0);
    assert!(c(q3)[0] < 0.0 && c(q3)[1] < 0.0);
    assert!(c(q4)[0] > 0.0 && c(q4)[1] < 0.0);
    // tangent: the centre is a radius from the axis
    let r = |i| radius(geo(&s, i));
    assert!(near(c(q1)[0], r(q1), 1e-9) && near(-c(q2)[0], r(q2), 1e-9));
    assert!(near(-c(q3)[1], r(q3), 1e-9) && near(-c(q4)[1], r(q4), 1e-9));
}

/// `testSymmetricKeepsConstraintOnTheMirroredSide`: the mirror of a sketch
/// whose circle is 5 to one side of a line is 5 to the other side of its
/// mirror, whichever way the line runs.
#[test]
fn a_mirrored_sketch_keeps_each_distance_on_the_mirrored_side() {
    let mk = |line: [P; 2], c: P| {
        let mut b = Builder::default();
        let l = b.line(line[0], line[1]);
        let k = b.circle(c, 5.0);
        b.dim(K::Distance, at(k, Pos::Mid), Some(edge(l)), 5.0);
        (b, l, k)
    };
    let signed = |s: &SketchState, l: i32, k: i32| {
        let (a, e) = ends(geo(s, l));
        let p = centre(geo(s, k));
        ((e[0] - a[0]) * (p[1] - a[1]) - (e[1] - a[1]) * (p[0] - a[0])) / length(geo(s, l))
    };
    let (b, l, k) = mk([[3.0, -10.0], [3.0, 10.0]], [-2.0, 0.0]);
    let s = solved(&b);
    assert_solved(&s);
    let before = signed(&s, l, k);
    // mirrored about the vertical axis: x -> -x, the line's ends with it
    let (m, ml, mk_) = mk([[-3.0, -10.0], [-3.0, 10.0]], [2.0, 0.0]);
    let t = solved(&m);
    assert_solved(&t);
    let after = signed(&t, ml, mk_);
    assert!(near(after, -before, 1e-9), "{before} then {after}");
}

/// `testBlockConstraintEllipse`: an ellipse with its axes and foci, itself
/// and its major axis blocked (a Fix on both, on purpose), solves; the
/// major axis is then dimensioned, and made horizontal; a Block only holds
/// what the other relations leave free, so each step solves with no
/// conflict or redundancy.
#[test]
fn an_ellipse_and_its_blocked_axis_take_dimensions_without_a_conflict() {
    let mut b = Builder::default();
    let e = b.geo(
        Geometry::Ellipse {
            center: [-26.266434, 14.345055],
            major_radius: 14.0,
            minor_radius: 5.8,
            angle: 0.3,
        },
        false,
    );
    corpus::show_ellipse_axes(&mut b, e);
    let (major, minor) = (e + 1, e + 2);
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok);
    b.r1(K::Fix, edge(e));
    b.r1(K::Fix, edge(major));
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    let major_len = b.dim(K::Distance, edge(major), None, 27.27735);
    b.s.constraints[major_len as usize].value = Some(28.0);
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert!(s.solve.conflicting.is_empty() && s.solve.redundant.is_empty());
    let minor_len = b.dim(K::Distance, edge(minor), None, 15.0);
    let _ = minor_len;
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    b.r1(K::Fix, edge(minor));
    b.r1(K::Horizontal, edge(major));
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    b.dim(K::DistanceX, origin(), Some(at(e, Pos::Mid)), 25.0);
    b.dim(K::DistanceY, origin(), Some(at(e, Pos::Mid)), -20.0);
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert_met(&s, 1e-8);
    // the ellipse arrived where it was dimensioned
    let Geometry::Ellipse {
        center,
        major_radius,
        minor_radius,
        angle,
    } = geo(&s, e).clone()
    else {
        panic!("an ellipse")
    };
    assert!(dist(center, [25.0, -20.0]) < 1e-7, "{center:?}");
    assert!(near(major_radius, 14.0, 1e-7), "{major_radius}");
    assert!(near(minor_radius, 7.5, 1e-7), "{minor_radius}");
    assert!(angle.sin().abs() < 1e-8, "horizontal: {angle}");
}

/// `FailedPartNotMasked`: a sketch of two parts that do not touch, the
/// first unsolvable (a line 10 long whose ends are 20 apart in x), fails
/// whatever the second does; it stays as drawn and the second solves
/// (FreeCAD moves neither).
#[test]
fn a_part_that_does_not_solve_is_not_masked_by_one_that_does() {
    for unsolvable_first in [true, false] {
        let mut b = Builder::default();
        let bad = |b: &mut Builder| {
            let l = b.line([0.0, 0.0], [10.0, 1.0]);
            b.dim(K::DistanceX, origin(), Some(at(l, Pos::Start)), 0.0);
            b.dim(K::DistanceY, origin(), Some(at(l, Pos::Start)), 0.0);
            b.dim(K::Distance, edge(l), None, 10.0);
            b.dim(K::DistanceX, at(l, Pos::Start), Some(at(l, Pos::End)), 20.0);
        };
        let good = |b: &mut Builder| {
            let o = b.line([50.0, 0.0], [60.0, 3.0]);
            b.r1(K::Horizontal, edge(o));
        };
        if unsolvable_first {
            bad(&mut b);
            good(&mut b);
        } else {
            good(&mut b);
            bad(&mut b);
        }
        let before = b.s.clone();
        let s = solved(&b);
        assert!(
            matches!(
                s.solve.status,
                SolveStatus::Failed | SolveStatus::Conflicting
            ),
            "first={unsolvable_first}: {:?}",
            s.solve
        );
        let (bad_line, good_line) = if unsolvable_first { (0, 1) } else { (1, 0) };
        assert_eq!(
            geo(&s, bad_line),
            geo(&before, bad_line),
            "the part that fails stays as drawn"
        );
        let (p, q) = ends(geo(&s, good_line));
        assert!(near(p[1], q[1], 1e-9), "the other part solves: {p:?} {q:?}");
        assert!(s.solve.message.is_some() || !s.solve.conflicting.is_empty());
    }
}

/// `DependentPositions`: a free line's free points are its start and its
/// end, a free arc's its ends and centre, a circle's centre; each named.
#[test]
fn a_free_curves_free_points_are_all_named() {
    let mut b = Builder::default();
    let l = b.line([0.0, 0.0], [10.0, 3.0]);
    let a = b.arc([30.0, 0.0], 5.0, 0.2, 2.0);
    let c = b.circle([-20.0, 5.0], 4.0);
    let p = b.point([7.0, -7.0]);
    let s = solved(&b);
    assert_eq!(s.solve.dof, 4 + 5 + 3 + 2);
    for pos in [Pos::Start, Pos::End] {
        assert!(is_free(&s, l, pos), "line {pos:?}: {:?}", s.solve.free);
    }
    for pos in [Pos::Start, Pos::End, Pos::Mid] {
        assert!(is_free(&s, a, pos), "arc {pos:?}: {:?}", s.solve.free);
    }
    assert!(is_free(&s, c, Pos::Mid));
    assert!(is_free(&s, p, Pos::Start));
}

/// `WeightsKept`: a rational B-spline whose weights include a 1 keeps
/// them when solved, and when dragged.
#[test]
fn a_rational_splines_weights_are_kept_by_a_solve_and_by_a_drag() {
    let mut b = Builder::default();
    let g = Geometry::BSpline {
        poles: vec![[0.0, 0.0], [10.0, 10.0], [20.0, 0.0]],
        weights: vec![2.0, 1.0, 2.0],
        knots: vec![0.0, 1.0],
        multiplicities: vec![3, 3],
        degree: 2,
        periodic: false,
    };
    let sp = b.geo(g, false);
    let mut s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert_eq!(weights_of(geo(&s, sp)), vec![2.0, 1.0, 2.0]);
    let mut solver = Solver::new();
    solve_with(&mut solver, &mut s, None);
    for k in 0..20 {
        drag_with(
            &mut solver,
            &mut s,
            GeoId(sp),
            Pos::End,
            [20.0 + k as f64, 0.5 * k as f64],
            &[],
            None,
        );
        for (w, want) in weights_of(geo(&s, sp)).iter().zip([2.0, 1.0, 2.0]) {
            assert!(near(*w, want, 1e-12), "step {k}: weight {w} for {want}");
        }
    }
}

/// `TestSketchRedundant`: a rectangle's corners joined; Horizontal twice
/// is redundant, and the sketch still solves, level, the second named.
#[test]
fn a_redundant_relation_still_solves_and_names_the_newer() {
    let corners = [[0.0, 0.0], [20.0, 0.5], [20.0, 10.0], [0.0, 10.0]];
    let mut b = Builder::default();
    let l: Vec<i32> = (0..4)
        .map(|i| b.line(corners[i], corners[(i + 1) % 4]))
        .collect();
    for i in 0..4 {
        b.r2(
            K::Coincident,
            at(l[i], Pos::End),
            at(l[(i + 1) % 4], Pos::Start),
        );
    }
    b.r1(K::Horizontal, edge(l[0]));
    let again = b.r1(K::Horizontal, edge(l[0]));
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Redundant, "{:?}", s.solve);
    assert_eq!(ids(&s.solve.redundant), vec![again]);
    let (a, e) = ends(geo(&s, l[0]));
    assert!(near(a[1], e[1], 1e-9), "level all the same");
}

/// `test_a_conflicting_constraint_still_fails`: Horizontal and Vertical
/// on one line can only be met by a line of no length, which no sketch
/// wants: the pair conflicts and the line stays as drawn.
#[test]
fn horizontal_and_vertical_on_one_line_conflict_and_leave_it_as_drawn() {
    let corners = [[0.0, 0.0], [20.0, 0.5], [20.0, 10.0], [0.0, 10.0]];
    let mut b = Builder::default();
    let l: Vec<i32> = (0..4)
        .map(|i| b.line(corners[i], corners[(i + 1) % 4]))
        .collect();
    for i in 0..4 {
        b.r2(
            K::Coincident,
            at(l[i], Pos::End),
            at(l[(i + 1) % 4], Pos::Start),
        );
    }
    b.r1(K::Horizontal, edge(l[0]));
    let v = b.r1(K::Vertical, edge(l[0]));
    let before = b.s.clone();
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Conflicting, "{:?}", s.solve);
    assert!(ids(&s.solve.conflicting).contains(&v));
    assert_eq!(off(&s, &before), 0.0, "a conflicting sketch stays as drawn");
}

/// The gtest `tangentBSplineAndArc`: a point on an arc and on a cubic
/// B-spline, the two tangent there (an angle of pi via the point): solved,
/// the point on both, the tangents parallel to 0.5 percent.
#[test]
fn a_spline_and_an_arc_tangent_through_a_point_on_both() {
    let mut b = Builder::default();
    let arc = b.arc([0.0, 0.0], 5.0, 0.0, FRAC_PI_2);
    let poles = vec![
        [0.0, 10.0],
        [0.0, 6.0],
        [6.0, 0.5],
        [16.0, 0.5],
        [16.0, -10.0],
    ];
    let sp = b.geo(
        Geometry::BSpline {
            poles,
            weights: vec![],
            knots: vec![0.0, 1.0, 2.0],
            multiplicities: vec![4, 1, 4],
            degree: 3,
            periodic: false,
        },
        false,
    );
    let pt = b.point([3.5, 3.5]);
    b.r2(K::PointOnCurve, at(pt, Pos::Start), edge(arc));
    b.rel(
        K::Tangent,
        edge(sp),
        Some(edge(arc)),
        Some(at(pt, Pos::Start)),
        None,
    );
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert_met(&s, 1e-8);
    let p = point_of(&s, pt, Pos::Start);
    let c = centre(geo(&s, arc));
    assert!(near(dist(p, c), radius(geo(&s, arc)), 1e-9), "on the arc");
    // on the spline: its nearest point is p
    let mut best = f64::MAX;
    let mut at_u = 0.0;
    for k in 0..=4000 {
        let u = 2.0 * k as f64 / 4000.0;
        let q = corpus::spline_point(geo(&s, sp), u);
        let d = dist(p, q);
        if d < best {
            best = d;
            at_u = u;
        }
    }
    assert!(best < 1e-3, "on the spline: {best} at {at_u}");
    // the spline's tangent there is square to the radius
    let h = 1e-6;
    let q0 = corpus::spline_point(geo(&s, sp), (at_u - h).max(0.0));
    let q1 = corpus::spline_point(geo(&s, sp), (at_u + h).min(2.0));
    let t = [q1[0] - q0[0], q1[1] - q0[1]];
    let r = [p[0] - c[0], p[1] - c[1]];
    let cos = (r[0] * t[0] + r[1] * t[1]) / (dist(p, c) * t[0].hypot(t[1]));
    assert!(cos.abs() < 0.005, "tangent: {cos}");
}

fn spline_cubic(poles: &[P]) -> Geometry {
    corpus::spline(poles, 3)
}

/// `TestSketchCurvature`: two B-splines end to start, equal curvature
/// (G2): joined, tangent, equal curvature on the same side; four freedoms
/// taken, nothing redundant.
#[test]
fn equal_curvature_joins_two_splines_end_to_start() {
    let mut b = Builder::default();
    let a = b.geo(
        spline_cubic(&[[0.0, 0.0], [10.0, 20.0], [30.0, 25.0], [40.0, 10.0]]),
        false,
    );
    corpus::show_control_points(&mut b, a);
    let c = b.geo(
        spline_cubic(&[[42.0, 8.0], [50.0, 0.0], [65.0, -5.0], [80.0, 10.0]]),
        false,
    );
    corpus::show_control_points(&mut b, c);
    let free = solved(&b).solve.dof;
    let k = b.r2(K::Curvature, at(a, Pos::End), at(c, Pos::Start));
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert_eq!(
        s.solve.dof,
        free - 4,
        "joined (2), tangent (1), curvature (1)"
    );
    assert!(s.solve.redundant.is_empty());
    let _ = k;
    let (pa, pc) = (
        corpus::spline_point(geo(&s, a), 1.0),
        corpus::spline_point(geo(&s, c), 0.0),
    );
    assert!(dist(pa, pc) < 1e-7, "joined");
    let (ka, kc) = (
        corpus::end_curvature(geo(&s, a), true),
        corpus::end_curvature(geo(&s, c), false),
    );
    assert!(near(ka, kc, 1e-7), "curvature {ka} and {kc}");
}

/// `test_a_b_spline_and_a_line`, `_and_an_arc`, `_end_to_end` and
/// `test_two_lines_take_none`.
#[test]
fn equal_curvature_with_a_line_an_arc_and_end_to_end_and_not_two_lines() {
    // a spline from a line: its curvature there none
    let mut b = Builder::default();
    let l = b.line([-20.0, 0.0], [0.0, 0.0]);
    let sp = b.geo(
        spline_cubic(&[[1.0, 1.0], [10.0, 2.0], [20.0, 10.0], [25.0, 20.0]]),
        false,
    );
    corpus::show_control_points(&mut b, sp);
    b.r2(K::Curvature, at(l, Pos::End), at(sp, Pos::Start));
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert!(corpus::end_curvature(geo(&s, sp), false).abs() < 1e-9);
    assert!(
        dist(
            point_of(&s, l, Pos::End),
            corpus::spline_point(geo(&s, sp), 0.0)
        ) < 1e-7
    );
    // an arc of radius 10: the spline leaves it with curvature 1/10
    let mut b = Builder::default();
    let arc = b.arc([0.0, 0.0], 10.0, 0.0, FRAC_PI_2);
    let sp = b.geo(
        spline_cubic(&[[-1.0, 10.5], [-8.0, 11.0], [-15.0, 6.0], [-20.0, 0.0]]),
        false,
    );
    corpus::show_control_points(&mut b, sp);
    b.r2(K::Curvature, at(arc, Pos::End), at(sp, Pos::Start));
    b.dim(K::Radius, edge(arc), None, 10.0);
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    let k = corpus::end_curvature(geo(&s, sp), false);
    assert!(near(k.abs(), 0.1, 1e-7), "curvature {k}");
    // end to end
    let mut b = Builder::default();
    let a = b.geo(
        spline_cubic(&[[0.0, 0.0], [10.0, 20.0], [30.0, 25.0], [40.0, 10.0]]),
        false,
    );
    corpus::show_control_points(&mut b, a);
    let c = b.geo(
        spline_cubic(&[[80.0, 10.0], [65.0, -5.0], [50.0, 0.0], [41.0, 9.0]]),
        false,
    );
    corpus::show_control_points(&mut b, c);
    b.r2(K::Curvature, at(a, Pos::End), at(c, Pos::End));
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    let (ka, kc) = (
        corpus::end_curvature(geo(&s, a), true),
        corpus::end_curvature(geo(&s, c), true),
    );
    assert!(near(ka.abs(), kc.abs(), 1e-7), "{ka} {kc}");
    // two lines have none to hold: the relation is malformed
    let mut b = Builder::default();
    let l0 = b.line([0.0, 0.0], [10.0, 0.0]);
    let l1 = b.line([10.0, 0.0], [20.0, 1.0]);
    let k = b.r2(K::Curvature, at(l0, Pos::End), at(l1, Pos::Start));
    let s = solved(&b);
    assert_eq!(ids(&s.solve.malformed), vec![k], "{:?}", s.solve);
    assert_ne!(s.solve.status, SolveStatus::Ok);
}

/// `TestSketchEqualBSpline`: Equal between two splines of one make, one of
/// them external, holds the copy to the original's poles and weights;
/// between two free ones, or ones of different makes, it is refused.
#[test]
fn equal_splines_follow_the_external_and_are_refused_otherwise() {
    let poles = [
        [0.0, 0.0],
        [5.0, 10.0],
        [10.0, 12.0],
        [15.0, 8.0],
        [20.0, 0.0],
    ];
    let make = |poles: &[P], w: Vec<f64>| Geometry::BSpline {
        poles: poles.to_vec(),
        weights: w,
        knots: vec![0.0, 0.5, 1.0],
        multiplicities: vec![4, 1, 4],
        degree: 3,
        periodic: false,
    };
    let weights = vec![1.0, 2.0, 0.5, 1.0, 1.0];
    let mut b = Builder::default();
    let ext = b.external(make(&poles, weights.clone()));
    let off_poles: Vec<P> = poles.iter().map(|p| [p[0] + 3.0, p[1] + 4.0]).collect();
    let copy = b.geo(make(&off_poles, weights.clone()), true);
    b.r2(K::Equal, edge(copy), edge(ext));
    let s = solved(&b);
    assert_solved(&s);
    assert_eq!(s.solve.dof, 0, "held whole");
    for (p, q) in poles_of(geo(&s, copy)).iter().zip(poles) {
        assert!(dist(*p, q) < 1e-9, "{p:?} {q:?}");
    }
    for (w, v) in weights_of(geo(&s, copy)).iter().zip(&weights) {
        assert!(near(*w, *v, 1e-9));
    }
    // two free splines
    let mut b = Builder::default();
    let a = b.geo(make(&poles, weights.clone()), false);
    let c = b.geo(make(&off_poles, vec![]), false);
    let k = b.r2(K::Equal, edge(a), edge(c));
    let s = solved(&b);
    assert_eq!(ids(&s.solve.malformed), vec![k], "{:?}", s.solve);
    assert_ne!(s.solve.status, SolveStatus::Ok);
    // different makes: four poles against the external's five
    let mut b = Builder::default();
    let ext = b.external(make(&poles, weights));
    let other = b.geo(
        corpus::spline(&[[0.0, 30.0], [5.0, 40.0], [10.0, 40.0], [20.0, 30.0]], 3),
        true,
    );
    let before = b.s.clone();
    let k = b.r2(K::Equal, edge(other), edge(ext));
    let s = solved(&b);
    assert_eq!(ids(&s.solve.malformed), vec![k], "{:?}", s.solve);
    assert_eq!(off(&s, &before), 0.0);
    let _ = PI;
}
