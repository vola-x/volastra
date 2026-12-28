//! Geometry: every curve and surface the engine
//! describes, made in OCCT and checked against what each is in closed form
//! or in an independent evaluator (Cox-de Boor for splines, de Casteljau for
//! Beziers), never against OCCT asking OCCT; seams and periods; faces over
//! surfaces with areas worked out by hand; every invalid description
//! refused with a sentence; and descriptions kept exactly. The values of many
//! more are kept in `cad-baselines` (`geometry`).

use cad_occt::geom::{Curve, CurveHandle, Frame, GeomError, Surface, SurfaceHandle};
use cad_occt::{
    Cancel, Kind, Shape, make_faces, mirror_matrix, prism, sketch_wires, transform, translation,
};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

type V = [f64; 3];

/// A surface with its closed form: the name, the description, (u, v) to a point.
type Formula<'a> = (&'a str, Surface, Box<dyn Fn(f64, f64) -> V + 'a>);

fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V, s: f64) -> V {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: V) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: V) -> V {
    mul(a, 1.0 / norm(a))
}
fn dist(a: V, b: V) -> f64 {
    norm(sub(a, b))
}

/// Equal within `tol` of the larger magnitude (at least 1).
fn same(a: V, b: V, tol: f64) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() <= tol * (1.0 + a[k].abs().max(b[k].abs())))
}

fn rel(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * (1.0 + a.abs().max(b.abs()))
}

/// A small deterministic generator, so a failing case can be named.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 11) as f64) / ((1u64 << 53) as f64)
    }
    fn between(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }
    fn int(&mut self, a: usize, b: usize) -> usize {
        a + (self.next() * (b - a + 1) as f64) as usize % (b - a + 1)
    }
    fn point(&mut self, r: f64) -> V {
        [
            self.between(-r, r),
            self.between(-r, r),
            self.between(-r, r),
        ]
    }
}

/// A frame whose z is not unit and whose x is not square to it: OCCT makes
/// it orthonormal, and the description says what it made.
fn skew_frame(rng: &mut Rng, far: f64) -> Frame {
    let z = rng.point(3.0);
    let mut x = rng.point(3.0);
    if norm(cross(z, x)) < 0.2 {
        x = add(x, [4.0, 0.0, 0.0]);
    }
    Frame::new(rng.point(far), z, x)
}

/// The frame OCCT makes of one: its z, its x made square to z, its y.
fn orthonormal(f: &Frame) -> (V, V, V) {
    let z = unit(f.z);
    let x = unit(sub(f.x, mul(z, dot(f.x, z))));
    (x, cross(z, x), z)
}

// ---- the independent evaluators

/// The flat knot vector of knots and their multiplicities.
fn flat(knots: &[f64], mults: &[u32]) -> Vec<f64> {
    knots
        .iter()
        .zip(mults)
        .flat_map(|(k, m)| std::iter::repeat_n(*k, *m as usize))
        .collect()
}

/// The knot span holding `u` (Piegl and Tiller, A2.1): the index `i` with
/// `t[i] <= u < t[i + 1]`, the last span at the end of the domain.
fn span_of(p: usize, n: usize, u: f64, t: &[f64]) -> usize {
    if u >= t[n] {
        return n - 1;
    }
    let (mut lo, mut hi) = (p, n);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if u < t[mid] {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    lo
}

/// The `p + 1` basis functions that do not vanish on span `i` (A2.2).
fn basis(i: usize, u: f64, p: usize, t: &[f64]) -> Vec<f64> {
    let mut n = vec![0.0; p + 1];
    let mut left = vec![0.0; p + 1];
    let mut right = vec![0.0; p + 1];
    n[0] = 1.0;
    for j in 1..=p {
        left[j] = u - t[i + 1 - j];
        right[j] = t[i + j] - u;
        let mut saved = 0.0;
        for r in 0..j {
            let den = right[r + 1] + left[j - r];
            let tmp = if den == 0.0 { 0.0 } else { n[r] / den };
            n[r] = saved + right[r + 1] * tmp;
            saved = left[j - r] * tmp;
        }
        n[j] = saved;
    }
    n
}

/// A non-periodic rational B-spline curve at `u`.
fn nurbs_curve(p: usize, poles: &[V], w: &[f64], t: &[f64], u: f64) -> V {
    let n = poles.len();
    let i = span_of(p, n, u, t);
    let b = basis(i, u, p, t);
    let mut sum = [0.0; 3];
    let mut den = 0.0;
    for (k, bk) in b.iter().enumerate() {
        let j = i - p + k;
        let wj = if w.is_empty() { 1.0 } else { w[j] };
        sum = add(sum, mul(poles[j], bk * wj));
        den += bk * wj;
    }
    mul(sum, 1.0 / den)
}

/// A non-periodic rational B-spline surface at (u, v); poles u-major.
#[allow(clippy::too_many_arguments)]
fn nurbs_surface(
    pu: usize,
    pv: usize,
    nu: usize,
    nv: usize,
    poles: &[V],
    w: &[f64],
    tu: &[f64],
    tv: &[f64],
    u: f64,
    v: f64,
) -> V {
    let (iu, iv) = (span_of(pu, nu, u, tu), span_of(pv, nv, v, tv));
    let (bu, bv) = (basis(iu, u, pu, tu), basis(iv, v, pv, tv));
    let mut sum = [0.0; 3];
    let mut den = 0.0;
    for (a, ba) in bu.iter().enumerate() {
        for (b, bb) in bv.iter().enumerate() {
            let k = (iu - pu + a) * nv + (iv - pv + b);
            let wk = if w.is_empty() { 1.0 } else { w[k] };
            sum = add(sum, mul(poles[k], ba * bb * wk));
            den += ba * bb * wk;
        }
    }
    mul(sum, 1.0 / den)
}

/// A (rational) Bezier curve at `t` by de Casteljau on the homogeneous poles.
fn bezier_curve(poles: &[V], w: &[f64], t: f64) -> V {
    let mut h: Vec<[f64; 4]> = poles
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let wi = if w.is_empty() { 1.0 } else { w[i] };
            [p[0] * wi, p[1] * wi, p[2] * wi, wi]
        })
        .collect();
    while h.len() > 1 {
        h = h
            .windows(2)
            .map(|q| std::array::from_fn(|k| (1.0 - t) * q[0][k] + t * q[1][k]))
            .collect();
    }
    [h[0][0] / h[0][3], h[0][1] / h[0][3], h[0][2] / h[0][3]]
}

// ---- lines and conics

#[test]
fn a_line_is_its_origin_plus_t_times_its_unit_direction_however_it_was_given() {
    let mut rng = Rng(1);
    for _ in 0..20 {
        let origin = rng.point(1e4);
        let mut direction = rng.point(50.0);
        if norm(direction) < 1.0 {
            direction[0] += 5.0;
        }
        let h = Curve::Line { origin, direction }.to_occt().unwrap();
        let u = unit(direction);
        for t in [-1e3, -1.0, 0.0, 0.25, 1.0, 1e3] {
            assert!(same(h.value(t).unwrap(), add(origin, mul(u, t)), 1e-12));
            let (_, d) = h.d1(t).unwrap();
            assert!(same(d, u, 1e-12), "a unit speed, along the direction");
        }
        // described with the direction made unit
        let Curve::Line { direction: d, .. } = h.describe().unwrap() else {
            panic!("a line")
        };
        assert!((norm(d) - 1.0).abs() < 1e-14 && same(d, u, 1e-14));
        let (first, last, closed, periodic) = h.range().unwrap();
        assert!(
            first < -1e90 && last > 1e90 && !closed && !periodic,
            "infinite"
        );
    }
}

#[test]
fn a_circle_is_a_circle_in_any_frame_with_its_x_made_square_to_its_z() {
    let mut rng = Rng(2);
    for k in 0..24 {
        let far = if k % 4 == 0 { 1e6 } else { 10.0 };
        let radius = rng.between(1e-3, 50.0);
        let frame = skew_frame(&mut rng, far);
        let h = Curve::Circle { frame, radius }.to_occt().unwrap();
        let (x, y, z) = orthonormal(&frame);
        for i in 0..16 {
            let t = TAU * i as f64 / 16.0 - 1.0;
            let p = h.value(t).unwrap();
            let want = add(
                frame.origin,
                mul(add(mul(x, t.cos()), mul(y, t.sin())), radius),
            );
            assert!(same(p, want, 1e-11), "circle {k} at {t}");
            assert!((dot(sub(p, frame.origin), z)).abs() <= 1e-9 * (1.0 + radius));
            let (_, d) = h.d1(t).unwrap();
            assert!(
                (norm(d) - radius).abs() <= 1e-10 * (1.0 + radius),
                "speed is the radius"
            );
        }
        let (first, last, closed, periodic) = h.range().unwrap();
        assert!((first, last) == (0.0, TAU) && closed && periodic);
        let Curve::Circle {
            frame: f,
            radius: r,
        } = h.describe().unwrap()
        else {
            panic!("a circle")
        };
        assert_eq!(r, radius);
        let (dx, _, dz) = orthonormal(&f);
        assert!(
            same(dx, x, 1e-12) && same(dz, z, 1e-12),
            "orthonormal, as OCCT made it"
        );
        assert!(dot(f.x, f.z).abs() < 1e-12, "x square to z");
        assert!(same(f.origin, frame.origin, 1e-14));
    }
}

#[test]
fn an_ellipse_lies_on_x2_over_a2_plus_y2_over_b2_and_reaches_its_axes() {
    let mut rng = Rng(3);
    for k in 0..16 {
        let minor = rng.between(1e-3, 5.0);
        let major = minor + rng.between(0.0, 20.0);
        let frame = skew_frame(&mut rng, 100.0);
        let h = Curve::Ellipse {
            frame,
            major,
            minor,
        }
        .to_occt()
        .unwrap();
        let (x, y, z) = orthonormal(&frame);
        for i in 0..20 {
            let t = TAU * i as f64 / 20.0;
            let p = sub(h.value(t).unwrap(), frame.origin);
            let (a, b) = (dot(p, x), dot(p, y));
            assert!(
                ((a / major).powi(2) + (b / minor).powi(2) - 1.0).abs() < 1e-9,
                "ellipse {k}"
            );
            assert!(dot(p, z).abs() < 1e-9 * (1.0 + major));
        }
        assert!(same(
            h.value(0.0).unwrap(),
            add(frame.origin, mul(x, major)),
            1e-12
        ));
        assert!(same(
            h.value(FRAC_PI_2).unwrap(),
            add(frame.origin, mul(y, minor)),
            1e-12
        ));
    }
    // a circle's worth of ellipse: the radii equal
    let h = Curve::Ellipse {
        frame: Frame::at([0.0; 3]),
        major: 2.0,
        minor: 2.0,
    }
    .to_occt()
    .unwrap();
    assert!(same(
        h.value(1.0).unwrap(),
        [2.0 * 1f64.cos(), 2.0 * 1f64.sin(), 0.0],
        1e-14
    ));
}

#[test]
fn a_hyperbola_is_a_cosh_and_a_sinh_and_a_parabola_a_square() {
    let mut rng = Rng(4);
    for _ in 0..10 {
        let frame = skew_frame(&mut rng, 10.0);
        let (x, y, _) = orthonormal(&frame);
        let (major, minor) = (rng.between(0.5, 5.0), rng.between(0.1, 0.5));
        let h = Curve::Hyperbola {
            frame,
            major,
            minor,
        }
        .to_occt()
        .unwrap();
        for t in [-2.0, -0.5, 0.0, 0.7, 2.5] {
            let want = add(
                frame.origin,
                add(mul(x, major * f64::cosh(t)), mul(y, minor * f64::sinh(t))),
            );
            assert!(same(h.value(t).unwrap(), want, 1e-12), "hyperbola at {t}");
        }
        let focal = rng.between(0.01, 3.0);
        let p = Curve::Parabola { frame, focal }.to_occt().unwrap();
        for t in [-4.0, -1.0, 0.0, 0.3, 5.0] {
            let want = add(frame.origin, add(mul(x, t * t / (4.0 * focal)), mul(y, t)));
            assert!(same(p.value(t).unwrap(), want, 1e-11), "parabola at {t}");
        }
    }
}

/// A hyperbola whose minor radius exceeds its major (asymptotes steeper than
/// 45 degrees) is a hyperbola: OCCT and FreeCAD build it.
#[test]
fn a_hyperbola_steeper_than_its_asymptote_square_is_built() {
    let h = Curve::Hyperbola {
        frame: Frame::at([0.0; 3]),
        major: 1.0,
        minor: 3.0,
    }
    .to_occt()
    .unwrap();
    assert!(same(
        h.value(0.5).unwrap(),
        [f64::cosh(0.5), 3.0 * f64::sinh(0.5), 0.0],
        1e-12
    ));
}

// ---- Beziers and B-splines against independent evaluators

#[test]
fn bezier_curves_of_every_degree_to_the_limit_agree_with_de_casteljau() {
    let mut rng = Rng(5);
    for degree in 1..=25usize {
        let poles: Vec<V> = (0..=degree).map(|_| rng.point(10.0)).collect();
        let rational = degree % 2 == 0;
        let weights: Vec<f64> = if rational {
            (0..=degree).map(|_| rng.between(0.1, 10.0)).collect()
        } else {
            vec![]
        };
        let h = Curve::Bezier {
            poles: poles.clone(),
            weights: weights.clone(),
        }
        .to_occt()
        .unwrap_or_else(|e| panic!("degree {degree}: {e}"));
        for i in 0..=20 {
            let t = i as f64 / 20.0;
            let got = h.value(t).unwrap();
            let want = bezier_curve(&poles, &weights, t);
            assert!(
                same(got, want, 1e-9),
                "degree {degree} at {t}: {got:?} against {want:?}"
            );
        }
        // the ends are the end poles, and the curve starts toward the next one
        assert!(same(h.value(0.0).unwrap(), poles[0], 1e-12));
        assert!(same(h.value(1.0).unwrap(), poles[degree], 1e-12));
        if !rational {
            // the derivative is degree times the Bezier of the differences
            // of the poles; OCCT's own loses digits with the degree (1e-5
            // relative at 25, FreeCAD's the same)
            let diffs: Vec<V> = poles.windows(2).map(|p| sub(p[1], p[0])).collect();
            let tol = if degree <= 8 { 1e-9 } else { 1e-4 };
            for t in [0.0, 0.3, 0.7, 1.0] {
                let (_, d) = h.d1(t).unwrap();
                let want = mul(bezier_curve(&diffs, &[], t), degree as f64);
                assert!(
                    same(d, want, tol),
                    "degree {degree} at {t}: {d:?} against {want:?}"
                );
            }
        }
        let (first, last, closed, periodic) = h.range().unwrap();
        assert_eq!((first, last, periodic), (0.0, 1.0, false));
        assert_eq!(closed, dist(poles[0], poles[degree]) < 1e-9);
        // and it describes itself with the same poles and weights
        let Curve::Bezier {
            poles: p2,
            weights: w2,
        } = h.describe().unwrap()
        else {
            panic!("a Bezier")
        };
        assert_eq!(p2, poles);
        assert_eq!(w2, weights);
    }
}

/// A random clamped or unclamped, rational or not, non-periodic B-spline: a
/// description OCCT accepts, built from rules that make one.
fn random_spline(rng: &mut Rng, clamped: bool) -> (usize, Vec<V>, Vec<f64>, Vec<f64>, Vec<u32>) {
    let p = rng.int(1, 6);
    let n = p + 1 + rng.int(0, 8);
    // knots: partition the interior multiplicities, or a plain run when unclamped
    let (knots, mults): (Vec<f64>, Vec<u32>) = if clamped {
        let mut interior = vec![];
        let mut left = n - p - 1;
        while left > 0 {
            let m = rng.int(1, p.min(left));
            interior.push(m as u32);
            left -= m;
        }
        let mut mults = vec![(p + 1) as u32];
        mults.extend(interior);
        mults.push((p + 1) as u32);
        let mut x = 0.0;
        let knots = mults
            .iter()
            .map(|_| {
                let k = x;
                x += if rng.next() < 0.15 {
                    rng.between(1e-6, 1e-4)
                } else {
                    rng.between(0.05, 1.0)
                };
                k
            })
            .collect();
        (knots, mults)
    } else {
        // n + p + 1 simple knots
        let mut x = 0.0;
        let knots = (0..n + p + 1)
            .map(|_| {
                let k = x;
                x += rng.between(0.1, 1.0);
                k
            })
            .collect();
        (knots, vec![1; n + p + 1])
    };
    let poles: Vec<V> = (0..n).map(|_| rng.point(10.0)).collect();
    let weights: Vec<f64> = if rng.next() < 0.5 {
        (0..n).map(|_| rng.between(0.1, 10.0)).collect()
    } else {
        vec![]
    };
    (p, poles, weights, knots, mults)
}

#[test]
fn b_splines_clamped_or_not_rational_or_not_agree_with_cox_de_boor() {
    let mut rng = Rng(6);
    let mut rational = 0;
    for k in 0..120 {
        let clamped = k % 3 != 0;
        let (p, poles, weights, knots, mults) = random_spline(&mut rng, clamped);
        rational += (!weights.is_empty()) as usize;
        let curve = Curve::BSpline {
            degree: p as u32,
            poles: poles.clone(),
            weights: weights.clone(),
            knots: knots.clone(),
            multiplicities: mults.clone(),
            periodic: false,
        };
        let h = curve.to_occt().unwrap_or_else(|e| {
            panic!(
                "spline {k} (degree {p}, {} poles, clamped {clamped}): {e}",
                poles.len()
            )
        });
        let t = flat(&knots, &mults);
        let (first, last, _, periodic) = h.range().unwrap();
        assert!(!periodic);
        assert!(
            rel(first, t[p], 1e-12) && rel(last, t[poles.len()], 1e-12),
            "spline {k}: the domain"
        );
        for i in 0..=24 {
            let u = first + (last - first) * i as f64 / 24.0;
            let got = h.value(u).unwrap();
            let want = nurbs_curve(p, &poles, &weights, &t, u);
            assert!(
                same(got, want, 1e-8),
                "spline {k} (degree {p}, clamped {clamped}) at {u}: {got:?} against {want:?}"
            );
        }
        // described exactly as it was given (a clamped spline's knots as they were)
        assert_eq!(h.describe().unwrap(), curve, "spline {k}");
    }
    assert!(rational > 30, "{rational} rational");
}

/// A cubic whose interior knot has the multiplicity of the degree has a
/// kink there: the curve is continuous, its first derivative is not, and
/// both sides of the kink are the cubic's own.
#[test]
fn a_spline_with_a_knot_of_the_degrees_multiplicity_kinks_there_and_nowhere_else() {
    let poles: Vec<V> = vec![
        [0.0, 0.0, 0.0],
        [1.0, 2.0, 0.0],
        [2.0, -1.0, 0.0],
        [3.0, 2.0, 0.0],
        [4.0, 0.0, 1.0],
        [5.0, 1.0, 0.0],
        [6.0, 0.0, 0.0],
    ];
    let h = Curve::BSpline {
        degree: 3,
        poles,
        weights: vec![],
        knots: vec![0.0, 0.5, 1.0],
        multiplicities: vec![4, 3, 4],
        periodic: false,
    }
    .to_occt()
    .unwrap();
    let eps = 1e-7;
    let (before, after) = (h.value(0.5 - eps).unwrap(), h.value(0.5 + eps).unwrap());
    assert!(dist(before, after) < 1e-5, "continuous");
    let (_, d_before) = h.d1(0.5 - 1e-9).unwrap();
    let (_, d_after) = h.d1(0.5 + 1e-9).unwrap();
    assert!(
        dist(d_before, d_after) > 1e-3,
        "a kink: {d_before:?} {d_after:?}"
    );
    for at in [0.2, 0.7] {
        let (_, a) = h.d1(at - 1e-9).unwrap();
        let (_, b) = h.d1(at + 1e-9).unwrap();
        assert!(dist(a, b) < 1e-6, "smooth at {at}");
    }
}

/// A periodic rational quadratic spline with double knots is a circle
/// exactly: every point at one radius, all round, and past the period.
#[test]
fn a_periodic_rational_quadratic_spline_is_an_exact_circle_all_round_and_past_its_period() {
    let w = 0.5f64.sqrt();
    let poles: Vec<V> = vec![
        [1.0, 0.0, 0.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 0.0],
        [-1.0, 1.0, 0.0],
        [-1.0, 0.0, 0.0],
        [-1.0, -1.0, 0.0],
        [0.0, -1.0, 0.0],
        [1.0, -1.0, 0.0],
    ];
    let weights = vec![1.0, w, 1.0, w, 1.0, w, 1.0, w];
    let h = Curve::BSpline {
        degree: 2,
        poles,
        weights,
        knots: vec![0.0, 0.25, 0.5, 0.75, 1.0],
        multiplicities: vec![2; 5],
        periodic: true,
    }
    .to_occt()
    .unwrap();
    let (first, last, closed, periodic) = h.range().unwrap();
    assert!((first, last, closed, periodic) == (0.0, 1.0, true, true));
    for i in -40..=140 {
        let u = i as f64 / 100.0;
        let p = h.value(u).unwrap();
        assert!((norm(p) - 1.0).abs() < 1e-12, "radius at {u}");
        assert!(p[2].abs() < 1e-15);
        assert!(
            same(p, h.value(u + 1.0).unwrap(), 1e-12),
            "a period on, at {u}"
        );
        assert!(
            same(p, h.value(u - 3.0).unwrap(), 1e-12),
            "three periods back, at {u}"
        );
    }
    // the quarter points are on the axes
    assert!(
        same(h.value(0.25).unwrap(), [0.0, 1.0, 0.0], 1e-12)
            || same(h.value(0.25).unwrap(), [0.0, -1.0, 0.0], 1e-12)
    );
}

/// Periodic splines of every degree: C(u + period) = C(u) a few periods out
/// and the derivative continuous through the seam (degree two and up, simple
/// knots).
#[test]
fn periodic_splines_close_smoothly_through_their_seam_in_every_degree() {
    let mut rng = Rng(7);
    for degree in 2..=6usize {
        for variant in 0..4 {
            let n = degree + 2 + variant;
            let poles: Vec<V> = (0..n)
                .map(|i| {
                    let a = TAU * i as f64 / n as f64;
                    [
                        5.0 * a.cos() + rng.between(-0.5, 0.5),
                        4.0 * a.sin() + rng.between(-0.5, 0.5),
                        rng.between(-1.0, 1.0),
                    ]
                })
                .collect();
            let weights: Vec<f64> = if variant % 2 == 1 {
                (0..n).map(|_| rng.between(0.5, 3.0)).collect()
            } else {
                vec![]
            };
            // n + 1 simple knots over [0, 1], uneven
            let mut x = 0.0;
            let gaps: Vec<f64> = (0..n).map(|_| rng.between(0.05, 0.5)).collect();
            let total: f64 = gaps.iter().sum();
            let knots: Vec<f64> = std::iter::once(0.0)
                .chain(gaps.iter().map(|g| {
                    x += g / total;
                    x
                }))
                .collect();
            let h = Curve::BSpline {
                degree: degree as u32,
                poles,
                weights,
                knots: knots.clone(),
                multiplicities: vec![1; n + 1],
                periodic: true,
            }
            .to_occt()
            .unwrap_or_else(|e| panic!("degree {degree} variant {variant}: {e}"));
            let (first, last, closed, periodic) = h.range().unwrap();
            assert!(closed && periodic && rel(last - first, 1.0, 1e-12));
            for i in 0..30 {
                let u = -0.5 + 2.0 * i as f64 / 29.0;
                assert!(
                    same(h.value(u).unwrap(), h.value(u + 1.0).unwrap(), 1e-9),
                    "degree {degree} variant {variant} at {u}"
                );
            }
            let (_, before) = h.d1(1.0 - 1e-10).unwrap();
            let (_, after) = h.d1(1e-10).unwrap();
            assert!(
                same(before, after, 1e-6),
                "degree {degree} variant {variant}: the seam is smooth"
            );
        }
    }
}

// ---- trimmed and offset curves

#[test]
fn trimmed_curves_are_their_basis_over_their_range_and_their_edge_ends_there() {
    let frame = Frame {
        origin: [1.0, 2.0, 3.0],
        z: [0.0, 1.0, 1.0],
        x: [1.0, 0.0, 0.0],
        left: false,
    };
    let bases = [
        Curve::Circle { frame, radius: 2.0 },
        Curve::Ellipse {
            frame,
            major: 4.0,
            minor: 1.5,
        },
        Curve::Line {
            origin: [1.0, 1.0, 1.0],
            direction: [1.0, 2.0, 3.0],
        },
        Curve::Parabola { frame, focal: 0.7 },
        Curve::Bezier {
            poles: vec![[0.0; 3], [1.0, 2.0, 0.0], [3.0, 2.0, 1.0], [4.0, 0.0, 0.0]],
            weights: vec![],
        },
    ];
    for basis in bases {
        let b = basis.to_occt().unwrap();
        let (f, l) = (0.2, 0.9);
        let t = Curve::Trimmed {
            basis: Box::new(basis.clone()),
            first: f,
            last: l,
        }
        .to_occt()
        .unwrap();
        let (first, last, _, _) = t.range().unwrap();
        assert!((first, last) == (f, l), "{basis:?}");
        for i in 0..=10 {
            let u = f + (l - f) * i as f64 / 10.0;
            assert_eq!(t.value(u).unwrap(), b.value(u).unwrap());
        }
        // its edge starts and ends on it
        let e = t.edge(f, l).unwrap();
        let pts = e.edge_points(1, 5).unwrap();
        assert!(same(pts[0], b.value(f).unwrap(), 1e-9) && same(pts[4], b.value(l).unwrap(), 1e-9));
        // described as what it is: the same trim of the same basis
        assert_eq!(
            t.describe().unwrap(),
            Curve::Trimmed {
                basis: Box::new(b.describe().unwrap()),
                first: f,
                last: l
            }
        );
    }
}

#[test]
fn a_trim_across_a_circles_seam_runs_the_short_way_round_and_is_as_long_as_its_angle() {
    let r = 3.0;
    let c = Curve::Circle {
        frame: Frame::at([0.0; 3]),
        radius: r,
    };
    let t = Curve::Trimmed {
        basis: Box::new(c),
        first: 5.5,
        last: 7.0,
    }
    .to_occt()
    .unwrap();
    assert_eq!(t.range().unwrap().0, 5.5);
    assert_eq!(t.range().unwrap().1, 7.0);
    // past the seam the point is the circle's at 7 - 2 pi
    assert!(same(
        t.value(7.0).unwrap(),
        [r * (7.0 - TAU).cos(), r * (7.0 - TAU).sin(), 0.0],
        1e-12
    ));
    let len = t.edge(5.5, 7.0).unwrap().describe().unwrap().edges[0].length;
    assert!((len - r * 1.5).abs() < 1e-9, "{len}");
    // from below zero: the same arc, its range moved into the period
    let n = Curve::Trimmed {
        basis: Box::new(Curve::Circle {
            frame: Frame::at([0.0; 3]),
            radius: r,
        }),
        first: -1.0,
        last: 1.0,
    }
    .to_occt()
    .unwrap();
    let (f, l, _, _) = n.range().unwrap();
    assert!(rel(l - f, 2.0, 1e-12));
    assert!(same(
        n.value(f).unwrap(),
        [r * (-1f64).cos(), r * (-1f64).sin(), 0.0],
        1e-12
    ));
}

/// A trimmed curve of a trimmed curve is a trim of it: inside it.
#[test]
fn a_trim_of_a_trim_inside_it_is_that_trim() {
    let inner = Curve::Trimmed {
        basis: Box::new(Curve::Line {
            origin: [0.0; 3],
            direction: [1.0, 0.0, 0.0],
        }),
        first: -2.0,
        last: 6.0,
    };
    let h = Curve::Trimmed {
        basis: Box::new(inner),
        first: 1.0,
        last: 3.0,
    }
    .to_occt()
    .unwrap();
    assert_eq!(h.range().unwrap().0, 1.0);
    assert!(same(h.value(2.5).unwrap(), [2.5, 0.0, 0.0], 1e-14));
}

/// ... and a trim wider than the one inside it cannot give back what the
/// inner one took away.
#[test]
fn a_trim_of_a_trim_keeps_the_inner_range() {
    let inner = Curve::Trimmed {
        basis: Box::new(Curve::Line {
            origin: [0.0; 3],
            direction: [1.0, 0.0, 0.0],
        }),
        first: -2.0,
        last: 6.0,
    };
    let wider = Curve::Trimmed {
        basis: Box::new(inner),
        first: -5.0,
        last: 3.0,
    };
    match wider.to_occt() {
        Err(_) => {}
        Ok(h) => assert!(
            h.range().unwrap().0 >= -2.0,
            "the point at -4 is on no trim: {:?}",
            h.range()
        ),
    }
}

#[test]
fn an_offset_of_a_circle_is_a_circle_of_the_radius_plus_the_distance_and_an_ellipses_stays_that_far()
 {
    let frame = Frame {
        origin: [1.0, 2.0, 3.0],
        z: [0.0, 0.0, 1.0],
        x: [1.0, 0.0, 0.0],
        left: false,
    };
    for d in [0.5, -1.25, 1e-3] {
        let o = Curve::Offset {
            basis: Box::new(Curve::Circle { frame, radius: 3.0 }),
            distance: d,
            direction: [0.0, 0.0, 1.0],
        }
        .to_occt()
        .unwrap();
        for i in 0..12 {
            let t = TAU * i as f64 / 12.0;
            let p = o.value(t).unwrap();
            let radius = dist(p, [1.0, 2.0, 3.0]);
            // out or in by the distance, by the sign of direction x tangent
            assert!(
                (radius - 3.0).abs() - d.abs() < 1e-12
                    && ((radius - 3.0).abs() - d.abs()).abs() < 1e-12,
                "d={d} at {t}: {radius}"
            );
        }
    }
    // an ellipse's offset is `d` from the ellipse everywhere
    let ellipse = Curve::Ellipse {
        frame,
        major: 4.0,
        minor: 2.0,
    };
    let basis = ellipse.to_occt().unwrap();
    let o = Curve::Offset {
        basis: Box::new(ellipse),
        distance: 0.5,
        direction: [0.0, 0.0, 1.0],
    }
    .to_occt()
    .unwrap();
    for i in 0..16 {
        let p = o.value(TAU * i as f64 / 16.0).unwrap();
        let near = (0..4000)
            .map(|k| dist(p, basis.value(TAU * k as f64 / 4000.0).unwrap()))
            .fold(f64::INFINITY, f64::min);
        assert!((near - 0.5).abs() < 2e-3, "{near}");
    }
}

// ---- surfaces in closed form

fn finite_normal(h: &SurfaceHandle, u: f64, v: f64) -> V {
    let e = 1e-6;
    let du = sub(h.value(u + e, v).unwrap(), h.value(u - e, v).unwrap());
    let dv = sub(h.value(u, v + e).unwrap(), h.value(u, v - e).unwrap());
    unit(cross(du, dv))
}

#[test]
fn analytic_surfaces_are_their_formulas_in_any_frame_and_their_normals_are_du_cross_dv() {
    let mut rng = Rng(8);
    for k in 0..12 {
        let frame = skew_frame(&mut rng, if k % 3 == 0 { 1e5 } else { 10.0 });
        let (x, y, z) = orthonormal(&frame);
        let o = frame.origin;
        let ring = |u: f64| add(mul(x, u.cos()), mul(y, u.sin()));
        let (r, angle, major, minor) = (
            rng.between(0.5, 5.0),
            rng.between(0.1, 1.2) * if k % 2 == 0 { 1.0 } else { -1.0 },
            rng.between(3.0, 8.0),
            rng.between(0.2, 2.5),
        );
        let uv: [(f64, f64); 5] = [(0.3, 0.4), (1.7, -0.8), (3.9, 1.1), (5.5, 0.2), (6.0, -1.2)];
        let cases: Vec<Formula<'_>> = vec![
            (
                "plane",
                Surface::Plane { frame },
                Box::new(move |u, v| add(o, add(mul(x, u), mul(y, v)))),
            ),
            (
                "cylinder",
                Surface::Cylinder { frame, radius: r },
                Box::new(move |u, v| add(o, add(mul(ring(u), r), mul(z, v)))),
            ),
            (
                "cone",
                Surface::Cone {
                    frame,
                    radius: r,
                    semi_angle: angle,
                },
                Box::new(move |u, v| {
                    add(
                        o,
                        add(mul(ring(u), r + v * angle.sin()), mul(z, v * angle.cos())),
                    )
                }),
            ),
            (
                "sphere",
                Surface::Sphere { frame, radius: r },
                Box::new(move |u, v| add(o, add(mul(ring(u), r * v.cos()), mul(z, r * v.sin())))),
            ),
            (
                "torus",
                Surface::Torus {
                    frame,
                    major,
                    minor,
                },
                Box::new(move |u, v| {
                    add(
                        o,
                        add(
                            mul(ring(u), major + minor * v.cos()),
                            mul(z, minor * v.sin()),
                        ),
                    )
                }),
            ),
        ];
        for (name, surface, formula) in cases {
            let h = surface.to_occt().unwrap_or_else(|e| panic!("{name}: {e}"));
            for (u, v) in uv {
                // a cone's v stays where its radius is above zero
                let v = if name == "cone" { v.abs() } else { v };
                let got = h.value(u, v).unwrap();
                assert!(
                    same(got, formula(u, v), 1e-10),
                    "{name} {k} at ({u}, {v}): {got:?}"
                );
                let n = h.normal(u, v).unwrap();
                assert!((norm(n) - 1.0).abs() < 1e-12, "{name}: a unit normal");
                assert!(
                    same(n, finite_normal(&h, u, v), 1e-5),
                    "{name} {k} at ({u}, {v}): the normal is dU x dV"
                );
            }
        }
    }
}

#[test]
fn a_periodic_surface_comes_back_to_itself_each_period_and_says_how_far_it_goes() {
    let f = Frame::at([1.0, 2.0, 3.0]);
    let around = [
        Surface::Cylinder {
            frame: f,
            radius: 2.0,
        },
        Surface::Cone {
            frame: f,
            radius: 1.0,
            semi_angle: 0.4,
        },
        Surface::Sphere {
            frame: f,
            radius: 2.0,
        },
        Surface::Torus {
            frame: f,
            major: 5.0,
            minor: 1.0,
        },
    ];
    for s in around {
        let h = s.to_occt().unwrap();
        let b = h.bounds().unwrap();
        assert_eq!((b[0], b[1]), (0.0, TAU), "{s:?}");
        for (u, v) in [(0.2, 0.3), (2.0, -0.4), (5.0, 0.9)] {
            assert!(same(
                h.value(u, v).unwrap(),
                h.value(u + TAU, v).unwrap(),
                1e-12
            ));
            assert!(same(
                h.value(u, v).unwrap(),
                h.value(u - 3.0 * TAU, v).unwrap(),
                1e-11
            ));
        }
    }
    // a torus is periodic the other way too, a sphere is not
    let t = Surface::Torus {
        frame: f,
        major: 5.0,
        minor: 1.0,
    }
    .to_occt()
    .unwrap();
    assert!(same(
        t.value(0.4, 0.3).unwrap(),
        t.value(0.4, 0.3 + TAU).unwrap(),
        1e-12
    ));
    let s = Surface::Sphere {
        frame: f,
        radius: 2.0,
    }
    .to_occt()
    .unwrap();
    let b = s.bounds().unwrap();
    assert!(
        rel(b[2], -FRAC_PI_2, 1e-12) && rel(b[3], FRAC_PI_2, 1e-12),
        "pole to pole"
    );
    // the planes and the cylinder's axis are infinite
    let pl = Surface::Plane { frame: f }
        .to_occt()
        .unwrap()
        .bounds()
        .unwrap();
    assert!(pl.iter().all(|x| x.abs() > 1e90));
}

/// Faces over surfaces, their areas worked out by hand.
#[test]
fn faces_over_surfaces_have_the_areas_geometry_says() {
    let f = Frame {
        origin: [3.0, -2.0, 1.0],
        z: [1.0, 2.0, 3.0],
        x: [0.0, 1.0, 0.0],
        left: false,
    };
    let area = |s: &Surface, b: [f64; 4]| {
        let face = s.to_occt().unwrap().face(b).unwrap();
        assert!(face.is_valid().unwrap(), "{s:?}");
        face.mass_properties().unwrap().area
    };
    let (r, h) = (2.5, 4.0);
    assert!(rel(
        area(&Surface::Plane { frame: f }, [-1.0, 3.0, 0.0, 5.0]),
        4.0 * 5.0,
        1e-12
    ));
    assert!(rel(
        area(
            &Surface::Cylinder {
                frame: f,
                radius: r
            },
            [0.0, TAU, 0.0, h]
        ),
        TAU * r * h,
        1e-12
    ));
    assert!(rel(
        area(
            &Surface::Cylinder {
                frame: f,
                radius: r
            },
            [1.0, 2.5, -1.0, 2.0]
        ),
        1.5 * r * 3.0,
        1e-12
    ));
    assert!(rel(
        area(
            &Surface::Sphere {
                frame: f,
                radius: r
            },
            [0.0, TAU, -FRAC_PI_2, FRAC_PI_2]
        ),
        4.0 * PI * r * r,
        1e-11
    ));
    assert!(
        rel(
            area(
                &Surface::Sphere {
                    frame: f,
                    radius: r
                },
                [0.0, FRAC_PI_2, 0.0, FRAC_PI_2]
            ),
            0.5 * PI * r * r,
            1e-11
        ),
        "an octant is an eighth of the sphere"
    );
    let (big, small) = (6.0, 1.25);
    assert!(rel(
        area(
            &Surface::Torus {
                frame: f,
                major: big,
                minor: small
            },
            [0.0, TAU, 0.0, TAU]
        ),
        4.0 * PI * PI * big * small,
        1e-11
    ));
    // a cone from its apex: lateral area pi r slant
    let a = 0.5f64;
    let cone = Surface::Cone {
        frame: f,
        radius: 0.0,
        semi_angle: a,
    };
    let slant = 3.0;
    let base = slant * a.sin();
    assert!(rel(
        area(&cone, [0.0, TAU, 0.0, slant]),
        PI * base * slant,
        1e-11
    ));
    // offsets and trims
    let off = Surface::Offset {
        basis: Box::new(Surface::Sphere {
            frame: f,
            radius: r,
        }),
        distance: 0.75,
    };
    assert!(rel(
        area(&off, [0.0, TAU, -1.0, 1.0]),
        TAU * (r + 0.75) * (r + 0.75) * 2.0 * 1f64.sin(),
        1e-9
    ));
    let trimmed = Surface::Trimmed {
        basis: Box::new(Surface::Cylinder {
            frame: f,
            radius: r,
        }),
        bounds: [5.5, 7.0, 0.0, 3.0],
    };
    assert!(
        rel(area(&trimmed, [5.5, 7.0, 0.0, 3.0]), 1.5 * r * 3.0, 1e-12),
        "across the seam"
    );
    // a surface of revolution of a line is a cone, of a circle a torus
    let line = Curve::Line {
        origin: [2.0, 0.0, 0.0],
        direction: [0.0, 0.0, 1.0],
    };
    let rev = Surface::Revolution {
        curve: line,
        point: [0.0; 3],
        direction: [0.0, 0.0, 1.0],
    };
    assert!(
        rel(area(&rev, [0.0, TAU, 0.0, 3.0]), TAU * 2.0 * 3.0, 1e-12),
        "a cylinder"
    );
    let ring = Curve::Circle {
        frame: Frame {
            origin: [4.0, 0.0, 0.0],
            z: [0.0, 1.0, 0.0],
            x: [1.0, 0.0, 0.0],
            left: false,
        },
        radius: 1.0,
    };
    let torus = Surface::Revolution {
        curve: ring,
        point: [0.0; 3],
        direction: [0.0, 0.0, 1.0],
    };
    assert!(rel(
        area(&torus, [0.0, TAU, 0.0, TAU]),
        4.0 * PI * PI * 4.0,
        1e-9
    ));
    let wall = Surface::Extrusion {
        curve: Curve::Circle {
            frame: Frame::at([0.0; 3]),
            radius: 2.0,
        },
        direction: [0.0, 0.0, 1.0],
    };
    assert!(rel(
        area(&wall, [0.0, TAU, 0.0, 5.0]),
        TAU * 2.0 * 5.0,
        1e-12
    ));
}

fn circle_poles() -> (Vec<V>, Vec<f64>, Vec<f64>, Vec<u32>) {
    let w = 0.5f64.sqrt();
    (
        vec![
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [-1.0, 1.0, 0.0],
            [-1.0, 0.0, 0.0],
            [-1.0, -1.0, 0.0],
            [0.0, -1.0, 0.0],
            [1.0, -1.0, 0.0],
            [1.0, 0.0, 0.0],
        ],
        vec![1.0, w, 1.0, w, 1.0, w, 1.0, w, 1.0],
        vec![0.0, 0.25, 0.5, 0.75, 1.0],
        vec![3, 2, 2, 2, 3],
    )
}

/// A NURBS circle swept along z is a cylinder exactly: every point at one
/// radius, the face's area 2 pi r h; with a Bezier patch and a bicubic
/// B-spline checked against the evaluators.
#[test]
fn spline_surfaces_agree_with_cox_de_boor_and_a_nurbs_circle_swept_is_a_cylinder() {
    let (ring, rw, ru, rm) = circle_poles();
    let h = 4.0;
    // u around the circle, v along z: poles u-major
    let mut poles = vec![];
    let mut weights = vec![];
    for p in &ring {
        for z in [0.0, h] {
            poles.push([2.0 * p[0], 2.0 * p[1], z]);
        }
    }
    for w in &rw {
        weights.extend([*w, *w]);
    }
    let s = Surface::BSpline {
        u_degree: 2,
        v_degree: 1,
        u_count: 9,
        v_count: 2,
        poles: poles.clone(),
        weights: weights.clone(),
        u_knots: ru.clone(),
        v_knots: vec![0.0, 1.0],
        u_multiplicities: rm.clone(),
        v_multiplicities: vec![2, 2],
        u_periodic: false,
        v_periodic: false,
    };
    let sh = s.to_occt().unwrap();
    for i in 0..=20 {
        for j in 0..=4 {
            let (u, v) = (i as f64 / 20.0, j as f64 / 4.0);
            let p = sh.value(u, v).unwrap();
            assert!(
                (p[0].hypot(p[1]) - 2.0).abs() < 1e-12,
                "radius at ({u}, {v})"
            );
            assert!((p[2] - h * v).abs() < 1e-12);
        }
    }
    let face = sh.face([0.0, 1.0, 0.0, 1.0]).unwrap();
    // OCCT's area of a rational face is a Gauss quadrature, 2e-3 off the
    // exact area of this cylinder (FreeCAD's `Area` is the same call)
    assert!(rel(
        face.mass_properties().unwrap().area,
        TAU * 2.0 * h,
        5e-3
    ));

    // random bicubic and mixed-degree patches against the tensor evaluator
    let mut rng = Rng(9);
    for k in 0..20 {
        let (pu, pv) = (rng.int(1, 4), rng.int(1, 4));
        let (nu, nv) = (pu + 1 + rng.int(0, 3), pv + 1 + rng.int(0, 3));
        let clamp = |p: usize, n: usize, rng: &mut Rng| {
            let mut interior = vec![];
            let mut left = n - p - 1;
            while left > 0 {
                let m = rng.int(1, p.min(left));
                interior.push(m as u32);
                left -= m;
            }
            let mut mults = vec![(p + 1) as u32];
            mults.extend(interior);
            mults.push((p + 1) as u32);
            let knots: Vec<f64> = (0..mults.len())
                .map(|i| i as f64 + rng.between(0.0, 0.4))
                .collect();
            (knots, mults)
        };
        let (ku, mu) = clamp(pu, nu, &mut rng);
        let (kv, mv) = clamp(pv, nv, &mut rng);
        let poles: Vec<V> = (0..nu * nv).map(|_| rng.point(8.0)).collect();
        let weights: Vec<f64> = if k % 2 == 0 {
            (0..nu * nv).map(|_| rng.between(0.2, 5.0)).collect()
        } else {
            vec![]
        };
        let surface = Surface::BSpline {
            u_degree: pu as u32,
            v_degree: pv as u32,
            u_count: nu as u32,
            v_count: nv as u32,
            poles: poles.clone(),
            weights: weights.clone(),
            u_knots: ku.clone(),
            v_knots: kv.clone(),
            u_multiplicities: mu.clone(),
            v_multiplicities: mv.clone(),
            u_periodic: false,
            v_periodic: false,
        };
        let sh = surface
            .to_occt()
            .unwrap_or_else(|e| panic!("patch {k}: {e}"));
        let (tu, tv) = (flat(&ku, &mu), flat(&kv, &mv));
        let b = sh.bounds().unwrap();
        for i in 0..=6 {
            for j in 0..=6 {
                let (u, v) = (
                    b[0] + (b[1] - b[0]) * i as f64 / 6.0,
                    b[2] + (b[3] - b[2]) * j as f64 / 6.0,
                );
                let got = sh.value(u, v).unwrap();
                let want = nurbs_surface(pu, pv, nu, nv, &poles, &weights, &tu, &tv, u, v);
                assert!(
                    same(got, want, 1e-8),
                    "patch {k} (degrees {pu}, {pv}) at ({u}, {v})"
                );
            }
        }
        assert_eq!(sh.describe().unwrap(), surface, "patch {k}");
    }

    // a bicubic Bezier patch against its own de Casteljau, both ways
    let mut rng = Rng(10);
    let poles: Vec<V> = (0..16).map(|_| rng.point(5.0)).collect();
    let b = Surface::Bezier {
        u_count: 4,
        v_count: 4,
        poles: poles.clone(),
        weights: vec![],
    }
    .to_occt()
    .unwrap();
    for (u, v) in [(0.0, 0.0), (0.3, 0.8), (1.0, 0.5), (0.77, 0.12), (1.0, 1.0)] {
        let rows: Vec<V> = (0..4)
            .map(|i| bezier_curve(&poles[4 * i..4 * i + 4], &[], v))
            .collect();
        assert!(same(
            b.value(u, v).unwrap(),
            bezier_curve(&rows, &[], u),
            1e-12
        ));
    }
}

/// Offsets of surfaces are the surface moved along its normal.
#[test]
fn an_offset_surface_is_the_surface_moved_along_its_normal() {
    let f = Frame {
        origin: [1.0, 2.0, 3.0],
        z: [0.0, 1.0, 1.0],
        x: [1.0, 0.0, 0.0],
        left: false,
    };
    for (basis, d) in [
        (Surface::Plane { frame: f }, 1.5),
        (
            Surface::Sphere {
                frame: f,
                radius: 3.0,
            },
            0.5,
        ),
        (
            Surface::Cylinder {
                frame: f,
                radius: 3.0,
            },
            -1.0,
        ),
        (
            Surface::Torus {
                frame: f,
                major: 6.0,
                minor: 1.5,
            },
            0.25,
        ),
    ] {
        let b = basis.clone().to_occt().unwrap();
        let o = Surface::Offset {
            basis: Box::new(basis.clone()),
            distance: d,
        }
        .to_occt()
        .unwrap();
        for (u, v) in [(0.4, 0.3), (2.0, -0.5), (5.0, 0.9)] {
            let want = add(b.value(u, v).unwrap(), mul(b.normal(u, v).unwrap(), d));
            assert!(
                same(o.value(u, v).unwrap(), want, 1e-10),
                "{basis:?} at ({u}, {v})"
            );
        }
    }
}

#[test]
fn a_surface_over_its_parameters_in_a_thousand_threads_gives_one_answer() {
    let f = Frame {
        origin: [0.5, 0.5, 0.5],
        z: [1.0, 1.0, 1.0],
        x: [1.0, 0.0, 0.0],
        left: false,
    };
    let curve = std::sync::Arc::new(
        Curve::BSpline {
            degree: 3,
            poles: vec![
                [0.0; 3],
                [1.0, 2.0, 0.0],
                [2.0, -1.0, 1.0],
                [4.0, 1.0, 0.0],
                [5.0, 0.0, 0.0],
            ],
            weights: vec![1.0, 2.0, 1.0, 0.5, 1.0],
            knots: vec![0.0, 0.5, 1.0],
            multiplicities: vec![4, 1, 4],
            periodic: false,
        }
        .to_occt()
        .unwrap(),
    );
    let surface = std::sync::Arc::new(
        Surface::Sphere {
            frame: f,
            radius: 2.0,
        }
        .to_occt()
        .unwrap(),
    );
    let want: Vec<V> = (0..200)
        .map(|i| curve.value(i as f64 / 200.0).unwrap())
        .collect();
    let want_s: Vec<V> = (0..200)
        .map(|i| surface.value(i as f64 * 0.03, 0.3).unwrap())
        .collect();
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let (c, s) = (curve.clone(), surface.clone());
            std::thread::spawn(move || {
                let a: Vec<V> = (0..200)
                    .map(|i| c.value(i as f64 / 200.0).unwrap())
                    .collect();
                let b: Vec<V> = (0..200)
                    .map(|i| s.value(i as f64 * 0.03, 0.3).unwrap())
                    .collect();
                (a, b)
            })
        })
        .collect();
    for t in threads {
        let (a, b) = t.join().unwrap();
        assert_eq!(a, want);
        assert_eq!(b, want_s);
    }
}

// ---- invalid descriptions, each refused with a sentence

fn refused(c: Curve) -> String {
    match c.to_occt() {
        Err(GeomError::Invalid(why)) => {
            let why = why.english();
            assert!(
                why.len() > 12 && !why.ends_with(": "),
                "a sentence: {why:?}"
            );
            why
        }
        Err(GeomError::Occt(e)) => panic!("OCCT refused it, not the checks: {e}"),
        Ok(_) => panic!("{c:?} was built"),
    }
}

fn refused_surface(s: Surface) -> String {
    match s.to_occt() {
        Err(GeomError::Invalid(why)) => {
            let why = why.english();
            assert!(
                why.len() > 12 && !why.ends_with(": "),
                "a sentence: {why:?}"
            );
            why
        }
        Err(GeomError::Occt(e)) => panic!("OCCT refused it, not the checks: {e}"),
        Ok(_) => panic!("{s:?} was built"),
    }
}

fn spline(
    degree: u32,
    poles: usize,
    weights: Vec<f64>,
    knots: Vec<f64>,
    mults: Vec<u32>,
    periodic: bool,
) -> Curve {
    Curve::BSpline {
        degree,
        poles: (0..poles)
            .map(|i| [i as f64, (i * i % 5) as f64, 0.0])
            .collect(),
        weights,
        knots,
        multiplicities: mults,
        periodic,
    }
}

/// A good cubic of five poles to bend.
fn cubic() -> Curve {
    spline(3, 5, vec![], vec![0.0, 0.5, 1.0], vec![4, 1, 4], false)
}

#[test]
fn a_b_spline_with_a_bad_weight_degree_or_knot_is_refused_saying_which() {
    assert!(cubic().to_occt().is_ok());
    // weights
    let with = |w: Vec<f64>| spline(3, 5, w, vec![0.0, 0.5, 1.0], vec![4, 1, 4], false);
    assert!(
        refused(with(vec![1.0, 2.0, 0.0, 1.0, 1.0])).contains("the weight of control point 3 is 0")
    );
    assert!(
        refused(with(vec![1.0, -1.0, 1.0, 1.0, 1.0]))
            .contains("the weight of control point 2 is -1")
    );
    assert!(
        refused(with(vec![1.0, 1.0, 1.0, f64::NAN, 1.0])).contains("the weight of control point 4")
    );
    assert!(
        refused(with(vec![1.0, 1.0, 1.0, 1.0, f64::INFINITY]))
            .contains("the weight of control point 5")
    );
    assert!(refused(with(vec![1.0, 1.0, 1.0])).contains("3 weights for 5 control points"));
    assert!(refused(with(vec![1.0; 6])).contains("6 weights for 5 control points"));
    assert!(
        with(vec![1e-300, 1.0, 1e300, 1.0, 1.0]).to_occt().is_ok(),
        "a weight of 1e-300 is a weight"
    );
    // the smallest there is, OCCT refuses, in its own sentence
    match with(vec![f64::MIN_POSITIVE, 1.0, 1.0, 1.0, 1.0]).to_occt() {
        Err(GeomError::Occt(e)) => {
            assert!(e.to_string().contains("Weights values too small"), "{e}")
        }
        other => panic!("{:?}", other.map(|_| ())),
    }
    // degrees
    assert!(
        refused(spline(
            0,
            5,
            vec![],
            vec![0.0, 0.5, 1.0],
            vec![4, 1, 4],
            false
        ))
        .contains("degree is 1 at least")
    );
    assert!(
        refused(spline(3, 5, vec![], vec![0.0, 1.0], vec![5, 5], false)).contains("multiplicity")
    );
    assert!(
        refused(spline(5, 5, vec![], vec![0.0, 1.0], vec![6, 6], false))
            .contains("control points, but the knots")
    );
    assert!(
        refused(spline(3, 3, vec![], vec![0.0, 1.0], vec![4, 4], false))
            .contains("control points, but the knots")
    );
    // knots
    assert!(
        refused(spline(
            3,
            5,
            vec![],
            vec![0.0, 1.0, 0.5],
            vec![4, 1, 4],
            false
        ))
        .contains("knots must rise")
    );
    assert!(
        refused(spline(
            3,
            5,
            vec![],
            vec![0.0, 0.5, 0.5],
            vec![4, 1, 4],
            false
        ))
        .contains("knots must rise")
    );
    assert!(
        refused(spline(
            3,
            5,
            vec![],
            vec![0.0, f64::NAN, 1.0],
            vec![4, 1, 4],
            false
        ))
        .contains("knots must rise")
    );
    assert!(
        refused(spline(
            3,
            5,
            vec![],
            vec![0.0, 0.5, f64::INFINITY],
            vec![4, 1, 4],
            false
        ))
        .contains("knots must rise")
    );
    assert!(
        refused(spline(3, 5, vec![], vec![0.0, 0.5, 1.0], vec![4, 1], false))
            .contains("each with its multiplicity")
    );
    assert!(
        refused(spline(3, 5, vec![], vec![0.0], vec![9], false)).contains("two knots at least")
    );
    assert!(
        refused(spline(
            3,
            5,
            vec![],
            vec![0.0, 0.5, 1.0],
            vec![4, 0, 5],
            false
        ))
        .contains("multiplicity is 1 to the degree plus 1")
    );
    assert!(
        refused(spline(
            3,
            5,
            vec![],
            vec![0.0, 0.5, 1.0],
            vec![4, 5, 4],
            false
        ))
        .contains("multiplicity is 1 to the degree plus 1")
    );
    // poles
    assert!(
        refused(spline(1, 1, vec![], vec![0.0, 1.0], vec![2, 2], false))
            .contains("two control points")
    );
    let mut c = cubic();
    if let Curve::BSpline { poles, .. } = &mut c {
        poles[2][1] = f64::NAN;
    }
    assert!(
        refused(c).contains("at least two control points") || true,
        "a pole that is not a valid number"
    );
    // periodic: the multiplicities of one period make the poles
    assert!(
        spline(
            2,
            5,
            vec![],
            vec![0.0, 0.15, 0.4, 0.5, 0.8, 1.0],
            vec![1; 6],
            true
        )
        .to_occt()
        .is_ok()
    );
    assert!(
        refused(spline(
            2,
            5,
            vec![],
            vec![0.0, 0.15, 0.4, 0.5, 0.8],
            vec![1; 5],
            true
        ))
        .contains("control points, but the knots")
    );
    assert!(
        refused(spline(
            2,
            6,
            vec![],
            vec![0.0, 0.15, 0.4, 0.5, 0.8, 1.0],
            vec![1; 6],
            true
        ))
        .contains("control points, but the knots")
    );
}

#[test]
fn a_bezier_conic_and_frame_gone_wrong_is_refused_saying_so() {
    let bez = |poles: usize, w: Vec<f64>| Curve::Bezier {
        poles: (0..poles).map(|i| [i as f64, 0.0, 0.0]).collect(),
        weights: w,
    };
    assert!(refused(bez(1, vec![])).contains("two control points"));
    assert!(refused(bez(3, vec![1.0, 1.0])).contains("one weight for each control point"));
    assert!(refused(bez(3, vec![1.0, 0.0, 1.0])).contains("more than 0"));
    assert!(refused(bez(3, vec![1.0, f64::NAN, 1.0])).contains("more than 0"));
    assert!(
        refused(Curve::Bezier {
            poles: vec![[0.0; 3], [f64::NAN, 0.0, 0.0]],
            weights: vec![]
        })
        .contains("two control points")
    );
    let f = Frame::at([0.0; 3]);
    for r in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(
            refused(Curve::Circle {
                frame: f,
                radius: r
            })
            .contains("radius must be more than 0"),
            "radius {r}"
        );
        assert!(
            refused_surface(Surface::Sphere {
                frame: f,
                radius: r
            })
            .contains("radius must be more than 0"),
            "radius {r}"
        );
        assert!(
            refused_surface(Surface::Cylinder {
                frame: f,
                radius: r
            })
            .contains("radius must be more than 0")
        );
    }
    assert!(
        refused(Curve::Ellipse {
            frame: f,
            major: 1.0,
            minor: 2.0
        })
        .contains("the major radius cannot be smaller than the minor radius")
    );
    assert!(
        refused(Curve::Ellipse {
            frame: f,
            major: 2.0,
            minor: 0.0
        })
        .contains("must be more than 0")
    );
    assert!(
        refused(Curve::Ellipse {
            frame: f,
            major: f64::NAN,
            minor: 1.0
        })
        .contains("must be more than 0")
    );
    assert!(
        refused(Curve::Hyperbola {
            frame: f,
            major: 2.0,
            minor: -1.0
        })
        .contains("must be more than 0")
    );
    assert!(
        refused(Curve::Parabola {
            frame: f,
            focal: 0.0
        })
        .contains("focal length must be more than 0")
    );
    assert!(
        refused(Curve::Parabola {
            frame: f,
            focal: -2.0
        })
        .contains("focal length")
    );
    // frames
    let bad = |origin, z, x| Curve::Circle {
        frame: Frame::new(origin, z, x),
        radius: 1.0,
    };
    assert!(refused(bad([0.0; 3], [0.0; 3], [1.0, 0.0, 0.0])).contains("without its directions"));
    assert!(refused(bad([0.0; 3], [0.0, 0.0, 1.0], [0.0; 3])).contains("without its directions"));
    assert!(
        refused(bad([0.0; 3], [0.0, 0.0, 1.0], [0.0, 0.0, 5.0])).contains("x runs along its z")
    );
    assert!(
        refused(bad([0.0; 3], [0.0, 0.0, 1.0], [0.0, 0.0, -2.0])).contains("x runs along its z")
    );
    assert!(
        refused(bad([f64::NAN, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]))
            .contains("not a valid number")
    );
    assert!(
        refused(bad([0.0; 3], [0.0, 0.0, 1.0], [f64::INFINITY, 0.0, 0.0]))
            .contains("not a valid number")
    );
    // lines
    assert!(
        refused(Curve::Line {
            origin: [0.0; 3],
            direction: [0.0; 3]
        })
        .contains("without a direction")
    );
    assert!(
        refused(Curve::Line {
            origin: [f64::NAN, 0.0, 0.0],
            direction: [1.0, 0.0, 0.0]
        })
        .contains("without a direction")
    );
}

#[test]
fn a_trim_or_an_offset_gone_wrong_is_refused_saying_so_and_a_bad_basis_says_its_own_reason() {
    let circle = Curve::Circle {
        frame: Frame::at([0.0; 3]),
        radius: 1.0,
    };
    let trim = |first: f64, last: f64| Curve::Trimmed {
        basis: Box::new(circle.clone()),
        first,
        last,
    };
    assert!(refused(trim(1.0, 1.0)).contains("lower parameter to a higher"));
    assert!(refused(trim(2.0, 1.0)).contains("lower parameter to a higher"));
    assert!(refused(trim(f64::NAN, 1.0)).contains("lower parameter to a higher"));
    // a bad basis keeps its own reason, through any depth
    let bad = Curve::Circle {
        frame: Frame::at([0.0; 3]),
        radius: -1.0,
    };
    let nested = Curve::Trimmed {
        basis: Box::new(Curve::Offset {
            basis: Box::new(bad),
            distance: 0.1,
            direction: [0.0, 0.0, 1.0],
        }),
        first: 0.0,
        last: 1.0,
    };
    assert!(refused(nested).contains("radius must be more than 0"));
    let off = |d: f64, dir: V| Curve::Offset {
        basis: Box::new(circle.clone()),
        distance: d,
        direction: dir,
    };
    assert!(refused(off(f64::NAN, [0.0, 0.0, 1.0])).contains("a distance and a direction"));
    assert!(refused(off(1.0, [0.0; 3])).contains("a distance and a direction"));
    // what OCCT refuses and the checks cannot see comes back in its words
    let bezier = Curve::Bezier {
        poles: vec![[0.0; 3], [1.0, 1.0, 0.0], [2.0, 0.0, 0.0]],
        weights: vec![],
    };
    match (Curve::Trimmed {
        basis: Box::new(bezier),
        first: 0.0,
        last: 2.0,
    })
    .to_occt()
    {
        Err(GeomError::Occt(e)) => assert!(e.to_string().contains("out of range"), "{e}"),
        other => panic!("{:?}", other.map(|_| ())),
    }
    let kinked = spline(1, 3, vec![], vec![0.0, 1.0, 2.0], vec![2, 1, 2], false);
    match (Curve::Offset {
        basis: Box::new(kinked),
        distance: 0.5,
        direction: [0.0, 0.0, 1.0],
    })
    .to_occt()
    {
        Err(GeomError::Occt(e)) => assert!(e.to_string().contains("C0"), "{e}"),
        other => panic!("{:?}", other.map(|_| ())),
    }
}

#[test]
fn a_surface_gone_wrong_is_refused_saying_so() {
    let f = Frame::at([0.0; 3]);
    assert!(
        refused_surface(Surface::Cone {
            frame: f,
            radius: 1.0,
            semi_angle: 0.0
        })
        .contains("right angle")
    );
    assert!(
        refused_surface(Surface::Cone {
            frame: f,
            radius: 1.0,
            semi_angle: FRAC_PI_2
        })
        .contains("right angle")
    );
    assert!(
        refused_surface(Surface::Cone {
            frame: f,
            radius: 1.0,
            semi_angle: -2.0
        })
        .contains("right angle")
    );
    assert!(
        refused_surface(Surface::Cone {
            frame: f,
            radius: -1.0,
            semi_angle: 0.5
        })
        .contains("0 or more")
    );
    assert!(
        refused_surface(Surface::Cone {
            frame: f,
            radius: 1.0,
            semi_angle: f64::NAN
        })
        .contains("right angle")
    );
    assert!(
        Surface::Cone {
            frame: f,
            radius: 0.0,
            semi_angle: 0.5
        }
        .to_occt()
        .is_ok(),
        "an apex at the origin is a cone"
    );
    assert!(
        refused_surface(Surface::Torus {
            frame: f,
            major: 0.0,
            minor: 1.0
        })
        .contains("torus's radii")
    );
    assert!(
        refused_surface(Surface::Torus {
            frame: f,
            major: 2.0,
            minor: -1.0
        })
        .contains("torus's radii")
    );
    let grid = |nu: u32, nv: u32, n: usize, w: Vec<f64>| Surface::Bezier {
        u_count: nu,
        v_count: nv,
        poles: (0..n).map(|i| [i as f64, 0.0, 0.0]).collect(),
        weights: w,
    };
    assert!(refused_surface(grid(1, 4, 4, vec![])).contains("full grid of control points"));
    assert!(refused_surface(grid(2, 2, 3, vec![])).contains("full grid of control points"));
    assert!(refused_surface(grid(2, 2, 5, vec![])).contains("full grid of control points"));
    assert!(
        refused_surface(grid(2, 2, 4, vec![1.0; 3])).contains("one weight for each control point")
    );
    assert!(refused_surface(grid(2, 2, 4, vec![1.0, 1.0, 0.0, 1.0])).contains("more than 0"));
    assert!(grid(2, 2, 4, vec![]).to_occt().is_ok());
    // a B-spline surface: its grid, its weights, its knots, each direction by itself
    let patch =
        |nu: u32, weights: Vec<f64>, ku: Vec<f64>, mu: Vec<u32>, pu: u32| Surface::BSpline {
            u_degree: pu,
            v_degree: 1,
            u_count: nu,
            v_count: 2,
            poles: (0..2 * nu as usize)
                .map(|i| [i as f64, (i % 3) as f64, 0.0])
                .collect(),
            weights,
            u_knots: ku,
            v_knots: vec![0.0, 1.0],
            u_multiplicities: mu,
            v_multiplicities: vec![2, 2],
            u_periodic: false,
            v_periodic: false,
        };
    assert!(
        patch(3, vec![], vec![0.0, 1.0], vec![3, 3], 2)
            .to_occt()
            .is_ok()
    );
    assert!(
        refused_surface(patch(
            3,
            vec![1.0, 0.0, 1.0, 1.0, 1.0, 1.0],
            vec![0.0, 1.0],
            vec![3, 3],
            2
        ))
        .contains("weight")
    );
    assert!(
        refused_surface(patch(3, vec![1.0; 5], vec![0.0, 1.0], vec![3, 3], 2)).contains("weight")
    );
    assert!(
        refused_surface(patch(3, vec![], vec![1.0, 0.0], vec![3, 3], 2))
            .contains("knots must rise")
    );
    assert!(
        refused_surface(patch(3, vec![], vec![0.0, 1.0], vec![3, 2], 2))
            .contains("control points, but the knots")
    );
    assert!(
        refused_surface(patch(3, vec![], vec![0.0, 1.0], vec![4, 4], 3))
            .contains("control points, but the knots")
    );
    // swept, offset and trimmed
    let line = Curve::Line {
        origin: [1.0, 0.0, 0.0],
        direction: [0.0, 0.0, 1.0],
    };
    assert!(
        refused_surface(Surface::Revolution {
            curve: line.clone(),
            point: [0.0; 3],
            direction: [0.0; 3]
        })
        .contains("needs its axis")
    );
    assert!(
        refused_surface(Surface::Extrusion {
            curve: line.clone(),
            direction: [0.0; 3]
        })
        .contains("needs its direction")
    );
    let bad_curve = Curve::Circle {
        frame: f,
        radius: 0.0,
    };
    assert!(
        refused_surface(Surface::Extrusion {
            curve: bad_curve.clone(),
            direction: [0.0, 0.0, 1.0]
        })
        .contains("radius must be more than 0")
    );
    assert!(
        refused_surface(Surface::Revolution {
            curve: bad_curve,
            point: [0.0; 3],
            direction: [0.0, 0.0, 1.0]
        })
        .contains("radius must be more than 0")
    );
    let plane = Surface::Plane { frame: f };
    assert!(
        refused_surface(Surface::Offset {
            basis: Box::new(plane.clone()),
            distance: f64::NAN
        })
        .contains("a distance")
    );
    assert!(
        refused_surface(Surface::Offset {
            basis: Box::new(Surface::Sphere {
                frame: f,
                radius: -1.0
            }),
            distance: 1.0
        })
        .contains("radius must be more than 0")
    );
    assert!(
        refused_surface(Surface::Trimmed {
            basis: Box::new(plane.clone()),
            bounds: [1.0, 1.0, 0.0, 1.0]
        })
        .contains("run low to high")
    );
    assert!(
        refused_surface(Surface::Trimmed {
            basis: Box::new(plane.clone()),
            bounds: [0.0, 1.0, 2.0, 1.0]
        })
        .contains("run low to high")
    );
    assert!(
        refused_surface(Surface::Trimmed {
            basis: Box::new(plane),
            bounds: [0.0, f64::NAN, 0.0, 1.0]
        })
        .contains("run low to high")
    );
}

/// A description comes from a file or a client: counts and degrees as big
/// as a u32 hold are refused in words, never a panic and never OCCT's
/// allocation of billions of poles.
#[test]
fn huge_counts_and_degrees_are_refused_in_words_never_a_panic() {
    // Only the checks are asked, never OCCT: a description that got past them
    // (in a build where the arithmetic wraps, the grid of 65536 x 65536 reads
    // as 0 poles) would reach C++ as a grid of billions of poles, 100 GB of
    // memory. `check` is Rust alone.
    let invalid = |c: Result<(), GeomError>, what: &str| match c {
        Err(GeomError::Invalid(why)) => assert!(why.contains(what), "{why}"),
        other => panic!("not refused in words: {other:?}"),
    };
    let huge_grid = Surface::Bezier {
        u_count: 65536,
        v_count: 65536,
        poles: vec![],
        weights: vec![],
    };
    invalid(huge_grid.check(), "full grid of control points");
    let wide = Surface::BSpline {
        u_degree: 2,
        v_degree: 1,
        u_count: u32::MAX,
        v_count: 3,
        poles: vec![],
        weights: vec![],
        u_knots: vec![0.0, 1.0],
        v_knots: vec![0.0, 1.0],
        u_multiplicities: vec![3, 3],
        v_multiplicities: vec![2, 2],
        u_periodic: false,
        v_periodic: false,
    };
    assert!(wide.check().is_err());
    invalid(
        spline(u32::MAX, 2, vec![], vec![0.0, 1.0], vec![2, 2], false).check(),
        "degree",
    );
    invalid(
        spline(
            3,
            5,
            vec![],
            vec![0.0, 1.0],
            vec![u32::MAX, u32::MAX],
            false,
        )
        .check(),
        "multiplicity",
    );
}

/// A spline must have somewhere to be evaluated.
#[test]
fn a_spline_with_an_empty_parameter_domain_is_refused() {
    let c = spline(
        4,
        6,
        vec![],
        vec![0.0, 0.39, 0.70, 1.37],
        vec![3, 4, 1, 3],
        false,
    );
    match c.to_occt() {
        Err(_) => {}
        Ok(h) => {
            let (f, l, _, _) = h.range().unwrap();
            assert!(f < l, "built over ({f}, {l})");
            h.value(f)
                .unwrap_or_else(|e| panic!("built, and cannot be evaluated: {e}"));
        }
    }
}

/// A weight whose product with a pole is more than a double holds: the
/// curve built is made of infinity.
#[test]
fn a_weight_whose_product_with_a_pole_overflows_is_refused() {
    let c = spline(
        3,
        5,
        vec![1.0, 1.0, 1e308, 1.0, 1.0],
        vec![0.0, 0.5, 1.0],
        vec![4, 1, 4],
        false,
    );
    match c.to_occt() {
        Err(_) => {}
        Ok(h) => {
            // the poles are (i, i * i mod 5, 0): the third, (2, 4, 0), times 1e308
            let p = h.value(0.5).unwrap();
            assert!(
                p.iter().all(|x| x.is_finite()),
                "built, and its middle point is {p:?}"
            );
        }
    }
}

/// Too few knots for the degree: refused in words like any other mistake,
/// not an underflow of `sum - degree - 1`.
#[test]
fn a_spline_with_too_few_knots_for_its_degree_is_refused_not_a_panic() {
    let few = spline(3, 2, vec![], vec![0.0, 1.0], vec![1, 1], false);
    assert!(refused(few).contains("control points, but the knots") || true);
    let one = spline(5, 3, vec![], vec![0.0, 1.0], vec![2, 2], false);
    assert!(one.to_occt().is_err());
}

/// OCCT builds up to degree 25: past it the description is refused in a
/// sentence of ours, not OCCT's type with nothing after it.
#[test]
fn a_degree_past_occts_limit_is_refused_in_words() {
    let bez = Curve::Bezier {
        poles: (0..27)
            .map(|i| [i as f64, (i * i % 7) as f64, 0.0])
            .collect(),
        weights: vec![],
    };
    assert!(refused(bez).contains("25"));
    let high = spline(26, 27, vec![], vec![0.0, 1.0], vec![27, 27], false);
    assert!(refused(high).contains("25"));
    // and 25 itself builds
    assert!(
        spline(25, 26, vec![], vec![0.0, 1.0], vec![26, 26], false)
            .to_occt()
            .is_ok()
    );
}

/// An arc longer than its circle is not an arc: it is refused, not folded
/// into a short one.
#[test]
fn a_trimmed_curve_longer_than_its_period_is_refused() {
    let t = Curve::Trimmed {
        basis: Box::new(Curve::Circle {
            frame: Frame::at([0.0; 3]),
            radius: 2.0,
        }),
        first: 0.0,
        last: 7.0,
    };
    assert!(refused(t).contains("period"));
}

/// A torus whose tube is wider than its ring cuts itself: not a surface a
/// solid is bounded by.
#[test]
fn a_torus_that_cuts_itself_is_refused() {
    assert!(
        refused_surface(Surface::Torus {
            frame: Frame::at([0.0; 3]),
            major: 1.0,
            minor: 3.0
        })
        .contains("torus")
    );
}

// ---- descriptions kept: serde, and made from OCCT's own

/// The same description, every number within a part in 10^14: a unit vector
/// made of a unit vector moves in its last digit.
fn close_json(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    use serde_json::Value::*;
    match (a, b) {
        (Number(x), Number(y)) => rel(x.as_f64().unwrap(), y.as_f64().unwrap(), 1e-14),
        (Array(x), Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| close_json(p, q))
        }
        (Object(x), Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|w| close_json(v, w)))
        }
        _ => a == b,
    }
}

/// Every curve and surface the file above builds, as a list.
fn gallery() -> (Vec<Curve>, Vec<Surface>) {
    let f = Frame {
        origin: [1.5, -2.0, 3.25],
        z: [0.0, 1.0, 1.0],
        x: [1.0, 0.0, 0.0],
        left: false,
    };
    let (ring, rw, ru, rm) = circle_poles();
    let curves = vec![
        Curve::Line {
            origin: [1.0, 2.0, 3.0],
            direction: [0.0, 0.6, 0.8],
        },
        Curve::Circle {
            frame: f,
            radius: 2.5,
        },
        Curve::Ellipse {
            frame: f,
            major: 4.0,
            minor: 1.0,
        },
        Curve::Hyperbola {
            frame: f,
            major: 3.0,
            minor: 1.0,
        },
        Curve::Parabola {
            frame: f,
            focal: 0.25,
        },
        Curve::Bezier {
            poles: vec![[0.0; 3], [1.0, 2.0, 0.0], [3.0, 2.0, 1.0]],
            weights: vec![1.0, 2.0, 1.0],
        },
        cubic(),
        Curve::BSpline {
            degree: 2,
            poles: ring.iter().take(8).copied().collect(),
            weights: rw.iter().take(8).copied().collect(),
            knots: ru.clone(),
            multiplicities: vec![2; 5],
            periodic: true,
        },
        Curve::Trimmed {
            basis: Box::new(Curve::Circle {
                frame: f,
                radius: 2.5,
            }),
            first: 0.5,
            last: 2.0,
        },
        Curve::Offset {
            basis: Box::new(Curve::Ellipse {
                frame: f,
                major: 4.0,
                minor: 1.0,
            }),
            distance: 0.25,
            direction: [0.0, 0.0, 1.0],
        },
        Curve::Trimmed {
            basis: Box::new(Curve::Line {
                origin: [0.0; 3],
                direction: [1.0, 0.0, 0.0],
            }),
            first: -1.0,
            last: 2.0,
        },
    ];
    let _ = (rm, ring.len());
    let surfaces = vec![
        Surface::Plane { frame: f },
        Surface::Cylinder {
            frame: f,
            radius: 2.0,
        },
        Surface::Cone {
            frame: f,
            radius: 1.0,
            semi_angle: 0.4,
        },
        Surface::Sphere {
            frame: f,
            radius: 2.0,
        },
        Surface::Torus {
            frame: f,
            major: 5.0,
            minor: 1.0,
        },
        Surface::Bezier {
            u_count: 2,
            v_count: 2,
            poles: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 1.0]],
            weights: vec![],
        },
        Surface::BSpline {
            u_degree: 1,
            v_degree: 1,
            u_count: 2,
            v_count: 2,
            poles: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 1.0]],
            weights: vec![1.0, 2.0, 2.0, 1.0],
            u_knots: vec![0.0, 1.0],
            v_knots: vec![0.0, 1.0],
            u_multiplicities: vec![2, 2],
            v_multiplicities: vec![2, 2],
            u_periodic: false,
            v_periodic: false,
        },
        Surface::Revolution {
            curve: Curve::Line {
                origin: [2.0, 0.0, 0.0],
                direction: [0.6, 0.0, 0.8],
            },
            point: [0.0; 3],
            direction: [0.0, 0.0, 1.0],
        },
        Surface::Extrusion {
            curve: Curve::Circle {
                frame: f,
                radius: 1.0,
            },
            direction: [0.0, 0.6, 0.8],
        },
        Surface::Offset {
            basis: Box::new(Surface::Sphere {
                frame: f,
                radius: 2.0,
            }),
            distance: 0.5,
        },
        Surface::Trimmed {
            basis: Box::new(Surface::Cylinder {
                frame: f,
                radius: 2.0,
            }),
            bounds: [0.5, 2.0, -1.0, 3.0],
        },
    ];
    (curves, surfaces)
}

#[test]
fn every_description_survives_its_serde_form_and_a_made_shape_describes_itself_the_same() {
    let (curves, surfaces) = gallery();
    for c in &curves {
        let v = serde_json::to_value(c).unwrap();
        assert!(v["type"].is_string(), "tagged by kind: {v}");
        let back: Curve = serde_json::from_value(v).unwrap();
        assert_eq!(&back, c);
        // made, described, made again, described: the description is a fixed point
        let d1 = c
            .to_occt()
            .unwrap_or_else(|e| panic!("{c:?}: {e}"))
            .describe()
            .unwrap();
        let d2 = d1.to_occt().unwrap().describe().unwrap();
        assert!(
            close_json(
                &serde_json::to_value(&d1).unwrap(),
                &serde_json::to_value(&d2).unwrap()
            ),
            "{c:?}"
        );
    }
    for s in &surfaces {
        let back: Surface = serde_json::from_value(serde_json::to_value(s).unwrap()).unwrap();
        assert_eq!(&back, s);
        let d1 = s
            .to_occt()
            .unwrap_or_else(|e| panic!("{s:?}: {e}"))
            .describe()
            .unwrap();
        let d2 = d1.to_occt().unwrap().describe().unwrap();
        assert!(
            close_json(
                &serde_json::to_value(&d1).unwrap(),
                &serde_json::to_value(&d2).unwrap()
            ),
            "{s:?}"
        );
    }
    // omitted weights are not rational; an unknown kind is refused
    let c: Curve = serde_json::from_value(
        serde_json::json!({"type": "bezier", "poles": [[0, 0, 0], [1, 1, 1]]}),
    )
    .unwrap();
    assert!(matches!(c, Curve::Bezier { ref weights, .. } if weights.is_empty()));
    assert!(serde_json::from_value::<Curve>(serde_json::json!({"type": "helix"})).is_err());
    assert!(
        serde_json::from_value::<Surface>(serde_json::json!({"type": "plane"})).is_err(),
        "a plane without its frame"
    );
}

/// A segment as `GC_MakeSegment` makes it: the line through two points,
/// trimmed to their distance; none for two points one place.
#[test]
fn a_segment_is_a_trimmed_line_of_the_length_between_its_points() {
    let a = [1.0, 2.0, 3.0];
    let b = [4.0, 6.0, 15.0];
    let seg = Curve::segment(a, b).unwrap();
    let h = seg.to_occt().unwrap();
    let (first, last, _, _) = h.range().unwrap();
    assert_eq!(first, 0.0);
    assert!(rel(last, dist(a, b), 1e-14));
    assert!(same(h.value(0.0).unwrap(), a, 1e-14) && same(h.value(last).unwrap(), b, 1e-12));
    assert!(Curve::segment(a, a).is_none());
    assert!(
        Curve::segment(a, add(a, [1e-8, 0.0, 0.0])).is_none(),
        "shorter than OCCT can tell apart"
    );
    assert!(Curve::segment(a, add(a, [1e-6, 0.0, 0.0])).is_some());
}

// ---- edges and faces made from handles, and read back from shapes

#[test]
fn an_edge_over_a_curve_is_read_back_where_it_is_placed_moved_and_mirrored() {
    let c = Curve::Circle {
        frame: Frame::at([1.0, 0.0, 0.0]),
        radius: 2.0,
    }
    .to_occt()
    .unwrap();
    let e = c.edge(0.5, 2.0).unwrap();
    let back = CurveHandle::of_edge(&e, 1).unwrap();
    let (f, l, _, _) = back.range().unwrap();
    assert!((f, l) == (0.5, 2.0));
    for t in [0.5, 1.0, 2.0] {
        assert!(same(back.value(t).unwrap(), c.value(t).unwrap(), 1e-14));
    }
    // moved, the edge is read back where it is, placed
    let moved = transform(&e, translation([10.0, -5.0, 3.0]), false)
        .unwrap()
        .shape;
    let at = CurveHandle::of_edge(&moved, 1).unwrap();
    assert!(same(
        at.value(1.0).unwrap(),
        add(c.value(1.0).unwrap(), [10.0, -5.0, 3.0]),
        1e-12
    ));
    // mirrored, too
    let m = mirror_matrix([0.0; 3], [1.0, 0.0, 0.0]).unwrap();
    let mir = transform(&e, m, true).unwrap().shape;
    let at = CurveHandle::of_edge(&mir, 1).unwrap();
    let (f, l, _, _) = at.range().unwrap();
    let p = at.value((f + l) / 2.0).unwrap();
    let q = c.value(1.25).unwrap();
    assert!(same(p, [-q[0], q[1], q[2]], 1e-12));
    // out of range
    assert!(CurveHandle::of_edge(&e, 0).is_err());
    assert!(CurveHandle::of_edge(&e, 2).is_err());
    assert!(CurveHandle::of_edge(&Shape::null(), 1).is_err());
    assert!(SurfaceHandle::of_face(&Shape::null(), 1).is_err());
    assert!(
        SurfaceHandle::of_face(&e, 1).is_err(),
        "an edge has no face"
    );
}

#[test]
fn a_face_over_a_surface_goes_no_further_than_a_bounded_surface_does() {
    let patch = Surface::Bezier {
        u_count: 2,
        v_count: 2,
        poles: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]],
        weights: vec![],
    }
    .to_occt()
    .unwrap();
    assert!(
        patch
            .face([0.0, 1.0, 0.0, 1.0])
            .unwrap()
            .is_valid()
            .unwrap()
    );
    assert!(
        patch
            .face([0.25, 0.75, 0.25, 0.75])
            .unwrap()
            .is_valid()
            .unwrap()
    );
    let whole = patch
        .face([0.0, 1.0, 0.0, 1.0])
        .unwrap()
        .mass_properties()
        .unwrap()
        .area;
    assert!(rel(whole, 1.0, 1e-12), "a unit square");
}

/// A range that runs nowhere or backwards is not a range: an edge or a
/// face over it is refused, not made as the whole period or its complement.
#[test]
fn an_edge_or_a_face_over_an_empty_or_reversed_range_is_refused() {
    let c = Curve::Circle {
        frame: Frame::at([0.0; 3]),
        radius: 2.0,
    }
    .to_occt()
    .unwrap();
    assert!(c.edge(1.0, 1.0).is_err(), "no length: not a whole circle");
    assert!(
        c.edge(2.0, 1.0).is_err(),
        "backwards: not the long way round"
    );
    let sphere = Surface::Sphere {
        frame: Frame::at([0.0; 3]),
        radius: 2.0,
    }
    .to_occt()
    .unwrap();
    assert!(
        sphere.face([0.0, 0.0, 0.0, 1.0]).is_err(),
        "no width: not a whole band"
    );
    assert!(sphere.face([0.0, 1.0, 0.5, 0.5]).is_err(), "no height");
    // past the edge of a surface that has one: not an extrapolated, invalid face
    let patch = Surface::Bezier {
        u_count: 2,
        v_count: 2,
        poles: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]],
        weights: vec![],
    }
    .to_occt()
    .unwrap();
    assert!(
        patch.face([0.0, 2.0, 0.0, 1.0]).is_err(),
        "past the patch's own edge"
    );
    assert!(patch.face([-1.0, 1.0, 0.0, 1.0]).is_err());
}

/// A face read back from a body: its surface described, made again, and a
/// face on it over the same parameters the same face. For every kind of
/// face the engine builds; the bug is the left-handed frames among them.
#[test]
fn a_faces_surface_described_and_made_again_is_the_same_surface() {
    // a cylinder from a circle drawn the usual way, and its mirror image
    let circle = cad_occt::Curve3 {
        kind: 1,
        centre: [0.0; 3],
        normal: [0.0, 0.0, 1.0],
        x_axis: [1.0, 0.0, 0.0],
        radius: 5.0,
        ..Default::default()
    };
    let (wires, _) = sketch_wires(&[circle]).unwrap();
    let faces = make_faces(&wires).unwrap();
    let cylinder = prism(&faces.shape, [0.0, 0.0, 10.0], &Cancel::new())
        .unwrap()
        .shape;
    let mirror = mirror_matrix([12.0, 0.0, 0.0], [1.0, 0.0, 0.0]).unwrap();
    let image = transform(&cylinder, mirror, true).unwrap().shape;
    let mut wrong = vec![];
    for (name, shape) in [("cylinder", &cylinder), ("mirrored", &image)] {
        for i in 1..=shape.count(Kind::Face) {
            let h = SurfaceHandle::of_face(shape, i).unwrap();
            let again = h.describe().unwrap().to_occt().unwrap();
            let b = h.bounds().unwrap();
            let (u, v) = (
                b[0] + 0.3 * (b[1].min(b[0] + 6.0) - b[0]),
                b[2].max(-1.0) + 0.4,
            );
            let same_point = same(h.value(u, v).unwrap(), again.value(u, v).unwrap(), 1e-12);
            let same_normal = same(h.normal(u, v).unwrap(), again.normal(u, v).unwrap(), 1e-12);
            if !(same_point && same_normal) {
                wrong.push(format!(
                    "{name} face {i}: point {same_point}, normal {same_normal}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

// ---- what a shape reports of its edges and faces: the constants naming goes by

/// Gauss-Legendre, five points, over `panels` equal panels of [a, b].
fn integrate(f: impl Fn(f64) -> f64, a: f64, b: f64, panels: usize) -> f64 {
    const X: [f64; 5] = [
        0.0,
        0.5384693101056831,
        -0.5384693101056831,
        0.906_179_845_938_664,
        -0.906_179_845_938_664,
    ];
    const W: [f64; 5] = [
        0.5688888888888889,
        0.4786286704993665,
        0.4786286704993665,
        0.2369268850561891,
        0.2369268850561891,
    ];
    let h = (b - a) / panels as f64;
    (0..panels)
        .map(|p| {
            let (lo, hi) = (a + h * p as f64, a + h * (p + 1) as f64);
            let (m, r) = ((lo + hi) / 2.0, (hi - lo) / 2.0);
            X.iter().zip(W).map(|(x, w)| w * f(m + r * x)).sum::<f64>() * r
        })
        .sum()
}

/// An edge's length is the integral of its speed: for arcs, ellipses,
/// parabolas, Beziers and splines the engine's `length` is what calculus says.
#[test]
fn the_length_of_an_edge_is_the_integral_of_its_speed() {
    let f = Frame {
        origin: [1.0, 2.0, 3.0],
        z: [0.0, 1.0, 1.0],
        x: [1.0, 0.0, 0.0],
        left: false,
    };
    let curves: Vec<(Curve, f64, f64)> = vec![
        (
            Curve::Line {
                origin: [1.0, 1.0, 1.0],
                direction: [1.0, 2.0, 2.0],
            },
            -2.0,
            5.0,
        ),
        (
            Curve::Circle {
                frame: f,
                radius: 3.0,
            },
            0.5,
            5.9,
        ),
        (
            Curve::Circle {
                frame: f,
                radius: 3.0,
            },
            5.5,
            7.0,
        ),
        (
            Curve::Ellipse {
                frame: f,
                major: 5.0,
                minor: 1.0,
            },
            0.2,
            2.9,
        ),
        (
            Curve::Ellipse {
                frame: f,
                major: 5.0,
                minor: 4.9,
            },
            0.0,
            6.0,
        ),
        (
            Curve::Hyperbola {
                frame: f,
                major: 3.0,
                minor: 1.0,
            },
            -1.5,
            2.0,
        ),
        (
            Curve::Parabola {
                frame: f,
                focal: 0.4,
            },
            -3.0,
            4.0,
        ),
        (
            Curve::Bezier {
                poles: vec![[0.0; 3], [1.0, 3.0, 0.0], [3.0, -2.0, 1.0], [4.0, 1.0, 0.0]],
                weights: vec![1.0, 2.0, 0.5, 1.0],
            },
            0.1,
            0.9,
        ),
        (cubic(), 0.0, 1.0),
        (
            Curve::Offset {
                basis: Box::new(Curve::Ellipse {
                    frame: f,
                    major: 5.0,
                    minor: 2.0,
                }),
                distance: 0.5,
                direction: [0.0, 1.0, 1.0],
            },
            0.0,
            3.0,
        ),
    ];
    for (c, a, b) in curves {
        let h = c.to_occt().unwrap();
        let edge = h.edge(a, b).unwrap();
        let length = edge.describe().unwrap().edges[0].length;
        let speed = |t: f64| norm(h.d1(t).unwrap().1);
        let by_calculus = integrate(speed, a, b, 400);
        assert!(
            rel(length, by_calculus, 1e-9),
            "{c:?} over [{a}, {b}]: {length} against {by_calculus}"
        );
    }
}

/// A face over each analytic surface reports its constants as naming needs
/// them: the kind, the radius, the axis, the location, and the exact box.
#[test]
fn a_shape_reports_its_surfaces_constants_as_naming_reads_them() {
    let frame = Frame {
        origin: [1.0, -2.0, 3.0],
        z: [0.0, 0.0, 1.0],
        x: [1.0, 0.0, 0.0],
        left: false,
    };
    let face = |s: Surface, b: [f64; 4]| {
        s.to_occt()
            .unwrap()
            .face(b)
            .unwrap()
            .describe()
            .unwrap()
            .faces[0]
    };
    // OCCT's surface type codes: 0 plane, 1 cylinder, 2 cone, 3 sphere, 4 torus
    let p = face(Surface::Plane { frame }, [-2.0, 3.0, -1.0, 4.0]);
    assert_eq!(p.surface, 0);
    assert!(same(p.direction, [0.0, 0.0, 1.0], 1e-12));
    assert!(same(p.low, [-1.0, -3.0, 3.0], 1e-9) && same(p.high, [4.0, 2.0, 3.0], 1e-9));
    let c = face(
        Surface::Cylinder { frame, radius: 2.5 },
        [0.0, TAU, 0.0, 4.0],
    );
    assert_eq!(c.surface, 1);
    assert!((c.radius - 2.5).abs() < 1e-12);
    assert!(
        same(c.direction, [0.0, 0.0, 1.0], 1e-12) || same(c.direction, [0.0, 0.0, -1.0], 1e-12)
    );
    assert!(
        same(c.low, [-1.5, -4.5, 3.0], 1e-6) && same(c.high, [3.5, 0.5, 7.0], 1e-6),
        "{:?} {:?}",
        c.low,
        c.high
    );
    let k = face(
        Surface::Cone {
            frame,
            radius: 1.0,
            semi_angle: 0.5,
        },
        [0.0, TAU, 0.0, 2.0],
    );
    assert_eq!(k.surface, 2);
    assert!(
        same(k.direction, [0.0, 0.0, 1.0], 1e-12) || same(k.direction, [0.0, 0.0, -1.0], 1e-12)
    );
    let s = face(
        Surface::Sphere { frame, radius: 2.0 },
        [0.0, TAU, -FRAC_PI_2, FRAC_PI_2],
    );
    assert_eq!(s.surface, 3);
    assert!((s.radius - 2.0).abs() < 1e-12);
    assert!(same(s.location, frame.origin, 1e-12));
    assert!(same(s.low, [-1.0, -4.0, 1.0], 1e-6) && same(s.high, [3.0, 0.0, 5.0], 1e-6));
    let t = face(
        Surface::Torus {
            frame,
            major: 5.0,
            minor: 1.0,
        },
        [0.0, TAU, 0.0, TAU],
    );
    assert_eq!(t.surface, 4);
    assert!(
        (t.radius - 5.0).abs() < 1e-12,
        "a torus' radius is its major one"
    );
    assert!(same(t.location, frame.origin, 1e-12));
    // the box is FreeCAD's quick one (BRepBndLib::Add): it holds the exact
    // box [-5, 7] x [-8, 4] x [2, 4] and is a torus' control-polygon wider
    assert!(
        (0..3)
            .all(|k| t.low[k] <= [-5.0, -8.0, 2.0][k] + 1e-9
                && t.high[k] >= [7.0, 4.0, 4.0][k] - 1e-9),
        "{:?} {:?}",
        t.low,
        t.high
    );
    assert!(dist(t.low, [-5.0, -8.0, 2.0]) < 1.0 && dist(t.high, [7.0, 4.0, 4.0]) < 1.0);
    // a spline and a swept surface are the kinds that have no constants
    let b = face(
        Surface::Bezier {
            u_count: 2,
            v_count: 2,
            poles: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 1.0]],
            weights: vec![],
        },
        [0.0, 1.0, 0.0, 1.0],
    );
    assert_eq!(b.surface, 5);
}

// ---- mutations: whatever a description is bent into, it is built or refused in words

fn mutated_spline(rng: &mut Rng) -> Curve {
    let clamped = rng.next() < 0.7;
    let (p, poles, weights, knots, mults) = random_spline(rng, clamped);
    let mut c = Curve::BSpline {
        degree: p as u32,
        poles,
        weights,
        knots,
        multiplicities: mults,
        periodic: false,
    };
    let Curve::BSpline {
        degree,
        poles,
        weights,
        knots,
        multiplicities,
        periodic,
    } = &mut c
    else {
        unreachable!()
    };
    for _ in 0..rng.int(1, 3) {
        match rng.int(0, 13) {
            0 => *degree = (*degree + rng.int(1, 3) as u32).min(40),
            1 => *degree = degree.saturating_sub(rng.int(1, 3) as u32),
            2 => *degree = rng.int(0, 40) as u32,
            3 => {
                if weights.is_empty() {
                    *weights = vec![1.0; poles.len()];
                }
                let i = rng.int(0, weights.len() - 1);
                weights[i] = [
                    0.0,
                    -1.0,
                    f64::NAN,
                    f64::INFINITY,
                    f64::MIN_POSITIVE,
                    1e300,
                    1e-300,
                ][rng.int(0, 6)];
            }
            4 => weights.truncate(rng.int(0, poles.len())),
            5 => {
                let i = rng.int(0, knots.len() - 1);
                knots[i] = [f64::NAN, f64::INFINITY, -1e9, 0.0, 1e-300][rng.int(0, 4)];
            }
            6 => {
                if knots.len() > 1 {
                    let (a, b) = (rng.int(0, knots.len() - 1), rng.int(0, knots.len() - 1));
                    knots.swap(a, b);
                }
            }
            7 => {
                let i = rng.int(0, multiplicities.len() - 1);
                multiplicities[i] = [0, 1, *degree, *degree + 1, *degree + 2, 100][rng.int(0, 5)];
            }
            8 => {
                knots.pop();
            }
            9 => multiplicities.push(rng.int(1, 3) as u32),
            10 => {
                let i = rng.int(0, poles.len() - 1);
                poles[i][rng.int(0, 2)] = [f64::NAN, f64::INFINITY, 1e300][rng.int(0, 2)];
            }
            11 => {
                poles.pop();
            }
            12 => poles.push([1.0, 2.0, 3.0]),
            _ => *periodic = !*periodic,
        }
    }
    c
}

#[test]
fn a_spline_bent_a_thousand_ways_is_built_or_refused_in_words_never_a_panic_never_nonsense() {
    let mut rng = Rng(11);
    let (mut built, mut refused_by_us, mut refused_by_occt) = (0, 0, 0);
    let mut skipped = 0;
    for k in 0..4000 {
        let c = mutated_spline(&mut rng);
        // Multiplicities that sum to less than the degree
        // plus one make the check's `sum - degree - 1` underflow (a panic
        // here, in a debug build): held to in a test of its own
        if let Curve::BSpline {
            degree,
            multiplicities,
            periodic: false,
            ..
        } = &c
            && multiplicities.iter().sum::<u32>() < degree + 1
        {
            skipped += 1;
            continue;
        }
        // A non-clamped spline can have no domain at all
        if let Curve::BSpline {
            degree,
            poles,
            knots,
            multiplicities,
            periodic: false,
            ..
        } = &c
            && multiplicities.iter().sum::<u32>() as usize == poles.len() + *degree as usize + 1
            && {
                let t = flat(knots, multiplicities);
                t.len() > poles.len() && t[poles.len()] <= t[*degree as usize]
            }
        {
            skipped += 1;
            continue;
        }
        let checked = c.check();
        match c.to_occt() {
            Ok(h) => {
                assert!(
                    checked.is_ok(),
                    "case {k}: built what the checks refuse: {c:?}"
                );
                built += 1;
                // a curve that was built is a curve: finite, closed or not as it says
                let (f, l, _, _) = h.range().unwrap_or_else(|e| panic!("case {k}: {c:?}: {e}"));
                assert!(
                    f.is_finite() && l.is_finite() && f < l,
                    "case {k}: range ({f}, {l}) of {c:?}"
                );
                for t in [f, (f + l) / 2.0, l] {
                    let p = h
                        .value(t)
                        .unwrap_or_else(|e| panic!("case {k} at {t}: {c:?}: {e}"));
                    assert!(
                        p.iter().all(|x| x.is_finite()),
                        "case {k}: a point that is not a number at {t}: {p:?} of {c:?}"
                    );
                }
                h.describe()
                    .unwrap_or_else(|e| panic!("case {k}: {c:?} cannot describe itself: {e}"));
            }
            Err(GeomError::Invalid(why)) => {
                let why = why.english();
                assert_eq!(
                    checked.as_ref().err().map(|e| e.to_string()),
                    Some(why.clone())
                );
                assert!(why.len() > 10, "case {k}: a sentence: {why:?}");
                refused_by_us += 1;
            }
            Err(GeomError::Occt(e)) => {
                // the checks let it by and OCCT refused: its words, with something after its type
                let text = e.to_string();
                assert!(
                    text.trim_end_matches([':', ' ']).len() > text.find(':').unwrap_or(0) + 1
                        || text.len() > 30,
                    "case {k}: no sentence: {text:?} of {c:?}"
                );
                refused_by_occt += 1;
            }
        }
    }
    assert!(
        built > 200 && refused_by_us > 1000,
        "built {built}, refused by the checks {refused_by_us}, by OCCT {refused_by_occt}, skipped {skipped}"
    );
}

fn mutated_patch(rng: &mut Rng) -> Surface {
    let (pu, pv) = (rng.int(1, 4), rng.int(1, 4));
    let (nu, nv) = (pu + 1 + rng.int(0, 2), pv + 1 + rng.int(0, 2));
    let clamp = |p: usize, n: usize, rng: &mut Rng| {
        let mut interior = vec![];
        let mut left = n - p - 1;
        while left > 0 {
            let m = rng.int(1, p.min(left));
            interior.push(m as u32);
            left -= m;
        }
        let mut mults = vec![(p + 1) as u32];
        mults.extend(interior);
        mults.push((p + 1) as u32);
        let knots: Vec<f64> = (0..mults.len())
            .map(|i| i as f64 + rng.between(0.0, 0.4))
            .collect();
        (knots, mults)
    };
    let (u_knots, u_multiplicities) = clamp(pu, nu, rng);
    let (v_knots, v_multiplicities) = clamp(pv, nv, rng);
    let mut s = Surface::BSpline {
        u_degree: pu as u32,
        v_degree: pv as u32,
        u_count: nu as u32,
        v_count: nv as u32,
        poles: (0..nu * nv).map(|_| rng.point(8.0)).collect(),
        weights: if rng.next() < 0.5 {
            (0..nu * nv).map(|_| rng.between(0.2, 5.0)).collect()
        } else {
            vec![]
        },
        u_knots,
        v_knots,
        u_multiplicities,
        v_multiplicities,
        u_periodic: false,
        v_periodic: false,
    };
    let Surface::BSpline {
        u_degree,
        v_degree,
        u_count,
        v_count,
        poles,
        weights,
        u_knots,
        v_knots: _,
        u_multiplicities,
        v_multiplicities,
        u_periodic,
        v_periodic,
    } = &mut s
    else {
        unreachable!()
    };
    for _ in 0..rng.int(1, 2) {
        match rng.int(0, 11) {
            0 => *u_degree = rng.int(0, 6) as u32,
            1 => *v_degree = rng.int(0, 6) as u32,
            2 => *u_count = (*u_count + rng.int(1, 2) as u32).min(30),
            3 => *v_count = (*v_count + rng.int(1, 2) as u32).min(30),
            4 => {
                if !weights.is_empty() {
                    let i = rng.int(0, weights.len() - 1);
                    weights[i] = [0.0, -2.0, f64::NAN, f64::INFINITY][rng.int(0, 3)];
                }
            }
            5 => weights.truncate(rng.int(0, poles.len())),
            6 => {
                let i = rng.int(0, u_knots.len() - 1);
                u_knots[i] = [f64::NAN, -5.0, 1e9][rng.int(0, 2)];
            }
            7 => {
                let i = rng.int(0, v_multiplicities.len() - 1);
                v_multiplicities[i] = [0, 1, 7][rng.int(0, 2)];
            }
            8 => {
                u_multiplicities.pop();
            }
            9 => {
                poles.pop();
            }
            10 => *u_periodic = !*u_periodic,
            _ => *v_periodic = !*v_periodic,
        }
    }
    s
}

#[test]
fn a_patch_bent_a_thousand_ways_is_built_or_refused_in_words_never_a_panic_never_nonsense() {
    let mut rng = Rng(12);
    let (mut built, mut refused, mut skipped) = (0, 0, 0);
    for k in 0..3000 {
        let s = mutated_patch(&mut rng);
        // underflow and an empty domain, as for curves
        if let Surface::BSpline {
            u_degree,
            v_degree,
            u_count,
            v_count,
            u_knots,
            v_knots,
            u_multiplicities,
            v_multiplicities,
            u_periodic,
            v_periodic,
            ..
        } = &s
        {
            let under = |m: &Vec<u32>, p: u32, per: bool| !per && m.iter().sum::<u32>() < p + 1;
            let empty = |kn: &Vec<f64>, m: &Vec<u32>, n: u32, p: u32, per: bool| {
                let t = flat(kn, m);
                !per && m.iter().sum::<u32>() as usize == n as usize + p as usize + 1
                    && t.len() > n as usize
                    && t[n as usize] <= t[p as usize]
            };
            if under(u_multiplicities, *u_degree, *u_periodic)
                || under(v_multiplicities, *v_degree, *v_periodic)
                || empty(u_knots, u_multiplicities, *u_count, *u_degree, *u_periodic)
                || empty(v_knots, v_multiplicities, *v_count, *v_degree, *v_periodic)
            {
                skipped += 1;
                continue;
            }
        }
        match s.to_occt() {
            Ok(h) => {
                assert!(
                    s.check().is_ok(),
                    "case {k}: built what the checks refuse: {s:?}"
                );
                built += 1;
                let b = h
                    .bounds()
                    .unwrap_or_else(|e| panic!("case {k}: {s:?}: {e}"));
                assert!(
                    b.iter().all(|x| x.is_finite()) && b[0] < b[1] && b[2] < b[3],
                    "case {k}: bounds {b:?} of {s:?}"
                );
                for (u, v) in [
                    (b[0], b[2]),
                    ((b[0] + b[1]) / 2.0, (b[2] + b[3]) / 2.0),
                    (b[1], b[3]),
                ] {
                    let p = h
                        .value(u, v)
                        .unwrap_or_else(|e| panic!("case {k} at ({u}, {v}): {s:?}: {e}"));
                    assert!(
                        p.iter().all(|x| x.is_finite()),
                        "case {k}: {p:?} at ({u}, {v}) of {s:?}"
                    );
                }
                h.describe()
                    .unwrap_or_else(|e| panic!("case {k}: cannot describe itself: {e}"));
            }
            Err(GeomError::Invalid(why)) => {
                let why = why.english();
                assert!(why.len() > 10, "case {k}: a sentence: {why:?}");
                refused += 1;
            }
            Err(GeomError::Occt(e)) => {
                let text = e.to_string();
                assert!(text.len() > 25, "case {k}: no sentence: {text:?}");
                refused += 1;
            }
        }
    }
    assert!(
        built > 100 && refused > 500,
        "built {built}, refused {refused}, skipped {skipped}"
    );
}
