//! B-splines in the solver: a plain spline's weights are
//! held and no freedom; a rational one's are; a spline through points can
//! be fully defined; its control points shown take dimensions that move
//! its weights, positive ones; periodic and repeated-knot splines solve;
//! a hundred poles solve fast; a relation to a spline holds on the curve,
//! not on its extension (ignored).

mod common;

use common::*;

fn zigzag(n: usize, seed: u64) -> Vec<P> {
    let mut rng = Rng::new(seed);
    (0..n)
        .map(|i| {
            [
                i as f64 * rng.range(6.0, 12.0),
                rng.range(-10.0, 10.0) + if i % 2 == 0 { 0.0 } else { 7.0 },
            ]
        })
        .collect()
}

/// A plain spline of any degree and size has two freedoms a pole and its
/// weights none.
#[test]
fn a_plain_splines_freedom_is_two_a_pole_whatever_its_degree() {
    for degree in 1..=5usize {
        for n in (degree + 1)..=(degree + 9) {
            let mut b = Builder::default();
            let sp = b.geo(corpus::spline(&zigzag(n, n as u64), degree), false);
            let s = solved(&b);
            assert_eq!(
                s.solve.status,
                SolveStatus::Ok,
                "degree {degree}, {n} poles"
            );
            assert_eq!(s.solve.dof, 2 * n as i32, "degree {degree}, {n} poles");
            assert_eq!(weights_of(geo(&s, sp)), vec![1.0; n]);
            // moved by a pole: the weights are not touched
            let mut t = s.clone();
            let mut solver = cad_gcs::Solver::new();
            cad_gcs::solve_with(&mut solver, &mut t, None);
            cad_gcs::drag_with(
                &mut solver,
                &mut t,
                GeoId(sp),
                Pos::End,
                [50.0, 20.0],
                &[],
                None,
            );
            assert_eq!(
                weights_of(geo(&t, sp)),
                vec![1.0; n],
                "degree {degree}, {n} poles dragged"
            );
        }
    }
}

/// A rational spline's weights are freedoms and stay what they are,
/// positive, to the bit, through a solve that moves its poles.
#[test]
fn a_rational_splines_weights_are_freedoms_and_are_kept() {
    let poles = zigzag(5, 77);
    let weights = vec![1.0, 2.5, 0.4, 1.7, 1.0];
    let mut b = Builder::default();
    let g = Geometry::BSpline {
        poles: poles.clone(),
        weights: weights.clone(),
        knots: vec![0.0, 0.5, 1.0],
        multiplicities: vec![4, 1, 4],
        degree: 3,
        periodic: false,
    };
    let sp = b.geo(g, false);
    b.r2(K::Coincident, at(sp, Pos::Start), origin());
    let l = b.line([80.0, 0.0], [90.0, 5.0]);
    b.r2(K::Coincident, at(sp, Pos::End), at(l, Pos::Start));
    let mut s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert_eq!(
        s.solve.dof,
        3 * 5 + 4 - 4,
        "x, y and a weight a pole; a line's four; the joins take four"
    );
    assert_eq!(weights_of(geo(&s, sp)), weights);
    assert!(dist(point_of(&s, sp, Pos::Start), [0.0, 0.0]) < 1e-9);
    // dragged: the weights do not move
    let mut solver = cad_gcs::Solver::new();
    cad_gcs::solve_with(&mut solver, &mut s, None);
    for k in 1..=30 {
        cad_gcs::drag_with(
            &mut solver,
            &mut s,
            GeoId(l),
            Pos::End,
            [90.0 + k as f64, 5.0 - 0.5 * k as f64],
            &[],
            None,
        );
        assert_eq!(weights_of(geo(&s, sp)), weights, "step {k}");
    }
}

/// A spline through points as the Spline tool draws it: its start on the
/// origin, its end and a point on it for each freedom left, placed by
/// their coordinates: fully defined, whatever the degree and the number
/// of poles, and back on the curve it was drawn off.
#[test]
fn a_spline_through_points_is_fully_defined_at_any_size() {
    for degree in [2usize, 3, 4] {
        for n in (degree + 1)..=(degree + 7) {
            let mut poles = zigzag(n, 100 + n as u64);
            poles[0] = [0.0, 0.0];
            let g = corpus::spline(&poles, degree);
            let mut b = Builder::default();
            let sp = b.geo(g.clone(), false);
            b.r2(K::Coincident, at(sp, Pos::Start), origin());
            let place = |b: &mut Builder, p: P| {
                let q = b.point(p);
                b.dim(K::DistanceX, origin(), Some(at(q, Pos::Start)), p[0]);
                b.dim(K::DistanceY, origin(), Some(at(q, Pos::Start)), p[1]);
                q
            };
            let end = place(&mut b, poles[n - 1]);
            b.r2(K::Coincident, at(sp, Pos::End), at(end, Pos::Start));
            // 2n unknowns: the start (2) and the end (2) held, 2n - 4 left
            let inner = 2 * n - 4;
            for i in 0..inner {
                let u = (i + 1) as f64 / (inner + 1) as f64;
                let q = place(&mut b, corpus::spline_point(&g, u));
                b.r2(K::PointOnCurve, at(q, Pos::Start), edge(sp));
            }
            let mut rng = Rng::new(n as u64);
            let mut drawn = b.s.clone();
            for item in &mut drawn.geometry {
                item.geometry = corpus::jitter(&item.geometry, 0.05, &mut rng);
            }
            let s = solve_state(&drawn);
            let tag = format!("degree {degree}, {n} poles");
            assert_eq!(s.solve.status, SolveStatus::Ok, "{tag}: {:?}", s.solve);
            assert_eq!(s.solve.dof, 0, "{tag}");
            assert_eq!(weights_of(geo(&s, sp)), vec![1.0; n], "{tag}");
            // every placed point is on the curve it was placed on
            for q in (0..)
                .take_while(|&q| (q as usize) < s.geometry.len())
                .filter(|&q| matches!(geo(&s, q), Geometry::Point { .. }))
            {
                let p = point_of(&s, q, Pos::Start);
                let near_ = distance_to_spline(geo(&s, sp), p);
                assert!(near_ < 1e-6, "{tag}: point {q} is {near_} off the curve");
            }
        }
    }
}

/// Control points shown take dimensions, the first circle's radius its
/// weight: a heavier pole pulls the curve towards it, a weight is never
/// negative (a dimension of -1 is refused), and the other weights follow
/// the first through the Equal relations.
#[test]
fn weights_set_through_the_shown_control_points_pull_the_curve_and_stay_positive() {
    let mut b = Builder::default();
    let sp = b.geo(corpus::spline(&zigzag(5, 9), 3), false);
    corpus::show_control_points(&mut b, sp);
    let plain = solved(&b);
    assert_eq!(plain.solve.status, SolveStatus::Ok, "{:?}", plain.solve);
    // the middle pole's circle made heavier: the weight is its radius
    let middle = sp + 3;
    let Geometry::Circle { center, .. } = *geo(&plain, middle) else {
        panic!()
    };
    let mid_before = corpus::spline_point(geo(&plain, sp), 0.5);
    let mut heavy = b.clone();
    // free the circle from the Equal chain and give it its own weight
    heavy.s.constraints.retain(|c| {
        !(c.kind == K::Equal
            && (c.first.geo.0 == middle || c.second.is_some_and(|s| s.geo.0 == middle)))
    });
    heavy.dim(K::Radius, edge(middle), None, 4.0);
    let s = solved(&heavy);
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    let w = weights_of(geo(&s, sp));
    assert!(near(w[2], 4.0, 1e-9), "{w:?}");
    assert!(w.iter().all(|x| *x > 0.0));
    let mid_after = corpus::spline_point(geo(&s, sp), 0.5);
    assert!(
        dist(mid_after, center) < dist(mid_before, center) - 1e-3,
        "the curve is pulled to the heavy pole: {mid_before:?} then {mid_after:?}"
    );
    // a negative weight cannot be: not solved, the curve as it was
    let mut neg = b.clone();
    neg.s.constraints.retain(|c| {
        !(c.kind == K::Equal
            && (c.first.geo.0 == middle || c.second.is_some_and(|s| s.geo.0 == middle)))
    });
    neg.dim(K::Radius, edge(middle), None, -1.0);
    let before = neg.s.clone();
    let t = solve_state(&neg.s);
    if matches!(t.solve.status, SolveStatus::Ok | SolveStatus::Redundant) {
        assert!(
            weights_of(geo(&t, sp)).iter().all(|x| *x > 0.0),
            "{:?}",
            weights_of(geo(&t, sp))
        );
    } else {
        assert_eq!(off(&t, &before), 0.0);
    }
}

/// A closed (periodic) spline, one with knots repeated, one of degree 1
/// and one of degree 5: each solves, keeps its make (poles, knots,
/// multiplicities, degree, periodic), and holds a point on it.
#[test]
fn periodic_repeated_knot_and_extreme_degree_splines_solve_and_keep_their_make() {
    // periodic: 6 poles round a ring, degree 3, uniform knots
    let ring: Vec<P> = (0..6)
        .map(|i| {
            let a = i as f64 * std::f64::consts::TAU / 6.0;
            [20.0 * a.cos(), 20.0 * a.sin()]
        })
        .collect();
    let periodic = Geometry::BSpline {
        poles: ring,
        weights: vec![],
        knots: vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
        multiplicities: vec![1; 7],
        degree: 3,
        periodic: true,
    };
    // repeated interior knot: C0 at the middle, degree 3 (multiplicity 3)
    let corner = Geometry::BSpline {
        poles: zigzag(7, 21),
        weights: vec![],
        knots: vec![0.0, 0.5, 1.0],
        multiplicities: vec![4, 3, 4],
        degree: 3,
        periodic: false,
    };
    for (name, g) in [
        ("periodic", periodic),
        ("a corner", corner),
        ("degree 1", corpus::spline(&zigzag(8, 5), 1)),
        ("degree 5", corpus::spline(&zigzag(9, 6), 5)),
    ] {
        let mut b = Builder::default();
        let sp = b.geo(g.clone(), false);
        let pt = b.point(corpus::spline_point(&g, 0.3));
        let q = b.point([0.0, 0.0]);
        b.r2(K::PointOnCurve, at(pt, Pos::Start), edge(sp));
        b.dim(
            K::DistanceX,
            origin(),
            Some(at(pt, Pos::Start)),
            corpus::spline_point(&g, 0.3)[0],
        );
        let _ = q;
        let s = solved(&b);
        assert!(
            matches!(s.solve.status, SolveStatus::Ok),
            "{name}: {:?}",
            s.solve
        );
        let (
            Geometry::BSpline {
                poles: p0,
                knots: k0,
                multiplicities: m0,
                degree: d0,
                periodic: r0,
                ..
            },
            Geometry::BSpline {
                poles: p1,
                knots: k1,
                multiplicities: m1,
                degree: d1,
                periodic: r1,
                ..
            },
        ) = (&g, geo(&s, sp))
        else {
            panic!()
        };
        assert_eq!(
            (p0.len(), k0, m0, d0, r0),
            (p1.len(), k1, m1, d1, r1),
            "{name}: its make changed"
        );
        assert!(p1.iter().flatten().all(|x| x.is_finite()), "{name}");
        assert_met(&s, 1e-7);
    }
}

/// A hundred poles: solved, and a drag of its end a few milliseconds.
#[test]
fn a_spline_of_a_hundred_poles_solves_and_drags_in_milliseconds() {
    let n = 100;
    let mut b = Builder::default();
    let sp = b.geo(corpus::spline(&zigzag(n, 3), 3), false);
    b.r2(K::Coincident, at(sp, Pos::Start), origin());
    let t0 = std::time::Instant::now();
    let mut s = solved(&b);
    let solve = t0.elapsed();
    assert_eq!(s.solve.status, SolveStatus::Ok);
    assert_eq!(s.solve.dof, 2 * n as i32 - 2);
    let mut solver = cad_gcs::Solver::new();
    cad_gcs::solve_with(&mut solver, &mut s, None);
    let mut times = vec![];
    for k in 1..=40 {
        let t = std::time::Instant::now();
        cad_gcs::drag_with(
            &mut solver,
            &mut s,
            GeoId(sp),
            Pos::End,
            [900.0 + k as f64, 10.0],
            &[],
            None,
        );
        times.push(t.elapsed());
    }
    times.sort();
    eprintln!("solve {solve:?}, drag median {:?}", times[20]);
    assert!(solve.as_millis() < 200, "{solve:?}");
    assert!(times[20].as_millis() < 50, "{:?}", times[20]);
}

/// A point made to lie on a spline lies on the curve, between its ends,
/// not on the polynomial continued beyond them.
#[test]
fn a_point_made_to_lie_on_a_spline_lies_on_the_curve_between_its_ends() {
    let mut b = Builder::default();
    let sp = b.geo(corpus::spline(&zigzag(5, 41), 3), false);
    let p = b.point([3.0, 40.0]);
    b.r2(K::PointOnCurve, at(p, Pos::Start), edge(sp));
    let s = solved(&b);
    assert!(
        matches!(s.solve.status, SolveStatus::Ok | SolveStatus::Redundant),
        "{:?}",
        s.solve
    );
    let q = point_of(&s, p, Pos::Start);
    let off_curve = (0..=20000)
        .map(|k| dist(q, corpus::spline_point(geo(&s, sp), k as f64 / 20000.0)))
        .fold(f64::MAX, f64::min);
    assert!(
        off_curve < 1e-4,
        "{off_curve} from the curve between its ends"
    );
}
