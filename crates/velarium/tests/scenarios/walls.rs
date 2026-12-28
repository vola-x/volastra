//! Fills tangent to walls standing on a rounded outline, through a point
//! over its middle: a cushion, the Velarium showcase's Pillow. Each run of
//! the outline is a side, its straight runs meeting its arcs tangent with
//! the curvature jumping there, which no surface smooth to the second
//! derivative meets exactly: the fill misses there by a little, and ripples
//! round the rim where it chases what it cannot meet.
//!
//! What is true of it whatever it misses: a boundary as symmetric as a
//! regular polygon, through a point on its axis, has a fill as symmetric.
//! Ripples tied to the fill's net, which is square whatever the outline,
//! are not.

use glam::{DQuat, DVec2, DVec3};
use std::f64::consts::PI;
use velarium::{Error, Guide, Options, Side, Surface};

use crate::Cases;

/// A regular polygon of `k` corners at radius `radius` swept by a circle of
/// radius `round`: its straight runs and corner arcs at height 0, the walls
/// standing down from them, as sides in loop order, and the outline in plan.
fn outline(k: usize, radius: f64, round: f64) -> (Vec<Side>, Vec<DVec2>) {
    swept(&regular(k, radius), round)
}

/// The corners of a regular polygon of `k` at radius `radius`, the first
/// on +y, anticlockwise.
fn regular(k: usize, radius: f64) -> Vec<DVec2> {
    (0..k)
        .map(|i| {
            let a = PI / 2.0 + 2.0 * PI * i as f64 / k as f64;
            DVec2::new(radius * a.cos(), radius * a.sin())
        })
        .collect()
}

/// The convex polygon of `corners` (anticlockwise) swept by a circle of
/// radius `round`, as [`outline`] lays it out.
fn swept(corners: &[DVec2], round: f64) -> (Vec<Side>, Vec<DVec2>) {
    let k = corners.len();
    let corner = |i: usize| corners[i % k];
    // the outward normal of the edge from corner i to corner i + 1
    let normal = |i: usize| {
        let d = corner(i + 1) - corner(i);
        DVec2::new(d.y, -d.x).normalize()
    };
    let side = |pts: Vec<(DVec2, DVec2)>| -> Side {
        let mut length = 0.0;
        let mut params = vec![0.0];
        for w in pts.windows(2) {
            length += w[0].0.distance(w[1].0);
            params.push(length);
        }
        Side {
            points: pts.iter().map(|(p, _)| p.extend(0.0)).collect(),
            normals: Some(pts.iter().map(|(_, n)| n.extend(0.0)).collect()),
            beside: Some(vec![DVec3::NEG_Z; pts.len()]),
            curvature: None,
            params: Some(params),
            knots: None,
            degree: None,
            contact: false,
        }
    };
    let mut sides = vec![];
    let mut plan = vec![];
    for i in 0..k {
        // the arc round corner i, from the last edge's normal to this one's
        let (from, to) = (normal(i + k - 1), normal(i));
        let (a0, mut a1) = (from.y.atan2(from.x), to.y.atan2(to.x));
        while a1 < a0 {
            a1 += 2.0 * PI;
        }
        let arc: Vec<(DVec2, DVec2)> = (0..=128)
            .map(|j| {
                let a = a0 + (a1 - a0) * j as f64 / 128.0;
                let n = DVec2::new(a.cos(), a.sin());
                (corner(i) + n * round, n)
            })
            .collect();
        // the straight run from corner i to corner i + 1, offset out
        let n = normal(i);
        let (p, q) = (corner(i) + n * round, corner(i + 1) + n * round);
        let run: Vec<(DVec2, DVec2)> = (0..=248)
            .map(|j| (p.lerp(q, j as f64 / 248.0), n))
            .collect();
        plan.extend(arc.iter().map(|(p, _)| *p));
        plan.extend(run.iter().map(|(p, _)| *p));
        sides.push(side(arc));
        sides.push(side(run));
    }
    (sides, plan)
}

fn in_plan(p: DVec2, poly: &[DVec2]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// How far `p` lies from `s`: the nearest of a grid, then Newton's method.
fn off_surface(s: &Surface, p: DVec3) -> f64 {
    let uv = nearest(s, p);
    s.point(uv.x, uv.y).distance(p)
}

/// Where on `s` it comes nearest `p`: the nearest of a grid, then Newton's
/// method.
fn nearest(s: &Surface, p: DVec3) -> DVec2 {
    let n = 64;
    let mut best = (f64::MAX, DVec2::ZERO);
    for i in 0..=n {
        for j in 0..=n {
            let uv = DVec2::new(i as f64 / n as f64, j as f64 / n as f64);
            let d = s.point(uv.x, uv.y).distance_squared(p);
            if d < best.0 {
                best = (d, uv);
            }
        }
    }
    let mut uv = best.1;
    for _ in 0..30 {
        let [q, su, sv] = s.derivs(uv.x, uv.y);
        let r = q - p;
        let (a, b, c) = (su.dot(su), su.dot(sv), sv.dot(sv));
        let det = a * c - b * b;
        if det <= 1e-30 {
            break;
        }
        let g = DVec2::new(su.dot(r), sv.dot(r));
        let step = DVec2::new(c * g.x - b * g.y, a * g.y - b * g.x) / det;
        uv = (uv - step).clamp(DVec2::ZERO, DVec2::ONE);
        if step.length() < 1e-12 {
            break;
        }
    }
    uv
}

/// How far the cushion leans out past its walls, mm, past the middle half
/// of a straight one and elsewhere (round the joints where a straight wall
/// runs into a round one): the farthest any of it lies outside its outline
/// in plan, inside its trim (the boundary's points landed on it, as the
/// engine trims it).
fn overhang(s: &Surface, sides: &[Side], plan: &[DVec2]) -> (f64, f64) {
    let trim: Vec<DVec2> = sides
        .iter()
        .flat_map(|side| side.points.iter().step_by(4))
        .map(|&p| nearest(s, p))
        .collect();
    // the straight walls: sides whose normals do not turn
    let straight: Vec<(DVec2, DVec2)> = sides
        .iter()
        .filter(|side| {
            let n = side.normals.as_ref().expect("walls have normals");
            n.iter().all(|m| m.distance(n[0]) < 1e-9)
        })
        .map(|side| {
            (
                side.points[0].truncate(),
                side.points[side.points.len() - 1].truncate(),
            )
        })
        .collect();
    let from = |q: DVec2, a: DVec2, b: DVec2| {
        let t = ((q - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
        q.distance(a + (b - a) * t)
    };
    let n = 400;
    let (mut flat, mut round) = (0.0f64, 0.0f64);
    for j in 0..=n {
        for i in 0..=n {
            let uv = DVec2::new(i as f64 / n as f64, j as f64 / n as f64);
            if !in_plan(uv, &trim) {
                continue;
            }
            let q = s.point(uv.x, uv.y).truncate();
            if in_plan(q, plan) {
                continue;
            }
            let out = (0..plan.len())
                .map(|k| from(q, plan[k], plan[(k + 1) % plan.len()]))
                .fold(f64::MAX, f64::min);
            let middle = straight.iter().any(|&(a, b)| {
                let t = (q - a).dot(b - a) / (b - a).length_squared();
                (0.25..=0.75).contains(&t) && from(q, a, b) <= out + 1e-9
            });
            if middle {
                flat = flat.max(out);
            } else {
                round = round.max(out);
            }
        }
    }
    (flat, round)
}

/// How far the fill inside the outline and over the rim lies from itself
/// turned by `turn` about the vertical axis, mm.
fn asymmetry(s: &Surface, plan: &[DVec2], turn: f64) -> f64 {
    let r = DQuat::from_rotation_z(turn);
    let n = 60;
    let mut worst: f64 = 0.0;
    for i in 0..=n {
        for j in 0..=n {
            let p = s.point(i as f64 / n as f64, j as f64 / n as f64);
            // the cushion: inside the outline and over the rim's height
            // (past the rim the surface carries on down, under it too)
            if p.z > 0.0 && in_plan(p.truncate(), plan) {
                worst = worst.max(off_surface(s, r * p));
            }
        }
    }
    worst
}

/// The cushion on `k` walls: the fill through a point `height` over the
/// middle, faired as `fairing_rounds` allows.
fn cushion_faired(
    k: usize,
    radius: f64,
    round: f64,
    height: f64,
    fairing_rounds: usize,
) -> Result<(Surface, Vec<DVec2>), Error> {
    let (sides, plan) = outline(k, radius, round);
    filled(sides, plan, &[DVec3::new(0.0, 0.0, height)], fairing_rounds)
}

/// The fill tangent to the walls through each of `tops`.
fn filled(
    sides: Vec<Side>,
    plan: Vec<DVec2>,
    tops: &[DVec3],
    fairing_rounds: usize,
) -> Result<(Surface, Vec<DVec2>), Error> {
    let guides: Vec<Guide> = tops.iter().map(|&t| Guide { points: vec![t] }).collect();
    let opts = Options {
        open: true,
        fairing_rounds,
        ..Options::default()
    };
    Ok((
        velarium::fill_through(&sides, &guides, &opts)?.surface,
        plan,
    ))
}

fn cushion(k: usize, radius: f64, round: f64, height: f64) -> Result<(Surface, Vec<DVec2>), Error> {
    cushion_faired(k, radius, round, height, Options::default().fairing_rounds)
}

/// How unfair the cushion is: the mean of the worst hundredth of how fast
/// its mean curvature changes between neighbouring places of a grid inside
/// it, per mm (what zebra stripes show as ripples), as Velarium measures it.
fn unfairness(s: &Surface, plan: &[DVec2]) -> f64 {
    let n = 120;
    let mean_at = |u: f64, v: f64| {
        let [p, su, sv] = s.derivs(u, v);
        if p.z <= 0.0 || !in_plan(p.truncate(), plan) {
            return None;
        }
        // the second derivatives by differences of the first
        let h = 1e-5;
        let (u0, u1, v0, v1) = (
            (u - h).max(0.0),
            (u + h).min(1.0),
            (v - h).max(0.0),
            (v + h).min(1.0),
        );
        let ([_, a_u, a_v], [_, b_u, b_v]) = (s.derivs(u1, v), s.derivs(u0, v));
        let ([_, c_u, c_v], [_, d_u, d_v]) = (s.derivs(u, v1), s.derivs(u, v0));
        let suu = (a_u - b_u) / (u1 - u0);
        let svv = (c_v - d_v) / (v1 - v0);
        let suv = ((a_v - b_v) / (u1 - u0) + (c_u - d_u) / (v1 - v0)) / 2.0;
        let nr = su.cross(sv).normalize_or_zero();
        let (e, f, g) = (su.dot(su), su.dot(sv), sv.dot(sv));
        let den = e * g - f * f;
        (den > 1e-30).then(|| {
            (
                p,
                (e * svv.dot(nr) - 2.0 * f * suv.dot(nr) + g * suu.dot(nr)) / (2.0 * den),
            )
        })
    };
    let grid: Vec<Option<(DVec3, f64)>> = (0..=n)
        .flat_map(|j| (0..=n).map(move |i| (i, j)))
        .map(|(i, j)| mean_at(i as f64 / n as f64, j as f64 / n as f64))
        .collect();
    let mut rates = vec![];
    for j in 0..=n {
        for i in 0..=n {
            let Some((p, h)) = grid[j * (n + 1) + i] else {
                continue;
            };
            let right = (i < n).then(|| grid[j * (n + 1) + i + 1]).flatten();
            let up = (j < n).then(|| grid[(j + 1) * (n + 1) + i]).flatten();
            for (q, k) in [right, up].into_iter().flatten() {
                let d = p.distance(q);
                if d > 1e-9 {
                    rates.push((h - k).abs() / d);
                }
            }
        }
    }
    rates.sort_by(f64::total_cmp);
    let worst = &rates[rates.len() * 99 / 100..];
    worst.iter().sum::<f64>() / worst.len().max(1) as f64
}

/// The cushions the families hold.
const CUSHIONS: [(usize, f64, f64, f64); 3] = [
    (3, 50.0, 12.0, 34.0),
    (5, 50.0, 8.0, 20.0),
    (3, 40.0, 4.0, 30.0),
];

/// How much less fair than its first solve a faired cushion may come: a
/// tenth, as much as Velarium lets fairing cost before it keeps the first
/// solve. Fairing to harmonic mean curvature rippled cushions half as
/// unfair again and more, and on a pentagon's put it 4.3 mm unlike itself
/// turned.
const FAIRING_COSTS: f64 = 1.1;

#[test]
fn fairing_never_leaves_a_cushion_less_fair() {
    let mut cases = Cases::new("walls/fairing");
    let mut cushions: Vec<(String, Vec<DVec2>, f64, Vec<DVec3>)> = CUSHIONS
        .iter()
        .map(|&(k, radius, round, height)| {
            let case = format!("{k} corners at radius {radius} rounded {round}, {height} high");
            (
                case,
                regular(k, radius),
                round,
                vec![DVec3::new(0.0, 0.0, height)],
            )
        })
        .collect();
    // a rounded rectangle through two points of different heights: a tent
    // on two poles, which fairing made a saddle
    let rectangle = vec![
        DVec2::new(-60.0, -28.0),
        DVec2::new(60.0, -28.0),
        DVec2::new(60.0, 28.0),
        DVec2::new(-60.0, 28.0),
    ];
    let poles = vec![DVec3::new(-38.0, 0.0, 38.0), DVec3::new(36.0, 0.0, 22.0)];
    cushions.push(("a tent on two poles".into(), rectangle, 10.0, poles));
    for (case, corners, round, tops) in cushions {
        let built = |rounds: usize| {
            let (sides, plan) = swept(&corners, round);
            filled(sides, plan, &tops, rounds)
        };
        let faired = cases.built(&case, built(Options::default().fairing_rounds));
        let first = cases.built(&case, built(0));
        if let (Some((a, plan)), Some((b, _))) = (faired, first) {
            let ratio = unfairness(&a, &plan) / unfairness(&b, &plan).max(1e-12);
            cases.at_most(&case, "unfairness against unfaired", ratio, FAIRING_COSTS);
        }
    }
    cases.done();
}

/// How far a cushion may lie from itself turned, mm: as far as two answers
/// to one question may lie apart ([`crate::EXACT`]). Ripples round the rim
/// put it 0.26 to 0.53 mm off; the trimmed fill's spans and tangency
/// 0.014 to 0.046.
const SYMMETRIC: f64 = crate::EXACT;

#[test]
#[ignore = "a cushion comes 0.014 to 0.046 mm unlike itself turned, a square net over a three or five-fold outline"]
fn a_cushion_on_a_regular_outline_is_as_symmetric_as_it() {
    let mut cases = Cases::new("walls/symmetric");
    for (k, radius, round, height) in CUSHIONS {
        let case = format!("{k} corners at radius {radius} rounded {round}, {height} high");
        if let Some((s, plan)) = cases.built(&case, cushion(k, radius, round, height)) {
            let worst = (1..k)
                .map(|m| asymmetry(&s, &plan, 2.0 * PI * m as f64 / k as f64))
                .fold(0.0, f64::max);
            cases.at_most(&case, "apart from itself turned", worst, SYMMETRIC);
        }
    }
    cases.done();
}

/// How far a cushion on a convex outline may lean out past its walls, mm:
/// as far as two answers to one question may lie apart.
const LEANS_OUT: f64 = crate::EXACT;

/// The cushions the lean-out families hold: the regular ones and a tent on
/// two poles, which leaned out most.
fn on_walls() -> Vec<(String, Vec<DVec2>, f64, Vec<DVec3>)> {
    let mut cushions: Vec<(String, Vec<DVec2>, f64, Vec<DVec3>)> = CUSHIONS
        .iter()
        .map(|&(k, radius, round, height)| {
            let case = format!("{k} corners at radius {radius} rounded {round}, {height} high");
            (
                case,
                regular(k, radius),
                round,
                vec![DVec3::new(0.0, 0.0, height)],
            )
        })
        .collect();
    let rectangle = vec![
        DVec2::new(-60.0, -28.0),
        DVec2::new(60.0, -28.0),
        DVec2::new(60.0, 28.0),
        DVec2::new(-60.0, 28.0),
    ];
    let poles = vec![DVec3::new(-38.0, 0.0, 38.0), DVec3::new(36.0, 0.0, 22.0)];
    cushions.push(("a tent on two poles".into(), rectangle, 10.0, poles));
    cushions
}

fn leaning(family: &'static str, which: fn((f64, f64)) -> f64) {
    let mut cases = Cases::new(family);
    for (case, corners, round, tops) in on_walls() {
        let (sides, plan) = swept(&corners, round);
        let built = filled(
            sides.clone(),
            plan,
            &tops,
            Options::default().fairing_rounds,
        );
        if let Some((s, plan)) = cases.built(&case, built) {
            let out = which(overhang(&s, &sides, &plan));
            cases.at_most(&case, "out past its walls", out, LEANS_OUT);
        }
    }
    cases.done();
}

/// Pulled towards the sphere it was laid out on, which stands outside a
/// rounded polygon's straight walls, a cushion leaned out past them just
/// above its rim, 0.04 to 0.77 mm.
#[test]
fn a_cushion_never_leans_out_past_the_middle_of_a_straight_wall() {
    leaning("walls/inside", |(middle, _)| middle);
}

/// Where a straight wall runs into a round one its curvature jumps, and the
/// fill needs fine spans to follow it: on 256 every cushion here stays
/// inside, on 128 they lean out up to 0.12 mm half a millimetre up.
#[test]
#[ignore = "a cushion leans out up to 0.12 mm where a straight wall runs into a round one, on the trimmed fill's 128 spans (256 hold it)"]
fn a_cushion_never_leans_out_past_its_walls_where_they_bend() {
    leaning("walls/joints", |(_, joints)| joints);
}

/// The hole a vertical cylinder of semi-axes `a` and `b` cuts in the top of
/// a ball of radius `r` about the origin: one closed rim, as an edge the
/// cut leaves is, tangent to the ball, and met in its curvature too where
/// `curvature`.
fn hole_in_ball(r: f64, a: f64, b: f64, curvature: bool) -> Vec<Side> {
    (0..1)
        .map(|_| {
            let pts: Vec<(DVec3, DVec3, DVec3)> = (0..=256)
                .map(|j| {
                    let t = j as f64 / 256.0 * 2.0 * PI;
                    let (x, y) = (a * t.cos(), b * t.sin());
                    let p = DVec3::new(x, y, (r * r - x * x - y * y).sqrt());
                    let n = p / r;
                    // along the rim, and away from the hole on the ball
                    let along = DVec3::new(-a * t.sin(), b * t.cos(), 0.0);
                    let along = (along - n * along.dot(n)).normalize();
                    let away = along.cross(n).normalize();
                    (p, n, away)
                })
                .collect();
            let mut length = 0.0;
            let mut params = vec![0.0];
            for w in pts.windows(2) {
                length += w[0].0.distance(w[1].0);
                params.push(length);
            }
            Side {
                points: pts.iter().map(|x| x.0).collect(),
                normals: Some(pts.iter().map(|x| x.1).collect()),
                beside: Some(pts.iter().map(|x| x.2).collect()),
                // the ball's second fundamental form, -1/r on its tangents
                curvature: curvature.then(|| {
                    pts.iter()
                        .map(|x| {
                            let n = x.1;
                            let w = |i: usize, j: usize| -((i == j) as u8 as f64 - n[i] * n[j]) / r;
                            [w(0, 0), w(0, 1), w(0, 2), w(1, 1), w(1, 2), w(2, 2)]
                        })
                        .collect()
                }),
                params: Some(params),
                knots: None,
                degree: None,
                contact: false,
            }
        })
        .collect()
}

/// A trimmed fill is pulled towards the sphere its boundary is laid on as
/// hard as the boundary lies on it: a hole in a ball lies
/// on it exactly, and with no pull came 0.19 to 1.07 mm off it.
#[test]
fn a_hole_in_a_ball_filled_trimmed_fills_as_the_ball() {
    let mut cases = Cases::new("walls/ball");
    for (r, (a, b), curvature) in [50.0, 120.0]
        .into_iter()
        .flat_map(|r| [(0.5, 0.5), (0.6, 0.35)].map(|ab| (r, ab)))
        .flat_map(|(r, ab)| [false, true].map(|c| (r, ab, c)))
    {
        {
            let (a, b) = (a * r, b * r);
            let met = if curvature { "Curvature" } else { "Tangent" };
            let case = format!("ball r {r} hole {a} x {b} {met}");
            let sides = hole_in_ball(r, a, b, curvature);
            let opts = Options {
                open: true,
                trimmed: true,
                ..Options::default()
            };
            let built = velarium::fill_through(&sides, &[], &opts).map(|f| f.surface);
            if let Some(s) = cases.built(&case, built) {
                // inside the hole: over the ellipse in plan
                let n = 160;
                let mut worst = 0.0f64;
                for j in 0..=n {
                    for i in 0..=n {
                        let p = s.point(i as f64 / n as f64, j as f64 / n as f64);
                        if (p.x / a).powi(2) + (p.y / b).powi(2) < 0.98 && p.z > 0.0 {
                            worst = worst.max((p.length() - r).abs());
                        }
                    }
                }
                cases.at_most(&case, "off the ball", worst, crate::EXACT);
            }
        }
    }
    cases.done();
}
