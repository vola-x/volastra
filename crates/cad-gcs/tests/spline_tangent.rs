//! A spline's end made tangent to a curve it lies on, the model's or
//! another sketch's: held on the curve along its length
//! (a tangent by the spline's end and the curve's edge), or held to a
//! point on the curve, a vertex of the model at the curve's end or along
//! it, and tangent via its own end (a tangent by the two edges and the
//! spline's end), with no row too many and no freedom left: against a
//! line, an arc, a circle, an ellipse and a B-spline anywhere along it.

mod common;

use common::*;

fn unit(v: P) -> P {
    let l = v[0].hypot(v[1]);
    [v[0] / l, v[1] / l]
}

fn turned(v: P, a: f64) -> P {
    let (s, c) = a.sin_cos();
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c]
}

fn plus(a: P, b: P, k: f64) -> P {
    [a[0] + b[0] * k, a[1] + b[1] * k]
}

/// The parameter of a B-spline's point nearest `p`: the nearest of a
/// thousand samples, refined by thirds.
fn nearest_parameter(g: &Geometry, p: P) -> f64 {
    let Geometry::BSpline { knots, .. } = g else {
        panic!("a B-spline: {g:?}")
    };
    let (u0, u1) = (*knots.first().unwrap(), *knots.last().unwrap());
    let n = 1000;
    let at = |k: usize| u0 + (u1 - u0) * k as f64 / n as f64;
    let best = (0..=n)
        .min_by(|&a, &b| {
            dist(p, corpus::spline_point(g, at(a)))
                .total_cmp(&dist(p, corpus::spline_point(g, at(b))))
        })
        .unwrap();
    let (mut lo, mut hi) = (at(best.saturating_sub(1)), at((best + 1).min(n)));
    for _ in 0..80 {
        let (m1, m2) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
        if dist(p, corpus::spline_point(g, m1)) < dist(p, corpus::spline_point(g, m2)) {
            hi = m2;
        } else {
            lo = m1;
        }
    }
    0.5 * (lo + hi)
}

/// How far `p` is from curve `g`, and the curve's direction (a unit) at
/// its point nearest `p`.
fn seen_from(g: &Geometry, p: P) -> (f64, P) {
    match *g {
        Geometry::Line { start, end } => {
            let d = unit([end[0] - start[0], end[1] - start[1]]);
            let off = [p[0] - start[0], p[1] - start[1]];
            ((off[0] * d[1] - off[1] * d[0]).abs(), d)
        }
        Geometry::Circle { center, radius } | Geometry::Arc { center, radius, .. } => {
            let r = [p[0] - center[0], p[1] - center[1]];
            ((dist(p, center) - radius).abs(), unit([-r[1], r[0]]))
        }
        Geometry::Ellipse {
            center,
            major_radius: a,
            minor_radius: b,
            angle,
        } => {
            // in the ellipse's own frame, by its parameter nearest
            let q = turned([p[0] - center[0], p[1] - center[1]], -angle);
            let mut t = q[1].atan2(q[0]);
            for _ in 0..60 {
                let (s, c) = t.sin_cos();
                let e = [a * c - q[0], b * s - q[1]];
                let d1 = [-a * s, b * c];
                let d2 = [-a * c, -b * s];
                let f = e[0] * d1[0] + e[1] * d1[1];
                let df = d1[0] * d1[0] + d1[1] * d1[1] + e[0] * d2[0] + e[1] * d2[1];
                t -= f / df;
            }
            let (s, c) = t.sin_cos();
            let on = turned([a * c, b * s], angle);
            let off = dist(p, [center[0] + on[0], center[1] + on[1]]);
            (off, unit(turned([-a * s, b * c], angle)))
        }
        Geometry::BSpline { ref knots, .. } => {
            let u = nearest_parameter(g, p);
            let (u0, u1) = (*knots.first().unwrap(), *knots.last().unwrap());
            let h = 1e-5 * (u1 - u0);
            let f = |u: f64| corpus::spline_point(g, u);
            // second order: central inside, one-sided at an end
            let slope = |k: usize| {
                if u - 2.0 * h < u0 {
                    (-3.0 * f(u)[k] + 4.0 * f(u + h)[k] - f(u + 2.0 * h)[k]) / (2.0 * h)
                } else if u + 2.0 * h > u1 {
                    (3.0 * f(u)[k] - 4.0 * f(u - h)[k] + f(u - 2.0 * h)[k]) / (2.0 * h)
                } else {
                    (f(u + h)[k] - f(u - h)[k]) / (2.0 * h)
                }
            };
            (dist(p, f(u)), unit([slope(0), slope(1)]))
        }
        _ => panic!("a curve: {g:?}"),
    }
}

/// Each curve a spline's end meets, with a point on it along its length
/// and its end (where it has one).
fn curves() -> Vec<(&'static str, Geometry, P, Option<P>)> {
    let arc_at = |c: P, r: f64, t: f64| [c[0] + r * t.cos(), c[1] + r * t.sin()];
    let (ec, ea, eb, eang, et) = ([20.0, -5.0], 30.0, 15.0, 0.3_f64, 1.2_f64);
    let on_ellipse = plus(ec, turned([ea * et.cos(), eb * et.sin()], eang), 1.0);
    let spline = corpus::spline(&[[0.0, 0.0], [12.0, 18.0], [28.0, -6.0], [44.0, 12.0]], 3);
    vec![
        (
            "line",
            Geometry::Line {
                start: [0.0, 0.0],
                end: [40.0, 10.0],
            },
            [24.0, 6.0],
            Some([40.0, 10.0]),
        ),
        (
            "arc",
            Geometry::Arc {
                center: [20.0, -10.0],
                radius: 25.0,
                start_angle: 0.3,
                end_angle: 2.2,
            },
            arc_at([20.0, -10.0], 25.0, 1.1),
            Some(arc_at([20.0, -10.0], 25.0, 2.2)),
        ),
        (
            "circle",
            Geometry::Circle {
                center: [20.0, -10.0],
                radius: 25.0,
            },
            arc_at([20.0, -10.0], 25.0, 1.4),
            None,
        ),
        (
            "ellipse",
            Geometry::Ellipse {
                center: ec,
                major_radius: ea,
                minor_radius: eb,
                angle: eang,
            },
            on_ellipse,
            None,
        ),
        (
            "B-spline",
            spline.clone(),
            corpus::spline_point(&spline, 0.45),
            Some(corpus::spline_point(&spline, 1.0)),
        ),
    ]
}

/// A spline of four control points ending a hair from `p`, its end leg
/// a third of a right angle off `along`.
fn spline_to(b: &mut Builder, p: P, along: P) -> i32 {
    let d = turned(along, 0.5);
    let n = [-d[1], d[0]];
    let poles = [
        plus(p, d, -36.0),
        plus(plus(p, d, -24.0), n, 5.0),
        plus(p, d, -12.0),
        [p[0] + 0.3, p[1] - 0.2],
    ];
    b.geo(corpus::spline(&poles, 3), false)
}

/// The spline's end, and whether its end leg runs along the curve there.
fn meets_tangent(s: &SketchState, spline: i32, curve: &Geometry) -> (P, f64, f64) {
    let poles = poles_of(geo(s, spline));
    let end = poles[poles.len() - 1];
    let leg = unit([
        end[0] - poles[poles.len() - 2][0],
        end[1] - poles[poles.len() - 2][1],
    ]);
    let (off, along) = seen_from(curve, end);
    (end, off, (leg[0] * along[1] - leg[1] * along[0]).abs())
}

/// The spline's end onto the model's curve along its length: on it and
/// tangent there, one freedom for each.
#[test]
fn a_splines_end_goes_onto_a_curve_along_its_length_tangent() {
    for (name, curve, p, _) in curves() {
        let mut b = Builder::default();
        let c = b.external(curve.clone());
        let (_, along) = seen_from(&curve, p);
        let sp = spline_to(&mut b, p, along);
        b.r2(K::Tangent, at(sp, Pos::End), edge(c));
        let s = solved(&b);
        assert_eq!(s.solve.status, SolveStatus::Ok, "{name}: {:?}", s.solve);
        assert_eq!(s.solve.dof, 8 - 2, "{name}");
        assert_met(&s, 1e-8);
        let (_, off, cross) = meets_tangent(&s, sp, &curve);
        assert!(off < 1e-7, "{name}: the end {off:e} off the curve");
        assert!(cross < 1e-7, "{name}: the end leg {cross:e} off tangent");
    }
}

/// The spline's end held to a vertex of the model on the curve, along
/// it or at its end, and tangent via its own end: no row too many (the
/// vertex puts the end on the curve, so a tangent that held it there too
/// would be redundant), the end at the vertex and tangent there. A
/// vertex a hair past a B-spline's end, as a model's vertex may be, takes
/// the end's direction.
#[test]
fn a_splines_end_held_to_a_vertex_on_a_curve_is_tangent_there() {
    for (name, curve, p, end) in curves() {
        let past = match (&curve, end) {
            (Geometry::BSpline { poles, .. }, Some(e)) => {
                let n = poles.len();
                let leg = unit([
                    poles[n - 1][0] - poles[n - 2][0],
                    poles[n - 1][1] - poles[n - 2][1],
                ]);
                Some(plus(e, leg, 2e-6))
            }
            _ => None,
        };
        for (place, v) in [
            ("along", Some(p)),
            ("at its end", end),
            ("a hair past its end", past),
        ] {
            let Some(v) = v else {
                continue;
            };
            let mut b = Builder::default();
            let c = b.external(curve.clone());
            let vertex = b.external(Geometry::Point { at: v });
            let (_, along) = seen_from(&curve, v);
            let sp = spline_to(&mut b, v, along);
            b.r2(K::Coincident, at(sp, Pos::End), at(vertex, Pos::Start));
            b.rel(
                K::Tangent,
                edge(sp),
                Some(edge(c)),
                Some(at(sp, Pos::End)),
                None,
            );
            let s = solved(&b);
            let what = format!("{name}, {place}");
            assert_eq!(s.solve.status, SolveStatus::Ok, "{what}: {:?}", s.solve);
            assert_eq!(s.solve.dof, 8 - 3, "{what}");
            assert_met(&s, 1e-8);
            let (at_end, off, cross) = meets_tangent(&s, sp, &curve);
            assert!(dist(at_end, v) < 1e-9, "{what}: the end left the vertex");
            assert!(off < 1e-5, "{what}: the end {off:e} off the curve");
            assert!(cross < 1e-7, "{what}: the end leg {cross:e} off tangent");
        }
    }
}

/// Of two splines of the sketch's own, the first's end held on the
/// second (along it, by a tangent of its end and the second's edge) and
/// the second free: both move until they meet tangent.
#[test]
fn a_splines_end_tangent_to_its_own_spline_along_it() {
    let mut b = Builder::default();
    let other = corpus::spline(&[[0.0, 0.0], [12.0, 18.0], [28.0, -6.0], [44.0, 12.0]], 3);
    let c = b.geo(other.clone(), false);
    let p = corpus::spline_point(&other, 0.6);
    let (_, along) = seen_from(&other, p);
    let sp = spline_to(&mut b, p, along);
    b.r2(K::Tangent, at(sp, Pos::End), edge(c));
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert_eq!(s.solve.dof, 16 - 2);
    assert_met(&s, 1e-8);
    let (_, off, cross) = meets_tangent(&s, sp, geo(&s, c));
    assert!(
        off < 1e-7 && cross < 1e-7,
        "{off:e} off, {cross:e} off tangent"
    );
}
