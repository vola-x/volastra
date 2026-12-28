//! One hard sketch taken through everything a solve says: the standard
//! for the test writers. A cam: a large arc
//! round the origin, a small one at its nose, and two lines tangent to
//! both, end to end all round, a hole concentric with the large arc. It
//! is built round a solution worked out here (the circles' outer common
//! tangents), drawn off it by noise, and then:
//!
//! - solved: fully defined, back on the solution, every relation met;
//! - with the nose's distance left out: one freedom, and what it moves;
//! - dragged so: the nose follows the pointer, the rest holds;
//! - with a relation the others imply: redundant, that one named;
//! - with a dimension contradicting another: both named, nothing moved.
//!
//! Each check says what it is for; a new family in `corpus.rs` is tested
//! against FreeCAD there, and a sketch like this one is tested here.

use cad_gcs::corpus::{self, Builder, Rng, at, edge, origin};
use cad_protocol::sketch::{
    ConstraintId, ConstraintKind as K, GeoId, GeoRef, Geometry, PointPos as Pos, SketchState,
    SolveStatus,
};

const R: f64 = 20.0;
const NOSE: f64 = 3.0;
const D: f64 = 45.0;

/// The cam as built, every relation holding, and its relations' indices.
struct Cam {
    built: Builder,
    big: i32,
    nose: i32,
    lower: i32,
    hole: i32,
    /// The nose's distance from the origin.
    reach: u32,
    /// The nose's radius.
    nose_radius: u32,
}

fn cam() -> Cam {
    // the outer common tangents touch the large circle at +-phi
    let phi = ((R - NOSE) / D).acos();
    let (c, s) = (phi.cos(), phi.sin());
    let mut b = Builder::default();
    // counter-clockwise: the large arc round the back, from the upper
    // tangent point to the lower; the nose round the front
    let big = b.arc([0.0, 0.0], R, phi, std::f64::consts::TAU - phi);
    let lower = b.line([R * c, -R * s], [D + NOSE * c, -NOSE * s]);
    let nose = b.arc([D, 0.0], NOSE, -phi, phi);
    let upper = b.line([D + NOSE * c, NOSE * s], [R * c, R * s]);
    let hole = b.circle([0.0, 0.0], 5.0);
    b.r2(K::Coincident, at(big, Pos::Mid), origin());
    b.dim(K::Radius, edge(big), None, R);
    b.r2(K::Tangent, at(big, Pos::End), at(lower, Pos::Start));
    b.r2(K::Tangent, at(lower, Pos::End), at(nose, Pos::Start));
    b.r2(K::Tangent, at(nose, Pos::End), at(upper, Pos::Start));
    b.r2(K::Tangent, at(upper, Pos::End), at(big, Pos::Start));
    let nose_radius = b.dim(K::Radius, edge(nose), None, NOSE);
    let reach = b.dim(K::DistanceX, origin(), Some(at(nose, Pos::Mid)), D);
    b.dim(K::DistanceY, origin(), Some(at(nose, Pos::Mid)), 0.0);
    b.r2(K::Concentric, edge(hole), edge(big));
    b.dim(K::Diameter, edge(hole), None, 10.0);
    Cam {
        built: b,
        big,
        nose,
        lower,
        hole,
        reach,
        nose_radius,
    }
}

/// The cam drawn off its solution, as a user's drawing is.
fn drawn(b: &Builder) -> SketchState {
    let mut s = b.s.clone();
    let mut rng = Rng::new(7);
    for item in &mut s.geometry {
        item.geometry = corpus::jitter(&item.geometry, 0.4, &mut rng);
    }
    s
}

fn off(a: &SketchState, b: &SketchState) -> f64 {
    a.geometry
        .iter()
        .zip(&b.geometry)
        .map(|(x, y)| corpus::curve_distance(&x.geometry, &y.geometry).unwrap_or(f64::INFINITY))
        .fold(0.0, f64::max)
}

fn ids(v: &[ConstraintId]) -> Vec<u32> {
    v.iter().map(|c| c.0).collect()
}

fn has(free: &[GeoRef], geo: i32, pos: Pos) -> bool {
    free.iter().any(|g| g.geo == GeoId(geo) && g.pos == pos)
}

#[test]
fn a_cam_solves_and_says_what_holds_it() {
    let cam = cam();
    // the solution is one: every relation holds at it, as built
    assert!(corpus::worst_residual(&cam.built.s) < 1e-12);

    // drawn off and solved: fully defined, back on the solution
    let mut s = drawn(&cam.built);
    assert!(
        off(&s, &cam.built.s) > 0.1,
        "the drawing is off the solution"
    );
    cad_gcs::solve(&mut s);
    assert_eq!(s.solve.status, SolveStatus::Ok);
    assert_eq!(s.solve.dof, 0);
    assert!(s.solve.free.is_empty(), "nothing free: {:?}", s.solve.free);
    assert!(corpus::worst_residual(&s) < 1e-10);
    assert!(off(&s, &cam.built.s) < 1e-9, "back on the solution");
    // the arcs keep their way round: counter-clockwise, start to end
    let Geometry::Arc {
        start_angle,
        end_angle,
        ..
    } = s.geometry[cam.big as usize].geometry
    else {
        panic!("the large arc is an arc")
    };
    assert!(end_angle > start_angle);

    // the nose's distance left out: one freedom, the nose sliding along
    // the axis and the tangent points with it; the large arc's centre
    // and the hole stay put
    let mut under = cam.built.s.clone();
    under.constraints.remove(cam.reach as usize);
    for (i, c) in under.constraints.iter_mut().enumerate() {
        c.id = ConstraintId(i as u32);
    }
    let mut u = under.clone();
    cad_gcs::solve(&mut u);
    assert_eq!(u.solve.status, SolveStatus::Ok);
    assert_eq!(u.solve.dof, 1);
    let free = &u.solve.free;
    assert!(has(free, cam.nose, Pos::Mid), "the nose moves: {free:?}");
    assert!(has(free, cam.lower, Pos::Start), "the tangent points move");
    assert!(has(free, cam.big, Pos::End));
    assert!(
        !has(free, cam.big, Pos::Mid),
        "the large arc's centre does not"
    );
    assert!(!has(free, cam.hole, Pos::Mid), "nor the hole");

    // dragged: the nose's centre follows the pointer along the axis, every
    // relation kept
    let mut solver = cad_gcs::Solver::new();
    cad_gcs::solve_with(&mut solver, &mut u, None);
    for step in 1..=10 {
        let to = [D + step as f64, 0.5];
        cad_gcs::drag_with(
            &mut solver,
            &mut u,
            GeoId(cam.nose),
            Pos::Mid,
            to,
            &[],
            None,
        );
        assert!(
            corpus::worst_residual(&u) < 1e-9,
            "step {step} keeps the relations"
        );
    }
    let Geometry::Arc { center, .. } = u.geometry[cam.nose as usize].geometry else {
        panic!("the nose is an arc")
    };
    assert!(
        (center[0] - (D + 10.0)).abs() < 1e-6,
        "the nose followed: {center:?}"
    );
    assert!(center[1].abs() < 1e-9, "held on the axis");

    // a relation the others imply: the nose's centre on a horizontal line
    // from the origin, already on the axis; the newest is named
    let mut red = cam.built.clone();
    let ray = red.line([0.0, 0.0], [D, 0.0]);
    red.s.geometry[ray as usize].construction = true;
    red.r2(K::Coincident, at(ray, Pos::Start), origin());
    red.r2(K::Coincident, at(ray, Pos::End), at(cam.nose, Pos::Mid));
    let implied = red.r1(K::Horizontal, edge(ray));
    let mut r = drawn(&red);
    cad_gcs::solve(&mut r);
    assert_eq!(r.solve.status, SolveStatus::Redundant);
    assert_eq!(r.solve.dof, 0);
    assert_eq!(ids(&r.solve.redundant), vec![implied]);
    assert!(off(&r, &red.s) < 1e-9, "solved all the same");

    // a dimension contradicting another: both named, nothing moved
    let mut con = cam.built.clone();
    let second = con.dim(K::Diameter, edge(cam.nose), None, 2.0 * NOSE + 1.0);
    let mut c = drawn(&con);
    let before = c.clone();
    cad_gcs::solve(&mut c);
    assert_eq!(c.solve.status, SolveStatus::Conflicting);
    assert_eq!(c.solve.dof, -1);
    assert_eq!(ids(&c.solve.conflicting), vec![cam.nose_radius, second]);
    assert_eq!(
        off(&c, &before),
        0.0,
        "a sketch that conflicts stays as drawn"
    );
}
