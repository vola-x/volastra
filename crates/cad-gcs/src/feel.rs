//! How a drag feels: a pointer's paths played over sketches that are mostly
//! but not fully constrained, a step a hand apart, and what a user would see
//! go wrong counted. `examples/drag_feel.rs` prints it,
//! `tests/drag_feel.rs` holds it.
//!
//! Per sketch and path:
//! - `lag`: how much nearer the pointer the point gets when the same step is
//!   asked again and again (0: a step goes all the way it can);
//! - `jump`: the furthest any curve's point moves in a step, over how far the
//!   pointer moved;
//! - `back`: steps where the point went against the pointer by more than a
//!   tenth of its step;
//! - `home`: how far from where it began the sketch is once the pointer has
//!   come back the way it went;
//! - `fail`: steps that failed or moved nothing though the pointer did, while
//!   asked again they would;
//! - `ms`: the median and the longest step.

use crate::corpus::{self, Builder, at, edge, origin};
use crate::{Solver, drag_with, solve_with};
use cad_protocol::sketch::{
    ConstraintKind as K, EntitySource, GeoId, Geometry, GeometryItem, PointPos as Pos,
    SketchEntity, SketchState, SolveStatus,
};
use std::time::Instant;

pub type P = [f64; 2];

/// A sketch, and what of it a drag takes hold of.
pub struct Scene {
    pub name: String,
    pub s: SketchState,
    pub geo: i32,
    pub pos: Pos,
}

pub fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn arc_end(c: P, r: f64, a: f64) -> P {
    [c[0] + r * a.cos(), c[1] + r * a.sin()]
}

/// Where the point at `pos` of `g` is, a curve whole by its handle.
pub fn point(g: &Geometry, pos: Pos) -> P {
    let mid = |a: P, b: P| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    match (g, pos) {
        (Geometry::Point { at }, _) => *at,
        (Geometry::Line { start, .. }, Pos::Start) => *start,
        (Geometry::Line { end, .. }, Pos::End) => *end,
        (Geometry::Line { start, end }, _) => mid(*start, *end),
        (
            Geometry::Arc {
                center,
                radius,
                start_angle,
                ..
            },
            Pos::Start,
        ) => arc_end(*center, *radius, *start_angle),
        (
            Geometry::Arc {
                center,
                radius,
                end_angle,
                ..
            },
            Pos::End,
        ) => arc_end(*center, *radius, *end_angle),
        (Geometry::Circle { center, .. }, _)
        | (Geometry::Arc { center, .. }, _)
        | (Geometry::Ellipse { center, .. }, _)
        | (Geometry::EllipticalArc { center, .. }, _) => *center,
        (Geometry::BSpline { poles, .. }, Pos::Start) => poles[0],
        (Geometry::BSpline { poles, .. }, Pos::End) => poles[poles.len() - 1],
        (Geometry::BSpline { poles, .. }, _) => {
            let n = poles.len() as f64;
            [
                poles.iter().map(|p| p[0]).sum::<f64>() / n,
                poles.iter().map(|p| p[1]).sum::<f64>() / n,
            ]
        }
    }
}

fn moved(a: &[GeometryItem], b: &[GeometryItem]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(a, b)| corpus::curve_distance(&a.geometry, &b.geometry).unwrap_or(f64::INFINITY))
        .fold(0.0, f64::max)
}

const ZIG: [P; 6] = [
    [0.0, 0.0],
    [10.0, 18.0],
    [25.0, 22.0],
    [40.0, -6.0],
    [55.0, 4.0],
    [70.0, 20.0],
];

/// A control point curve with its control points shown: the curve, and its
/// poles' circles.
fn cv(b: &mut Builder, poles: &[P]) -> (i32, Vec<i32>) {
    let c = b.geo(corpus::spline(poles, 3), false);
    let first = b.s.geometry.len() as i32;
    corpus::show_control_points(b, c);
    (c, (first..first + poles.len() as i32).collect())
}

/// The sketches: splines and what is held to them, arcs, ellipses and
/// linkages, each with a freedom or two left.
pub fn scenes() -> Vec<Scene> {
    let mut out: Vec<Scene> = vec![];
    let mut put = |name: &str, b: &Builder, geo: i32, pos: Pos| {
        out.push(Scene {
            name: name.into(),
            s: b.s.clone(),
            geo,
            pos,
        })
    };

    // a control point curve, both ends held on points
    let mut b = Builder::default();
    let (c, p) = cv(&mut b, &ZIG);
    b.r2(K::Coincident, at(c, Pos::Start), origin());
    put("cv: a middle pole", &b, p[2], Pos::Mid);
    put("cv: its free end", &b, c, Pos::End);
    // through a fixed point
    let g = b.s.geometry[c as usize].geometry.clone();
    let q = b.external(Geometry::Point {
        at: corpus::spline_point(&g, 0.45),
    });
    b.r2(K::PointOnCurve, at(q, Pos::Start), edge(c));
    put("cv through a fixed point: a pole", &b, p[2], Pos::Mid);
    put(
        "cv through a fixed point: the next pole",
        &b,
        p[3],
        Pos::Mid,
    );
    put("cv through a fixed point: its free end", &b, c, Pos::End);
    let q2 = b.external(Geometry::Point {
        at: corpus::spline_point(&g, 0.75),
    });
    b.r2(K::PointOnCurve, at(q2, Pos::Start), edge(c));
    put("cv through two fixed points: a pole", &b, p[2], Pos::Mid);
    put("cv through two fixed points: its end", &b, c, Pos::End);

    // its ends tangent to lines, as in a profile
    let mut b = Builder::default();
    let (c, p) = cv(&mut b, &ZIG);
    let l1 = b.line([-20.0, -36.0], [0.0, 0.0]);
    let l2 = b.line([70.0, 20.0], [95.0, 46.6]);
    b.r2(K::Coincident, at(l1, Pos::End), at(c, Pos::Start));
    b.r2(K::Coincident, at(l2, Pos::Start), at(c, Pos::End));
    b.r2(K::Tangent, at(l1, Pos::End), at(c, Pos::Start));
    b.r2(K::Tangent, at(l2, Pos::Start), at(c, Pos::End));
    put(
        "cv tangent to two lines: the pole by its end",
        &b,
        p[1],
        Pos::Mid,
    );
    put("cv tangent to two lines: a middle pole", &b, p[3], Pos::Mid);
    put("cv tangent to two lines: its end", &b, c, Pos::End);
    put(
        "cv tangent to two lines: a line's far end",
        &b,
        l1,
        Pos::Start,
    );
    b.measured(K::Distance, edge(l1), None);
    b.measured(K::Distance, edge(l2), None);
    b.r1(K::Fix, at(l1, Pos::Start));
    put(
        "cv, lines of set length: the pole by its end",
        &b,
        p[1],
        Pos::Mid,
    );
    put("cv, lines of set length: its end", &b, c, Pos::End);
    put(
        "cv, lines of set length: a line's far end",
        &b,
        l2,
        Pos::End,
    );
    let v = b.r1(K::Fix, edge(l1));
    put("cv, a line fixed: the pole by its end", &b, p[1], Pos::Mid);
    b.s.constraints.truncate(v as usize);
    b.measured(K::DistanceX, at(p[2], Pos::Mid), Some(at(p[3], Pos::Mid)));
    b.measured(K::DistanceY, at(p[2], Pos::Mid), Some(origin()));
    put("cv, poles dimensioned: a pole", &b, p[2], Pos::Mid);
    put(
        "cv, poles dimensioned: the pole by its end",
        &b,
        p[4],
        Pos::Mid,
    );

    // equal curvature into an arc
    let mut b = Builder::default();
    let (c, p) = cv(&mut b, &ZIG);
    let arc = b.arc([-14.0, 8.0], 16.0, 3.4, 5.76);
    b.r2(K::Coincident, at(arc, Pos::End), at(c, Pos::Start));
    b.r2(K::Tangent, at(arc, Pos::End), at(c, Pos::Start));
    b.r2(K::Curvature, at(arc, Pos::End), at(c, Pos::Start));
    put("cv curvature to an arc: a pole", &b, p[2], Pos::Mid);
    put("cv curvature to an arc: the next pole", &b, p[1], Pos::Mid);
    put(
        "cv curvature to an arc: the arc's centre",
        &b,
        arc,
        Pos::Mid,
    );
    put("cv curvature to an arc: the arc's end", &b, arc, Pos::Start);

    // a spline, a sketch point on it, dragged along it
    for held in [false, true] {
        let mut b = Builder::default();
        let c = b.geo(corpus::spline(&ZIG, 3), false);
        if held {
            b.r1(K::Fix, edge(c));
        } else {
            b.r1(K::Fix, at(c, Pos::Start));
            b.r1(K::Fix, at(c, Pos::End));
        }
        let g = b.s.geometry[c as usize].geometry.clone();
        let q = b.point(corpus::spline_point(&g, 0.5));
        b.r2(K::PointOnCurve, at(q, Pos::Start), edge(c));
        let name = if held { "fixed" } else { "loose" };
        put(&format!("{name} spline: a point on it"), &b, q, Pos::Start);
        // a line of set length from the point
        let l = b.line(corpus::spline_point(&g, 0.5), [30.0, 45.0]);
        b.r2(K::Coincident, at(l, Pos::Start), at(q, Pos::Start));
        b.measured(K::Distance, edge(l), None);
        put(
            &format!("{name} spline: a rod's end off it"),
            &b,
            l,
            Pos::End,
        );
        b.r1(K::Vertical, edge(l));
        put(
            &format!("{name} spline: an upright rod's end"),
            &b,
            l,
            Pos::End,
        );
        // tangent line touching it
        let mut b = Builder::default();
        let c = b.geo(corpus::spline(&ZIG, 3), false);
        b.r1(K::Fix, edge(c));
        let l = b.line([-5.0, 21.0], [50.0, 21.0]);
        b.r2(K::Tangent, edge(l), edge(c));
        if held {
            b.measured(K::Distance, edge(l), None);
        }
        put(
            &format!(
                "a line{} tangent to a fixed spline: its end",
                if held { " of set length" } else { "" }
            ),
            &b,
            l,
            Pos::End,
        );
    }

    // links: a crank and a rocker, a slider, one reaching out
    let mut b = Builder::default();
    let a = b.line([0.0, 0.0], [10.0, 5.0]);
    let r = b.line([10.0, 5.0], [38.0, 22.0]);
    let k = b.line([38.0, 22.0], [40.0, 0.0]);
    b.r1(K::Fix, at(a, Pos::Start));
    b.r1(K::Fix, at(k, Pos::End));
    b.r2(K::Coincident, at(a, Pos::End), at(r, Pos::Start));
    b.r2(K::Coincident, at(r, Pos::End), at(k, Pos::Start));
    for l in [a, r, k] {
        b.measured(K::Distance, edge(l), None);
    }
    put("four bars: the crank's pin", &b, a, Pos::End);
    put("four bars: the rocker's pin", &b, k, Pos::Start);
    put("four bars: the coupler", &b, r, Pos::None);
    let mut b = Builder::default();
    let a = b.line([0.0, 0.0], [12.0, 9.0]);
    let r = b.line([12.0, 9.0], [47.0, 0.0]);
    b.r2(K::Coincident, at(a, Pos::Start), origin());
    b.r2(K::Coincident, at(a, Pos::End), at(r, Pos::Start));
    b.r2(K::PointOnCurve, at(r, Pos::End), edge(-1));
    b.measured(K::Distance, edge(a), None);
    b.measured(K::Distance, edge(r), None);
    put("slider: the crank's pin", &b, a, Pos::End);
    put("slider: the slider", &b, r, Pos::End);
    let mut b = Builder::default();
    let a = b.line([0.0, 0.0], [20.0, 0.0]);
    b.r2(K::Coincident, at(a, Pos::Start), origin());
    b.measured(K::Distance, edge(a), None);
    put("one bar", &b, a, Pos::End);
    let c = b.line([20.0, 0.0], [32.0, 9.0]);
    b.r2(K::Coincident, at(a, Pos::End), at(c, Pos::Start));
    b.measured(K::Distance, edge(c), None);
    put("two bars", &b, c, Pos::End);

    // a slot, its radius set; a round between two lines
    let mut b = Builder::default();
    let half = std::f64::consts::FRAC_PI_2;
    let l1 = b.line([0.0, 5.0], [30.0, 5.0]);
    let a1 = b.arc([30.0, 0.0], 5.0, -half, half);
    let l2 = b.line([30.0, -5.0], [0.0, -5.0]);
    let a2 = b.arc([0.0, 0.0], 5.0, half, 3.0 * half);
    b.r2(K::Tangent, at(l1, Pos::End), at(a1, Pos::End));
    b.r2(K::Tangent, at(l2, Pos::Start), at(a1, Pos::Start));
    b.r2(K::Tangent, at(l2, Pos::End), at(a2, Pos::End));
    b.r2(K::Tangent, at(l1, Pos::Start), at(a2, Pos::Start));
    b.r2(K::Equal, edge(a1), edge(a2));
    put("a slot: an arc's centre", &b, a1, Pos::Mid);
    put("a slot: a side's end", &b, l1, Pos::End);
    b.measured(K::Radius, edge(a1), None);
    b.r2(K::Coincident, at(a2, Pos::Mid), origin());
    put("a slot, radius set: an arc's centre", &b, a1, Pos::Mid);
    put("a slot, radius set: a side", &b, l1, Pos::None);
    let mut b = Builder::default();
    let l1 = b.line([0.0, 0.0], [30.0, 0.0]);
    let l2 = b.line([40.0, 10.0], [40.0, 40.0]);
    let a = b.arc([30.0, 10.0], 10.0, -half, 0.0);
    b.r2(K::Tangent, at(l1, Pos::End), at(a, Pos::Start));
    b.r2(K::Tangent, at(l2, Pos::Start), at(a, Pos::End));
    b.r2(K::Coincident, at(l1, Pos::Start), origin());
    b.r1(K::Fix, at(l2, Pos::End));
    put("a round: its centre", &b, a, Pos::Mid);
    put("a round: its end", &b, a, Pos::End);
    b.measured(K::Radius, edge(a), None);
    put("a round of set radius: its centre", &b, a, Pos::Mid);
    put("a round of set radius: its end", &b, a, Pos::End);

    // an ellipse a line touches
    let mut b = Builder::default();
    let e = b.geo(
        Geometry::Ellipse {
            center: [0.0, 0.0],
            major_radius: 20.0,
            minor_radius: 9.0,
            angle: 0.3,
        },
        false,
    );
    corpus::show_ellipse_axes(&mut b, e);
    b.r2(K::Coincident, at(e, Pos::Mid), origin());
    let q = b.point([20.0 * 0.3f64.cos(), 20.0 * 0.3f64.sin()]);
    b.r2(K::PointOnCurve, at(q, Pos::Start), edge(e));
    put("a loose ellipse: a point on it", &b, q, Pos::Start);
    put("a loose ellipse: its major axis's end", &b, e + 1, Pos::End);
    b.measured(K::Distance, edge(e + 1), None);
    put("an ellipse of set length: a point on it", &b, q, Pos::Start);

    // a template put down, which moves whole whatever of it is dragged
    let mut b = Builder::default();
    let t = template(&mut b, false);
    put("a template: a corner", &b, t.corner, Pos::Start);
    put("a template: its base point", &b, t.base, Pos::Start);
    put("a template: its ellipse", &b, t.ellipse, Pos::Mid);
    put("a template: its spline's end", &b, t.spline, Pos::End);
    put("a template: its arc's end", &b, t.arc, Pos::Start);
    let rail = b.external(Geometry::Line {
        start: [-300.0, 20.0],
        end: [300.0, 80.0],
    });
    b.r2(K::PointOnCurve, at(t.corner, Pos::Start), edge(rail));
    put("a template on a rail: a corner", &b, t.corner, Pos::End);
    put("a template on a rail: its ellipse", &b, t.ellipse, Pos::Mid);
    let mut b = Builder::default();
    let t = template(&mut b, false);
    let l = b.line([35.0, 22.0], [80.0, 40.0]);
    b.r2(K::Tangent, edge(l), edge(t.circle));
    b.dim(K::Distance, edge(l), None, 48.5);
    put(
        "a template with a line tangent: a corner",
        &b,
        t.corner,
        Pos::Start,
    );
    put("a template with a line tangent: the line", &b, l, Pos::End);
    // its scale free: a point of it resizes it about its base point
    let mut b = Builder::default();
    let t = template(&mut b, true);
    put(
        "a template of free scale: a corner",
        &b,
        t.corner,
        Pos::Start,
    );
    put(
        "a template of free scale: its base point",
        &b,
        t.base,
        Pos::Start,
    );
    let l = b.line([35.0, 22.0], [80.0, 40.0]);
    b.r2(K::Tangent, edge(l), edge(t.circle));
    put(
        "a template of free scale, a line tangent: a corner",
        &b,
        t.corner,
        Pos::Start,
    );
    out
}

/// A template put down ([`template`]): its base point, and curves of it.
struct Template {
    base: i32,
    corner: i32,
    circle: i32,
    arc: i32,
    ellipse: i32,
    spline: i32,
}

/// A template of one of each kind of curve, turned and scaled.
fn template(b: &mut Builder, free_scale: bool) -> Template {
    let at = [5.0, 8.0];
    let base = b.geo(Geometry::Point { at }, true);
    let local = vec![
        Geometry::Line {
            start: [30.0, 0.0],
            end: [30.0, 20.0],
        },
        Geometry::Circle {
            center: [15.0, 10.0],
            radius: 6.0,
        },
        Geometry::Arc {
            center: [0.0, 15.0],
            radius: 5.0,
            start_angle: 0.4,
            end_angle: 2.6,
        },
        Geometry::Ellipse {
            center: [20.0, 30.0],
            major_radius: 9.0,
            minor_radius: 4.0,
            angle: 0.5,
        },
        corpus::spline(&[[0.0, 0.0], [10.0, 6.0], [20.0, -6.0], [30.0, 0.0]], 3),
    ];
    let mut e = SketchEntity {
        id: 1,
        source: EntitySource::Template {
            name: "T".into(),
            key: "t".into(),
            values: Default::default(),
        },
        rotation: 25.0,
        scale: 1.3,
        free_scale,
        local,
        bounds: [[0.0, -6.0], [30.0, 34.0]],
        base: GeoId(base),
        points: vec![],
        curves: vec![],
        lost: vec![],
    };
    for l in e.local.clone() {
        let c = b.geo(l, false);
        e.curves.push(GeoId(c));
    }
    e.place(&mut b.s.geometry);
    b.s.entities.push(e);
    let [corner, circle, arc, ellipse, spline] = [1, 2, 3, 4, 5].map(|k| base + k);
    Template {
        base,
        corner,
        circle,
        arc,
        ellipse,
        spline,
    }
}

/// The pointer's paths from `p`, each a list of where it is.
/// The pointer's ways from `p`, each out and back.
pub fn paths(p: P) -> Vec<(&'static str, Vec<P>)> {
    let go = |by: P, n: usize| -> Vec<P> {
        let out = (1..=n).map(|k| {
            let t = k as f64 / n as f64;
            [p[0] + by[0] * t, p[1] + by[1] * t]
        });
        let back = (0..n).rev().map(|k| {
            let t = k as f64 / n as f64;
            [p[0] + by[0] * t, p[1] + by[1] * t]
        });
        out.chain(back).collect()
    };
    let round = |r: f64, n: usize| -> Vec<P> {
        (1..=n)
            .map(|k| {
                let a = k as f64 / n as f64 * std::f64::consts::TAU;
                [p[0] + r * (a.cos() - 1.0), p[1] + r * a.sin()]
            })
            .collect()
    };
    vec![
        ("right", go([25.0, 3.0], 50)),
        ("up", go([-4.0, 25.0], 50)),
        ("down", go([3.0, -25.0], 50)),
        ("far", go([-160.0, 90.0], 60)),
        ("fast", go([60.0, 45.0], 5)),
        ("round", round(12.0, 90)),
    ]
}

/// What a path came to, as the module says.
#[derive(Clone, Debug, Default)]
pub struct Score {
    pub lag: f64,
    pub jump: f64,
    pub back: usize,
    pub home: f64,
    pub fail: usize,
    pub times: Vec<f64>,
}

impl Score {
    /// Whether a user would see something go wrong.
    pub fn wrong(&self) -> bool {
        self.lag > 0.05 || self.jump > 12.0 || self.back > 0 || self.fail > 0
    }
}

/// A step of a path as it was played, for who prints it.
pub struct Step<'a> {
    pub k: usize,
    pub to: P,
    pub now: P,
    pub lag: f64,
    pub jump: f64,
    pub back: bool,
    pub failed: bool,
    pub ms: f64,
    pub before: &'a [GeometryItem],
    pub after: &'a [GeometryItem],
}

/// Plays `path` over `scene`, `seen` told each step; the `lag` is worked out
/// at one step in `every`, as asking a step again is most of the time.
pub fn play(scene: &Scene, path: &[P], every: usize, seen: &mut dyn FnMut(&Step)) -> Score {
    let mut s = scene.s.clone();
    let mut solver = Solver::new();
    solve_with(&mut solver, &mut s, None);
    let start = s.geometry.clone();
    let mut score = Score::default();
    let here = |s: &SketchState| point(&s.geometry[scene.geo as usize].geometry, scene.pos);
    let mut last = here(&s);
    for (k, &to) in path.iter().enumerate() {
        let before = s.geometry.clone();
        let was = here(&s);
        let t = Instant::now();
        drag_with(
            &mut solver,
            &mut s,
            GeoId(scene.geo),
            scene.pos,
            to,
            &[],
            None,
        );
        let took = t.elapsed().as_secs_f64() * 1e3;
        score.times.push(took);
        let now = here(&s);
        let failed = s.solve.status == SolveStatus::Failed;
        s.solve.status = SolveStatus::Ok;
        // the same step again until it goes no further
        let mut more = s.clone();
        let mut again = solver.clone();
        let asked = if k % every == 0 { 8 } else { 0 };
        for _ in 0..asked {
            drag_with(
                &mut again,
                &mut more,
                GeoId(scene.geo),
                scene.pos,
                to,
                &[],
                None,
            );
        }
        let lag = (dist(now, to) - dist(here(&more), to)).max(0.0);
        let hand = dist(last, to).max(1e-9);
        let jump = moved(&before, &s.geometry) / hand;
        let d = [now[0] - was[0], now[1] - was[1]];
        let m = [to[0] - last[0], to[1] - last[1]];
        let against = d[0] * m[0] + d[1] * m[1] < -0.1 * hand * hand;
        // backwards and no nearer the pointer
        let back = against && dist(now, to) > dist(was, to) - 1e-9;
        seen(&Step {
            k,
            to,
            now,
            lag,
            jump,
            back,
            failed,
            ms: took,
            before: &before,
            after: &s.geometry,
        });
        score.lag = score.lag.max(lag);
        score.jump = score.jump.max(jump);
        score.back += usize::from(back);
        score.fail += usize::from(failed || (dist(now, was) < 1e-9 && lag > 1e-3));
        last = to;
    }
    score.home = moved(&start, &s.geometry);
    score
}
