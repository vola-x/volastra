//! Drags as a hand makes them: the
//! app's `sketch.move_point` Begin, then many small Updates, then End,
//! here `drag_with` many times and a solve. Whatever the sketch:
//!
//! - no relation is added, taken away or changed by a step;
//! - the verdict is the last solve's, every step;
//! - every relation stays met;
//! - the point follows the pointer where it is free, and where it is held
//!   it goes as near as its relations let it, never jumping from one
//!   solution to another between two steps a hand apart;
//! - the end moves nothing the steps did not;
//! - a drag out and back the same way returns to where it began;
//! - a step costs a few milliseconds even on a sketch of a thousand
//!   curves (the speed gate holds it to FreeCAD).

mod common;

use cad_gcs::{Solver, drag_with, solve_with};
use common::*;
use std::f64::consts::{FRAC_PI_2, TAU};

/// A drag of `steps` equal steps along `path` (a function of 0..=1),
/// returning the geometry after each step; every step is checked to leave
/// the relations, the verdict and the relations' list as they were.
fn drag(
    s: &mut SketchState,
    solver: &mut Solver,
    geo_id: i32,
    pos: Pos,
    steps: usize,
    path: impl Fn(f64) -> P,
    along: &[GeoRef],
) -> Vec<Vec<GeometryItem>> {
    solve_with(solver, s, None);
    let verdict = s.solve.clone();
    let relations = s.constraints.clone();
    let mut out = vec![];
    for k in 1..=steps {
        let to = path(k as f64 / steps as f64);
        drag_with(solver, s, GeoId(geo_id), pos, to, along, None);
        assert_eq!(s.constraints, relations, "step {k}: the relations changed");
        assert_eq!(s.solve, verdict, "step {k}: the verdict changed");
        let r = corpus::worst_residual(s);
        assert!(r < 1e-7, "step {k}: a relation is left {r:e}");
        out.push(s.geometry.clone());
    }
    out
}

/// The largest jump of any curve between two steps.
fn jumps(frames: &[Vec<GeometryItem>], start: &SketchState) -> f64 {
    let mut worst: f64 = 0.0;
    let mut last = start.geometry.clone();
    for f in frames {
        for (a, b) in last.iter().zip(f) {
            let d = corpus::curve_distance(&a.geometry, &b.geometry).unwrap_or(f64::INFINITY);
            worst = worst.max(d);
        }
        last = f.clone();
    }
    worst
}

fn rectangle(w: f64, h: f64) -> (Builder, Vec<i32>) {
    let mut b = Builder::default();
    let c = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
    let l: Vec<i32> = (0..4).map(|i| b.line(c[i], c[(i + 1) % 4])).collect();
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
    (b, l)
}

#[test]
fn a_rectangles_corner_follows_a_circle_of_the_pointer_in_a_hundred_steps() {
    let (b, l) = rectangle(40.0, 20.0);
    let mut s = solved(&b);
    let start = s.clone();
    let mut solver = Solver::new();
    let path = |t: f64| {
        let a = TAU * t;
        [40.0 + 25.0 * a.cos() - 25.0, 20.0 + 25.0 * a.sin()]
    };
    let frames = drag(&mut s, &mut solver, l[1], Pos::End, 100, path, &[]);
    // the corner is where the pointer is, at every step
    let mut s2 = start.clone();
    let mut solver2 = Solver::new();
    solve_with(&mut solver2, &mut s2, None);
    for (k, f) in frames.iter().enumerate() {
        let t = (k + 1) as f64 / 100.0;
        s2.geometry = f.clone();
        let c = point_of(&s2, l[1], Pos::End);
        assert!(
            dist(c, path(t)) < 1e-9,
            "step {}: {c:?} for {:?}",
            k + 1,
            path(t)
        );
    }
    // a hand's step is 25 * TAU / 100 = 1.6 mm: nothing jumps more
    assert!(jumps(&frames, &start) < 2.0, "{}", jumps(&frames, &start));
    // the end keeps what the steps made
    let before = s.geometry.clone();
    solve_with(&mut solver, &mut s, None);
    let still = off(
        &s,
        &SketchState {
            geometry: before,
            ..s.clone()
        },
    );
    assert!(still < 1e-7, "the end moved {still}");
}

#[test]
fn a_drag_out_and_back_the_same_way_returns_to_where_it_began() {
    let (mut b, l) = rectangle(40.0, 20.0);
    b.dim(K::Distance, edge(l[0]), None, 40.0);
    b.dim(K::Distance, edge(l[1]), None, 20.0);
    let start = solved(&b);
    let mut s = start.clone();
    let mut solver = Solver::new();
    solve_with(&mut solver, &mut s, None);
    let out = |t: f64| [40.0 + 30.0 * t, 20.0 + 18.0 * t];
    drag(&mut s, &mut solver, l[1], Pos::End, 50, out, &[]);
    // held by both lengths it only moves; and back
    let back = |t: f64| out(1.0 - t);
    drag(&mut s, &mut solver, l[1], Pos::End, 50, back, &[]);
    assert!(off(&s, &start) < 1e-6, "{}", off(&s, &start));
}

#[test]
fn a_slots_arc_dragged_turns_the_slot_with_every_relation_met() {
    // two arcs of one radius, two tangent lines: a slot
    let (len, r) = (30.0, 6.0);
    let mut b = Builder::default();
    let a1 = b.arc([len, 0.0], r, -FRAC_PI_2, FRAC_PI_2);
    let top = b.line([len, r], [0.0, r]);
    let a0 = b.arc([0.0, 0.0], r, FRAC_PI_2, 3.0 * FRAC_PI_2);
    let bottom = b.line([0.0, -r], [len, -r]);
    b.r2(K::Tangent, at(a1, Pos::End), at(top, Pos::Start));
    b.r2(K::Tangent, at(top, Pos::End), at(a0, Pos::Start));
    b.r2(K::Tangent, at(a0, Pos::End), at(bottom, Pos::Start));
    b.r2(K::Tangent, at(bottom, Pos::End), at(a1, Pos::Start));
    b.r2(K::Equal, edge(a0), edge(a1));
    b.dim(K::Radius, edge(a0), None, r);
    b.dim(K::Distance, at(a0, Pos::Mid), Some(at(a1, Pos::Mid)), len);
    b.r2(K::Coincident, at(a0, Pos::Mid), origin());
    let mut s = solved(&b);
    assert_eq!(s.solve.dof, 1, "free to turn about the origin");
    let start = s.clone();
    let mut solver = Solver::new();
    // the far centre swept a quarter turn about the origin
    let path = |t: f64| {
        let a = FRAC_PI_2 * t;
        [len * a.cos(), len * a.sin()]
    };
    let frames = drag(&mut s, &mut solver, a1, Pos::Mid, 60, path, &[]);
    s.geometry = frames.last().unwrap().clone();
    let c = centre(geo(&s, a1));
    assert!(dist(c, [0.0, len]) < 1e-6, "{c:?}");
    // the lines stayed tangent and as long as the slot is
    assert!(near(length(geo(&s, top)), len, 1e-6));
    assert!(near(length(geo(&s, bottom)), len, 1e-6));
    assert!(jumps(&frames, &start) < 3.0);
}

#[test]
fn a_point_held_on_a_circle_goes_to_the_nearest_of_it_and_never_jumps() {
    let mut b = Builder::default();
    let c = b.circle([0.0, 0.0], 10.0);
    let p = b.point([10.0, 0.0]);
    b.r1(K::Fix, edge(c));
    b.r2(K::PointOnCurve, at(p, Pos::Start), edge(c));
    let mut s = solved(&b);
    let start = s.clone();
    let mut solver = Solver::new();
    // the pointer circles at 25, round the circle and through its middle
    let path = |t: f64| {
        let a = TAU * t;
        let rho = 25.0 * (1.0 - 2.0 * (t - 0.5).abs()) + 2.0;
        [rho * a.cos(), rho * a.sin()]
    };
    let frames = drag(&mut s, &mut solver, p, Pos::Start, 200, path, &[]);
    for (k, f) in frames.iter().enumerate() {
        let Geometry::Point { at } = f[p as usize].geometry else {
            panic!()
        };
        assert!(
            near(at[0].hypot(at[1]), 10.0, 1e-7),
            "step {}: off the circle",
            k + 1
        );
        // towards the pointer's direction (the nearest point of the
        // circle), never more than a quarter of a hand's step behind it:
        // a step stops when the pointer's pull along the circle is small
        let want = path((k + 1) as f64 / 200.0);
        let step = dist(want, path(k as f64 / 200.0));
        let rho = want[0].hypot(want[1]);
        if rho > 3.0 {
            let u = [want[0] / rho * 10.0, want[1] / rho * 10.0];
            assert!(
                dist(at, u) < 0.25 * step + 1e-6,
                "step {}: {at:?} for {u:?}",
                k + 1
            );
        }
    }
    // the pointer stops: the point settles on the nearest point of the
    // circle within a few more steps of the same
    let stop = path(1.0);
    for _ in 0..8 {
        drag_with(&mut solver, &mut s, GeoId(p), Pos::Start, stop, &[], None);
    }
    let rho = stop[0].hypot(stop[1]);
    let u = [stop[0] / rho * 10.0, stop[1] / rho * 10.0];
    assert!(dist(point_of(&s, p, Pos::Start), u) < 1e-3);
    assert!(jumps(&frames, &start) < 1.5, "{}", jumps(&frames, &start));
}

#[test]
fn a_fixed_line_is_not_dragged_and_the_rest_do_not_mind() {
    let (mut b, l) = rectangle(30.0, 10.0);
    b.r1(K::Fix, edge(l[0]));
    let mut s = solved(&b);
    let start = s.clone();
    let mut solver = Solver::new();
    let frames = drag(
        &mut s,
        &mut solver,
        l[0],
        Pos::Start,
        20,
        |t| [t * 15.0, -t * 9.0],
        &[],
    );
    assert!(
        dist(point_of(&s, l[0], Pos::Start), [0.0, 0.0]) < 1e-9,
        "it held"
    );
    assert!(
        dist(point_of(&s, l[0], Pos::End), [30.0, 0.0]) < 1e-9,
        "and its end"
    );
    assert!(jumps(&frames, &start) < 1e-6);
    // the corner above it follows as far as its sides let it: up
    let mut solver = Solver::new();
    drag(
        &mut s,
        &mut solver,
        l[2],
        Pos::Start,
        20,
        |t| [30.0 + 5.0 * t, 10.0 + 4.0 * t],
        &[],
    );
    let c = point_of(&s, l[2], Pos::Start);
    assert!(dist(c, [30.0, 14.0]) < 1e-6, "{c:?}");
}

/// `g` moved by `by`.
fn shifted(g: &Geometry, by: P) -> Geometry {
    let m = |p: P| [p[0] + by[0], p[1] + by[1]];
    match g.clone() {
        Geometry::Point { at } => Geometry::Point { at: m(at) },
        Geometry::Line { start, end } => Geometry::Line {
            start: m(start),
            end: m(end),
        },
        Geometry::Ellipse {
            center,
            major_radius,
            minor_radius,
            angle,
        } => Geometry::Ellipse {
            center: m(center),
            major_radius,
            minor_radius,
            angle,
        },
        Geometry::EllipticalArc {
            center,
            major_radius,
            minor_radius,
            angle,
            start_angle,
            end_angle,
        } => Geometry::EllipticalArc {
            center: m(center),
            major_radius,
            minor_radius,
            angle,
            start_angle,
            end_angle,
        },
        other => panic!("{other:?}"),
    }
}

/// An ellipse 15 by 8 turned 0.3 rad at (30, 20), and with `shown` its
/// axes and foci held to it (the Ellipse tool's): (the builder, the
/// ellipse, a focus).
fn ellipse(shown: bool) -> (Builder, i32, Option<i32>) {
    let (c, a, b, t) = ([30.0, 20.0], 15.0, 8.0, 0.3f64);
    let mut s = Builder::default();
    let e = s.geo(
        Geometry::Ellipse {
            center: c,
            major_radius: a,
            minor_radius: b,
            angle: t,
        },
        false,
    );
    if !shown {
        return (s, e, None);
    }
    let (u, v) = ([t.cos(), t.sin()], [-t.sin(), t.cos()]);
    let p = |k: f64, w: P| [c[0] + k * w[0], c[1] + k * w[1]];
    let f = (a * a - b * b).sqrt();
    let major = s.geo(
        Geometry::Line {
            start: p(-a, u),
            end: p(a, u),
        },
        true,
    );
    let minor = s.geo(
        Geometry::Line {
            start: p(-b, v),
            end: p(b, v),
        },
        true,
    );
    let f1 = s.geo(Geometry::Point { at: p(f, u) }, true);
    let f2 = s.geo(Geometry::Point { at: p(-f, u) }, true);
    for g in [major, minor, f1, f2] {
        s.r2(K::InternalAlignment, edge(g), edge(e));
    }
    (s, e, Some(f1))
}

/// An ellipse dragged by its centre moves whole, as a
/// circle does and FreeCAD's moves one, at every step: never turned, its
/// radii as they were, its axes and foci with it where they are shown (its
/// centre alone would leave its focus behind). An elliptical arc too.
#[test]
fn an_ellipse_dragged_by_its_centre_moves_whole_its_axes_and_foci_with_it() {
    let arc = {
        let mut b = Builder::default();
        let e = b.geo(
            Geometry::EllipticalArc {
                center: [30.0, 20.0],
                major_radius: 15.0,
                minor_radius: 8.0,
                angle: 0.3,
                start_angle: 0.2,
                end_angle: 2.5,
            },
            false,
        );
        (b, e)
    };
    let (bare, e0, _) = ellipse(false);
    let (shown, e1, _) = ellipse(true);
    for (what, b, e, pos) in [
        ("an ellipse", bare, e0, Pos::Mid),
        ("an ellipse, its axes shown", shown.clone(), e1, Pos::Mid),
        ("an ellipse, whole", shown, e1, Pos::None),
        ("an elliptical arc", arc.0, arc.1, Pos::Mid),
    ] {
        let mut s = solved(&b);
        let start = s.clone();
        let mut solver = Solver::new();
        let path = |t: f64| [30.0 + 6.0 * t, 20.0 + 6.0 * t];
        let frames = drag(&mut s, &mut solver, e, pos, 30, path, &[]);
        for (k, f) in frames.iter().enumerate() {
            let t = (k + 1) as f64 / 30.0;
            for (g0, g1) in start.geometry.iter().zip(f) {
                let want = shifted(&g0.geometry, [6.0 * t, 6.0 * t]);
                let off = corpus::curve_distance(&want, &g1.geometry).unwrap();
                assert!(
                    off < 1e-7,
                    "{what}, step {}: {:?} is {off} off {want:?}",
                    k + 1,
                    g1.geometry
                );
            }
        }
    }
}

/// An ellipse that cannot move whole (a focus fixed) still goes where its
/// centre is dragged, as FreeCAD's does, turning about the focus held:
/// every relation met, nothing jumping.
#[test]
fn an_ellipse_held_by_a_focus_follows_its_centre_as_far_as_it_can() {
    let (mut b, e, f1) = ellipse(true);
    let f1 = f1.unwrap();
    b.r1(K::Fix, edge(f1));
    let mut s = solved(&b);
    let start = s.clone();
    let focus = point_of(&s, f1, Pos::Start);
    let mut solver = Solver::new();
    let path = |t: f64| [30.0 - 4.0 * t, 20.0 + 3.0 * t];
    let frames = drag(&mut s, &mut solver, e, Pos::Mid, 20, path, &[]);
    assert!(
        dist(centre(geo(&s, e)), [26.0, 23.0]) < 1e-6,
        "{:?}",
        geo(&s, e)
    );
    assert!(dist(point_of(&s, f1, Pos::Start), focus) < 1e-9, "held");
    assert!(jumps(&frames, &start) < 1.0);
    // a bare ellipse whose centre is held on the origin: its focus, which
    // no relation ties to its centre, goes no further than its centre does
    let mut b = Builder::default();
    let e = b.geo(
        Geometry::Ellipse {
            center: [0.0, 0.0],
            major_radius: 15.0,
            minor_radius: 8.0,
            angle: 0.3,
        },
        false,
    );
    b.r2(K::Coincident, at(e, Pos::Mid), origin());
    let mut s = solved(&b);
    let start = s.clone();
    let mut solver = Solver::new();
    drag(
        &mut s,
        &mut solver,
        e,
        Pos::Mid,
        10,
        |t| [5.0 * t, 4.0 * t],
        &[],
    );
    let off = corpus::curve_distance(geo(&start, e), geo(&s, e)).unwrap();
    assert!(off < 1e-9, "it stayed: {:?}", geo(&s, e));
}

#[test]
fn a_fully_defined_sketch_stays_where_it_is_however_it_is_dragged() {
    let (mut b, l) = rectangle(30.0, 10.0);
    b.dim(K::Distance, edge(l[0]), None, 30.0);
    b.dim(K::Distance, edge(l[1]), None, 10.0);
    b.dim(K::DistanceX, origin(), Some(at(l[0], Pos::Start)), 0.0);
    b.dim(K::DistanceY, origin(), Some(at(l[0], Pos::Start)), 0.0);
    let mut s = solved(&b);
    assert_eq!(s.solve.dof, 0);
    let start = s.clone();
    let mut solver = Solver::new();
    let frames = drag(
        &mut s,
        &mut solver,
        l[2],
        Pos::Start,
        30,
        |t| [30.0 + 40.0 * t, 10.0 - 25.0 * t],
        &[],
    );
    assert!(jumps(&frames, &start) < 1e-6);
    assert!(off(&s, &start) < 1e-6);
}

#[test]
fn a_sketch_with_a_conflict_or_a_malformed_relation_does_not_drag() {
    let (mut b, l) = rectangle(30.0, 10.0);
    b.dim(K::Distance, edge(l[0]), None, 30.0);
    b.dim(K::Distance, edge(l[0]), None, 32.0);
    let mut s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Conflicting);
    let start = s.clone();
    let mut solver = Solver::new();
    solve_with(&mut solver, &mut s, None);
    for k in 1..=10 {
        drag_with(
            &mut solver,
            &mut s,
            GeoId(l[1]),
            Pos::End,
            [30.0 + k as f64, 10.0],
            &[],
            None,
        );
        assert_eq!(s.solve, start.solve);
        assert_eq!(off(&s, &start), 0.0, "a conflicting sketch is not dragged");
    }
    // a drag of what is not there leaves it alone
    drag_with(
        &mut solver,
        &mut s,
        GeoId(99),
        Pos::End,
        [1.0, 1.0],
        &[],
        None,
    );
    drag_with(
        &mut solver,
        &mut s,
        GeoId(-1),
        Pos::End,
        [1.0, 1.0],
        &[],
        None,
    );
    assert_eq!(off(&s, &start), 0.0);
}

#[test]
fn a_step_of_a_thousand_millimetres_leaves_every_relation_met_and_nothing_nan() {
    let (b, l) = rectangle(40.0, 20.0);
    let mut s = solved(&b);
    let mut solver = Solver::new();
    solve_with(&mut solver, &mut s, None);
    for to in [
        [1000.0, 1000.0],
        [-1000.0, 5.0],
        [1e6, -1e6],
        [0.0, 0.0],
        [40.0, 20.0],
    ] {
        drag_with(&mut solver, &mut s, GeoId(l[1]), Pos::End, to, &[], None);
        let r = corpus::worst_residual(&s);
        assert!(r < 1e-6, "{to:?}: {r:e}");
        for g in &s.geometry {
            let (a, c) = ends(&g.geometry);
            assert!(a.iter().chain(c.iter()).all(|x| x.is_finite()), "{to:?}");
        }
    }
}

#[test]
fn several_things_dragged_together_move_as_far_as_the_one_held() {
    // two separate rectangles, the second dragged along with the first's corner
    let (mut b, l) = rectangle(20.0, 10.0);
    let c = [[50.0, 0.0], [70.0, 0.0], [70.0, 10.0], [50.0, 10.0]];
    let m: Vec<i32> = (0..4).map(|i| b.line(c[i], c[(i + 1) % 4])).collect();
    for i in 0..4 {
        b.r2(
            K::Coincident,
            at(m[i], Pos::End),
            at(m[(i + 1) % 4], Pos::Start),
        );
    }
    b.r1(K::Horizontal, edge(m[0]));
    b.r1(K::Horizontal, edge(m[2]));
    b.r1(K::Vertical, edge(m[1]));
    b.r1(K::Vertical, edge(m[3]));
    let mut s = solved(&b);
    let before = point_of(&s, m[1], Pos::End);
    let mut solver = Solver::new();
    let along = [GeoRef {
        geo: GeoId(m[1]),
        pos: Pos::End,
    }];
    drag(
        &mut s,
        &mut solver,
        l[1],
        Pos::End,
        20,
        |t| [20.0 + 9.0 * t, 10.0 + 6.0 * t],
        &along,
    );
    let after = point_of(&s, m[1], Pos::End);
    assert!(
        dist(after, [before[0] + 9.0, before[1] + 6.0]) < 1e-6,
        "{before:?} to {after:?}"
    );
}

/// A chain of `n` lines end to end, each joined to the next and
/// dimensioned, the first held at the origin: a hand drags the last end
/// along in `steps` steps, each timed.
fn chain_drag(n: usize, steps: usize) -> Vec<std::time::Duration> {
    let mut b = Builder::default();
    let mut last = None;
    for i in 0..n {
        let x = i as f64 * 2.0;
        let l = b.line([x, 0.0], [x + 2.0, 0.0]);
        if let Some(p) = last {
            b.r2(K::Coincident, at(p, Pos::End), at(l, Pos::Start));
        }
        b.dim(K::Distance, edge(l), None, 2.0);
        last = Some(l);
    }
    b.r2(K::Coincident, at(0, Pos::Start), origin());
    let mut s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve.status);
    let mut solver = Solver::new();
    solve_with(&mut solver, &mut s, None);
    let end = n as i32 - 1;
    let mut times = vec![];
    for k in 1..=steps {
        let to = [2.0 * n as f64 - 0.4 * k as f64, 1.0 * k as f64];
        let t0 = std::time::Instant::now();
        drag_with(&mut solver, &mut s, GeoId(end), Pos::End, to, &[], None);
        times.push(t0.elapsed());
    }
    assert!(corpus::worst_residual(&s) < 1e-6);
    times.sort();
    times
}

#[test]
fn a_step_on_a_chain_of_two_hundred_lines_is_well_inside_a_tenth_of_a_second() {
    let times = chain_drag(200, 40);
    let (median, worst) = (times[times.len() / 2], *times.last().unwrap());
    eprintln!("200 lines: median {median:?}, worst {worst:?}");
    assert!(median.as_millis() < 100, "median step {median:?}");
    assert!(worst.as_millis() < 400, "worst step {worst:?}");
}

/// The thousand-line chain: `CAD_BIG=1`.
#[test]
fn a_step_on_a_chain_of_a_thousand_lines_is_inside_a_tenth_of_a_second() {
    if std::env::var_os("CAD_BIG").is_none() {
        return;
    }
    let times = chain_drag(1000, 100);
    let (median, worst) = (times[times.len() / 2], *times.last().unwrap());
    eprintln!("1000 lines: median {median:?}, worst {worst:?}");
    assert!(median.as_millis() < 100, "median step {median:?}");
    assert!(worst.as_millis() < 500, "worst step {worst:?}");
}

/// A circle whose centre is held, or runs on a line, by its rim: it passes
/// through the pointer and its centre stays; tangent to a line, it does both.
/// Taken whole it went nowhere.
#[test]
fn a_circle_held_by_its_centre_is_dragged_by_its_rim() {
    for tangent in [false, true] {
        let mut b = Builder::default();
        let c = b.circle([0.0, 0.0], 10.0);
        if tangent {
            // the centre runs up and down the axis, the line under it held
            let l = b.line([-30.0, -10.0], [30.0, -10.0]);
            b.r1(K::Fix, edge(l));
            b.r2(K::Tangent, edge(c), edge(l));
            b.r2(K::PointOnCurve, at(c, Pos::Mid), edge(-2));
        } else {
            b.r2(K::Coincident, at(c, Pos::Mid), origin());
        }
        let mut s = solved(&b);
        let path = |t: f64| [10.0 + 8.0 * (TAU * t).sin(), 6.0 * (TAU * t).sin()];
        let mut solver = Solver::new();
        let frames = drag(&mut s, &mut solver, c, Pos::Start, 40, path, &[]);
        for (k, f) in frames.iter().enumerate() {
            let to = path((k + 1) as f64 / 40.0);
            let Geometry::Circle { center, radius } = f[c as usize].geometry else {
                panic!("{:?}", f[c as usize]);
            };
            let off = (dist(center, to) - radius).abs();
            assert!(off < 1e-5, "{tangent}, step {k}: {off} off the pointer");
            assert!(center[0].abs() < 1e-7, "{tangent}, step {k}: {center:?}");
            assert!(tangent || center[1].abs() < 1e-7, "step {k}: {center:?}");
            if k == 39 {
                assert!((radius - 10.0).abs() < 1e-4, "{tangent}: back at {radius}");
            }
        }
    }
}
