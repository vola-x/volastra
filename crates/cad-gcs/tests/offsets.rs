//! An offset's ties: Offset Entities' curves held to the
//! curves they offset, one distance for all of them, each tie's sign its
//! side (more than 0 to the left of the way its source runs, into an arc
//! or an ellipse; less than 0 to its right). A line stays parallel
//! at the distance, an arc about the same centre that much larger or
//! smaller, a spline that far from its spline or ellipse at its control
//! points' Greville places, a corner's round about the corner; ends no
//! other relation names abreast of their source's. Each follows its
//! source and the distance, and an offset of a fixed curve is defined,
//! nothing redundant. A size given on an offset moves its source, the offset
//! staying whole.

use cad_gcs::solve;
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind, GeoId, GeoRef, Geometry, GeometryItem, Point2,
    PointPos, SketchState, SolveStatus,
};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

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

/// Adds curves, each fixed where it is (a source the offset follows).
fn fixed(s: &mut SketchState, curves: Vec<Geometry>) {
    for g in curves {
        let id = s.geometry.len() as i32;
        s.geometry.push(GeometryItem {
            id: GeoId(id),
            geometry: g,
            construction: false,
        });
        push(s, ConstraintKind::Fix, &[edge(id)], None);
    }
}

fn add(s: &mut SketchState, g: Geometry) -> i32 {
    let id = s.geometry.len() as i32;
    s.geometry.push(GeometryItem {
        id: GeoId(id),
        geometry: g,
        construction: false,
    });
    id
}

/// The offset of `pairs` (source, offset), `d` (its sign the side), one
/// relation: each tie's third the first offset curve.
fn offset(s: &mut SketchState, pairs: &[(GeoRef, i32)], d: f64) {
    let first = pairs[0].1;
    for &(from, to) in pairs {
        push(
            s,
            ConstraintKind::Offset,
            &[from, edge(to), edge(first)],
            Some(d),
        );
    }
}

/// The offset's distance made `d`, each tie keeping its side.
fn set_distance(s: &mut SketchState, d: f64) {
    for c in &mut s.constraints {
        if c.kind == ConstraintKind::Offset {
            c.value = c.value.map(|v| v.signum() * d);
        }
    }
}

fn line(a: Point2, b: Point2) -> Geometry {
    Geometry::Line { start: a, end: b }
}

fn arc(c: Point2, r: f64, a0: f64, a1: f64) -> Geometry {
    Geometry::Arc {
        center: c,
        radius: r,
        start_angle: a0,
        end_angle: a1,
    }
}

fn ends(s: &SketchState, i: i32) -> (Point2, Point2) {
    match s.geometry[i as usize].geometry {
        Geometry::Line { start, end } => (start, end),
        ref g => panic!("a line, not {g:?}"),
    }
}

fn round(s: &SketchState, i: i32) -> (Point2, f64, f64, f64) {
    match s.geometry[i as usize].geometry {
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => (center, radius, start_angle, end_angle),
        ref g => panic!("an arc, not {g:?}"),
    }
}

fn near(a: Point2, b: Point2) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

fn settled(s: &SketchState) {
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    assert!(s.solve.redundant.is_empty(), "{:?}", s.solve);
    assert!(s.solve.conflicting.is_empty(), "{:?}", s.solve);
    assert!(s.solve.malformed.is_empty(), "{:?}", s.solve);
}

/// A 20 square offset 5 out, its corners joined where the offsets'
/// lines cross: defined, nothing redundant; the distance made 8, every
/// side moves out; the square made 30, the offset follows.
#[test]
fn a_squares_offset_follows_its_distance_and_its_square() {
    let mut s = SketchState::default();
    let square = |w: f64| {
        vec![
            line([0.0, 0.0], [w, 0.0]),
            line([w, 0.0], [w, w]),
            line([w, w], [0.0, w]),
            line([0.0, w], [0.0, 0.0]),
        ]
    };
    fixed(&mut s, square(20.0));
    let out: Vec<i32> = [
        line([-5.0, -5.0], [25.0, -5.0]),
        line([25.0, -5.0], [25.0, 25.0]),
        line([25.0, 25.0], [-5.0, 25.0]),
        line([-5.0, 25.0], [-5.0, -5.0]),
    ]
    .into_iter()
    .map(|g| add(&mut s, g))
    .collect();
    for k in 0..4 {
        push(
            &mut s,
            ConstraintKind::Coincident,
            &[
                at(out[k], PointPos::End),
                at(out[(k + 1) % 4], PointPos::Start),
            ],
            None,
        );
    }
    // out of a counter-clockwise square is to its sides' right
    let pairs: Vec<(GeoRef, i32)> = (0..4).map(|k| (edge(k as i32), out[k])).collect();
    offset(&mut s, &pairs, -5.0);
    solve(&mut s);
    settled(&s);
    assert_eq!(s.solve.dof, 0, "{:?}", s.solve);
    assert!(
        near(ends(&s, out[0]).0, [-5.0, -5.0]),
        "{:?}",
        ends(&s, out[0])
    );

    set_distance(&mut s, 8.0);
    solve(&mut s);
    settled(&s);
    assert!(
        near(ends(&s, out[0]).0, [-8.0, -8.0]),
        "{:?}",
        ends(&s, out[0])
    );
    assert!(
        near(ends(&s, out[2]).0, [28.0, 28.0]),
        "{:?}",
        ends(&s, out[2])
    );

    for (k, g) in square(30.0).into_iter().enumerate() {
        s.geometry[k].geometry = g;
    }
    solve(&mut s);
    settled(&s);
    assert!(
        near(ends(&s, out[1]).1, [38.0, 38.0]),
        "{:?}",
        ends(&s, out[1])
    );
    assert!(
        near(ends(&s, out[3]).0, [-8.0, 38.0]),
        "{:?}",
        ends(&s, out[3])
    );
}

/// A slot (two lines, two half circles 5 round) offset 2 out: no join
/// between the offsets where the slot is smooth, each end held abreast
/// of its source's: defined, nothing redundant (a coincident where a line
/// touches an arc is a double root, which the solver calls redundant).
/// The slot made longer, the offset follows.
#[test]
fn a_slots_offset_is_held_at_its_smooth_joins_without_a_relation() {
    let mut s = SketchState::default();
    let slot = |w: f64| {
        vec![
            line([0.0, 0.0], [w, 0.0]),
            arc([w, 5.0], 5.0, -FRAC_PI_2, FRAC_PI_2),
            line([w, 10.0], [0.0, 10.0]),
            arc([0.0, 5.0], 5.0, FRAC_PI_2, 3.0 * FRAC_PI_2),
        ]
    };
    fixed(&mut s, slot(20.0));
    let out = [
        add(&mut s, line([0.0, -2.0], [20.0, -2.0])),
        add(&mut s, arc([20.0, 5.0], 7.0, -FRAC_PI_2, FRAC_PI_2)),
        add(&mut s, line([20.0, 12.0], [0.0, 12.0])),
        add(&mut s, arc([0.0, 5.0], 7.0, FRAC_PI_2, 3.0 * FRAC_PI_2)),
    ];
    let pairs: Vec<(GeoRef, i32)> = (0..4).map(|k| (edge(k as i32), out[k])).collect();
    offset(&mut s, &pairs, -2.0);
    solve(&mut s);
    settled(&s);
    assert_eq!(s.solve.dof, 0, "{:?}", s.solve);

    for (k, g) in slot(32.0).into_iter().enumerate() {
        s.geometry[k].geometry = g;
    }
    solve(&mut s);
    settled(&s);
    assert!(
        near(ends(&s, out[0]).1, [32.0, -2.0]),
        "{:?}",
        ends(&s, out[0])
    );
    let (c, r, a0, a1) = round(&s, out[1]);
    assert!(near(c, [32.0, 5.0]) && (r - 7.0).abs() < 1e-6, "{c:?} {r}");
    assert!((a0 + FRAC_PI_2).abs() < 1e-6 && (a1 - FRAC_PI_2).abs() < 1e-6);
    // in: the slot's offset 2 inside it, every tie to its left
    for c in &mut s.constraints {
        if c.kind == ConstraintKind::Offset {
            c.value = Some(2.0);
        }
    }
    s.geometry[out[1] as usize].geometry = arc([32.0, 5.0], 3.0, -FRAC_PI_2, FRAC_PI_2);
    s.geometry[out[3] as usize].geometry = arc([0.0, 5.0], 3.0, FRAC_PI_2, 3.0 * FRAC_PI_2);
    s.geometry[out[0] as usize].geometry = line([0.0, 2.0], [32.0, 2.0]);
    s.geometry[out[2] as usize].geometry = line([32.0, 8.0], [0.0, 8.0]);
    solve(&mut s);
    settled(&s);
    assert!((round(&s, out[1]).1 - 3.0).abs() < 1e-6);
    set_distance(&mut s, 4.0);
    solve(&mut s);
    settled(&s);
    assert!(
        (round(&s, out[3]).1 - 1.0).abs() < 1e-6,
        "{:?}",
        round(&s, out[3])
    );
    assert!(
        near(ends(&s, out[2]).0, [32.0, 6.0]),
        "{:?}",
        ends(&s, out[2])
    );
}

/// An L turning left, offset 5 to its right, outside the corner: the
/// corner's round about it, 5 round, square to both lines, the lines'
/// offsets ending abreast of the corner where the round meets them:
/// defined, nothing redundant; the corner moved, the round follows.
#[test]
fn a_corners_round_follows_the_corner() {
    let mut s = SketchState::default();
    let ell = |x: f64| vec![line([0.0, 0.0], [x, 0.0]), line([x, 0.0], [x, 20.0])];
    fixed(&mut s, ell(20.0));
    let a = add(&mut s, line([0.0, -5.0], [20.0, -5.0]));
    let b = add(&mut s, line([25.0, 0.0], [25.0, 20.0]));
    let r = add(&mut s, arc([20.0, 0.0], 5.0, -FRAC_PI_2, 0.0));
    offset(&mut s, &[(edge(0), a), (edge(1), b)], -5.0);
    push(
        &mut s,
        ConstraintKind::Offset,
        &[at(0, PointPos::End), edge(r), at(1, PointPos::Start)],
        Some(5.0),
    );
    solve(&mut s);
    settled(&s);
    assert_eq!(s.solve.dof, 0, "{:?}", s.solve);

    for (k, g) in ell(30.0).into_iter().enumerate() {
        s.geometry[k].geometry = g;
    }
    solve(&mut s);
    settled(&s);
    let (c, radius, a0, a1) = round(&s, r);
    assert!(
        near(c, [30.0, 0.0]) && (radius - 5.0).abs() < 1e-6,
        "{c:?} {radius}"
    );
    let start = |t: f64| [c[0] + radius * t.cos(), c[1] + radius * t.sin()];
    assert!(
        near(start(a0), ends(&s, a).1),
        "{:?} {:?}",
        start(a0),
        ends(&s, a)
    );
    assert!(
        near(start(a1), ends(&s, b).0),
        "{:?} {:?}",
        start(a1),
        ends(&s, b)
    );
}

/// The cubic B-spline through `poles` (clamped, uniform knots).
fn spline(poles: Vec<Point2>) -> Geometry {
    let n = poles.len();
    let spans = n - 3;
    let mut knots = vec![];
    let mut mults = vec![];
    for k in 0..=spans {
        knots.push(k as f64);
        mults.push(if k == 0 || k == spans { 4 } else { 1 });
    }
    Geometry::BSpline {
        weights: vec![1.0; n],
        poles,
        knots,
        multiplicities: mults,
        degree: 3,
        periodic: false,
    }
}

/// A clamped cubic's point and its way at `u` (de Boor, by differences).
fn value(g: &Geometry, u: f64) -> (Point2, Point2) {
    let Geometry::BSpline {
        poles,
        knots,
        multiplicities,
        ..
    } = g
    else {
        panic!("a spline");
    };
    let flat: Vec<f64> = knots
        .iter()
        .zip(multiplicities)
        .flat_map(|(k, m)| std::iter::repeat_n(*k, *m as usize))
        .collect();
    let point = |u: f64| -> Point2 {
        let p = 3;
        let mut k = p;
        while k + 1 < poles.len() && flat[k + 1] <= u {
            k += 1;
        }
        let mut d: Vec<Point2> = (0..=p).map(|j| poles[j + k - p]).collect();
        for r in 1..=p {
            for j in (r..=p).rev() {
                let lo = flat[j + k - p];
                let a = (u - lo) / (flat[j + 1 + k - r] - lo);
                d[j] = [
                    d[j - 1][0] * (1.0 - a) + d[j][0] * a,
                    d[j - 1][1] * (1.0 - a) + d[j][1] * a,
                ];
            }
        }
        d[p]
    };
    let (a, b) = (flat[0], flat[flat.len() - 1]);
    let h = 1e-6 * (b - a);
    let (u0, u1) = ((u - h).max(a), (u + h).min(b));
    let (p0, p1) = (point(u0), point(u1));
    (point(u), [p1[0] - p0[0], p1[1] - p0[1]])
}

/// Greville places of a clamped cubic with `n` poles on uniform knots.
fn sites(n: usize) -> Vec<f64> {
    let spans = n - 3;
    let mut flat = vec![0.0; 4];
    flat.extend((1..spans).map(|k| k as f64));
    flat.extend(vec![spans as f64; 4]);
    (0..n)
        .map(|i| flat[i + 1..=i + 3].iter().sum::<f64>() / 3.0)
        .collect()
}

/// A wavy cubic offset 2 to its left, the offset started crudely (its
/// source's poles moved up): the solve puts each of its Greville places 2
/// along the source's normal there, defined, nothing redundant; a pole
/// of the source moved, the offset follows it.
#[test]
fn a_splines_offset_follows_the_spline() {
    let mut s = SketchState::default();
    let wave = |h: f64| {
        spline(vec![
            [0.0, 0.0],
            [10.0, h],
            [20.0, -h],
            [30.0, h],
            [40.0, -h],
            [50.0, 0.0],
        ])
    };
    fixed(&mut s, vec![wave(6.0)]);
    let Geometry::BSpline { poles, .. } = wave(6.0) else {
        unreachable!()
    };
    let o = add(
        &mut s,
        spline(poles.iter().map(|p| [p[0], p[1] + 2.0]).collect()),
    );
    offset(&mut s, &[(edge(0), o)], 2.0);
    solve(&mut s);
    settled(&s);
    assert_eq!(s.solve.dof, 0, "{:?}", s.solve);
    let check = |s: &SketchState| {
        for u in sites(6) {
            let (q, way) = value(&s.geometry[0].geometry, u);
            let (p, _) = value(&s.geometry[o as usize].geometry, u);
            let len = way[0].hypot(way[1]);
            let n = [-way[1] / len, way[0] / len];
            let want = [q[0] + 2.0 * n[0], q[1] + 2.0 * n[1]];
            assert!(
                (p[0] - want[0]).hypot(p[1] - want[1]) < 1e-5,
                "at {u}: {p:?}, not {want:?}"
            );
        }
    };
    check(&s);
    s.geometry[0].geometry = wave(9.0);
    solve(&mut s);
    settled(&s);
    check(&s);
}

/// An ellipse 20 by 10 offset 3 out as a cubic on its own parameter (an
/// eighth of a turn a span): the cubic's Greville places 3 out along the
/// ellipse's normal; the ellipse made 24 across, the cubic follows.
#[test]
fn an_ellipses_offset_follows_the_ellipse() {
    let mut s = SketchState::default();
    let ellipse = |a: f64| Geometry::Ellipse {
        center: [0.0, 0.0],
        major_radius: a,
        minor_radius: 10.0,
        angle: 0.0,
    };
    fixed(&mut s, vec![ellipse(20.0)]);
    let spans = 8;
    let mut knots = vec![];
    let mut mults = vec![];
    for k in 0..=spans {
        knots.push(TAU * k as f64 / spans as f64);
        mults.push(if k == 0 || k == spans { 4 } else { 1 });
    }
    let n = spans + 3;
    // crude: on a circle 26 round
    let poles: Vec<Point2> = (0..n)
        .map(|i| {
            let t = TAU * i as f64 / (n - 1) as f64;
            [26.0 * t.cos(), 26.0 * t.sin()]
        })
        .collect();
    let o = add(
        &mut s,
        Geometry::BSpline {
            weights: vec![1.0; n],
            poles,
            knots: knots.clone(),
            multiplicities: mults.clone(),
            degree: 3,
            periodic: false,
        },
    );
    // out of a counter-clockwise ellipse is to its right
    offset(&mut s, &[(edge(0), o)], -3.0);
    solve(&mut s);
    settled(&s);
    assert_eq!(s.solve.dof, 0, "{:?}", s.solve);
    let check = |s: &SketchState, a: f64| {
        let flat: Vec<f64> = knots
            .iter()
            .zip(&mults)
            .flat_map(|(k, m)| std::iter::repeat_n(*k, *m as usize))
            .collect();
        for i in 0..n {
            let t = flat[i + 1..=i + 3].iter().sum::<f64>() / 3.0;
            let q = [a * t.cos(), 10.0 * t.sin()];
            let way = [-a * t.sin(), 10.0 * t.cos()];
            let len = way[0].hypot(way[1]);
            let out = [way[1] / len, -way[0] / len];
            let want = [q[0] + 3.0 * out[0], q[1] + 3.0 * out[1]];
            let (p, _) = value(&s.geometry[o as usize].geometry, t);
            assert!(
                (p[0] - want[0]).hypot(p[1] - want[1]) < 1e-5,
                "at {t}: {p:?}, not {want:?}"
            );
        }
    };
    check(&s, 20.0);
    s.geometry[0].geometry = ellipse(24.0);
    solve(&mut s);
    settled(&s);
    check(&s, 24.0);
    let _ = PI;
}

/// A line then a cubic turning left off its end, offset 3 to their left,
/// inside the corner: the line's offset cut where the cubic's crosses it,
/// joined there by a coincident, the cubic's offset starting there on the
/// true offset at a parameter of its own: defined, nothing redundant; the
/// corner moved, the join follows it.
#[test]
fn a_splines_offset_cut_at_a_corner_slides_along_its_offset() {
    let mut s = SketchState::default();
    let source = |y: f64| {
        vec![
            line([0.0, y], [40.0, y]),
            spline(vec![
                [40.0, y],
                [40.0, y + 10.0],
                [30.0, y + 20.0],
                [20.0, y + 30.0],
            ]),
        ]
    };
    fixed(&mut s, source(0.0));
    let l = add(&mut s, line([0.0, 3.0], [37.0, 3.0]));
    let c = add(
        &mut s,
        spline(vec![[37.0, 0.0], [37.0, 10.0], [27.0, 20.0], [17.0, 30.0]]),
    );
    push(
        &mut s,
        ConstraintKind::Coincident,
        &[at(l, PointPos::End), at(c, PointPos::Start)],
        None,
    );
    offset(&mut s, &[(edge(0), l), (edge(1), c)], 3.0);
    solve(&mut s);
    settled(&s);
    assert_eq!(s.solve.dof, 0, "{:?}", s.solve);
    let check = |s: &SketchState, y: f64| {
        let (a, b) = ends(s, l);
        assert!((a[1] - (y + 3.0)).abs() < 1e-6 && (b[1] - (y + 3.0)).abs() < 1e-6);
        assert!(
            (a[0] - 0.0).abs() < 1e-6,
            "abreast of its source's start: {a:?}"
        );
        let (start, _) = value(&s.geometry[c as usize].geometry, 0.0);
        assert!(near(start, b), "{start:?} {b:?}");
        // the join is 3 from the cubic, on its left
        let src = &s.geometry[1].geometry;
        let gap = (0..=2000)
            .map(|k| {
                let (q, _) = value(src, k as f64 / 2000.0);
                (q[0] - b[0]).hypot(q[1] - b[1])
            })
            .fold(f64::INFINITY, f64::min);
        assert!((gap - 3.0).abs() < 1e-3, "{gap}");
    };
    check(&s, 0.0);
    for (k, g) in source(-4.0).into_iter().enumerate() {
        s.geometry[k].geometry = g;
    }
    solve(&mut s);
    settled(&s);
    check(&s, -4.0);
}

/// A cubic with a sharp corner at a knot (straight along x to 30, then
/// straight up), offset 5 to its right, outside the corner: an offset of
/// each side of the knot, ending abreast of it, and the knot's round about
/// the curve's point there, square to the way in and out: defined,
/// nothing redundant; the curve moved, all of it follows.
#[test]
fn a_round_at_a_splines_sharp_knot_follows_the_knot() {
    let mut s = SketchState::default();
    let corner = |x: f64| Geometry::BSpline {
        poles: vec![
            [0.0, 0.0],
            [10.0, 0.0],
            [20.0, 0.0],
            [x, 0.0],
            [x, 10.0],
            [x, 20.0],
            [x, 30.0],
        ],
        weights: vec![1.0; 7],
        knots: vec![0.0, 1.0, 2.0],
        multiplicities: vec![4, 3, 4],
        degree: 3,
        periodic: false,
    };
    fixed(&mut s, vec![corner(30.0)]);
    let piece = |poles: Vec<Point2>, a: f64, b: f64| Geometry::BSpline {
        weights: vec![1.0; 4],
        poles,
        knots: vec![a, b],
        multiplicities: vec![4, 4],
        degree: 3,
        periodic: false,
    };
    let p1 = add(
        &mut s,
        piece(
            vec![[0.0, -5.0], [10.0, -5.0], [20.0, -5.0], [30.0, -5.0]],
            0.0,
            1.0,
        ),
    );
    let p2 = add(
        &mut s,
        piece(
            vec![[35.0, 0.0], [35.0, 10.0], [35.0, 20.0], [35.0, 30.0]],
            1.0,
            2.0,
        ),
    );
    let r = add(&mut s, arc([30.0, 0.0], 5.0, -FRAC_PI_2, 0.0));
    offset(&mut s, &[(edge(0), p1), (edge(0), p2)], -5.0);
    push(
        &mut s,
        ConstraintKind::Offset,
        &[edge(0), edge(r), edge(p1)],
        Some(5.0),
    );
    solve(&mut s);
    settled(&s);
    assert_eq!(s.solve.dof, 0, "{:?}", s.solve);
    let check = |s: &SketchState, x: f64| {
        let (c, radius, a0, a1) = round(s, r);
        assert!(
            near(c, [x, 0.0]) && (radius - 5.0).abs() < 1e-6,
            "{c:?} {radius}"
        );
        let on = |t: f64| [c[0] + radius * t.cos(), c[1] + radius * t.sin()];
        let (end1, _) = value(&s.geometry[p1 as usize].geometry, 1.0);
        let (start2, _) = value(&s.geometry[p2 as usize].geometry, 1.0);
        assert!(near(on(a0), end1), "{:?} {end1:?}", on(a0));
        assert!(near(on(a1), start2), "{:?} {start2:?}", on(a1));
        assert!(near(end1, [x, -5.0]) && near(start2, [x + 5.0, 0.0]));
    };
    check(&s, 30.0);
    s.geometry[0].geometry = corner(36.0);
    solve(&mut s);
    settled(&s);
    check(&s, 36.0);
}

/// A rectangle `w` by 30 from the origin, its right corners 6 round, held as
/// one drawn is (a corner on the origin, its lines along the axes, its rounds
/// tangent), and its offset 3 inside it.
fn rounded(w: f64) -> (SketchState, Vec<i32>) {
    let mut s = SketchState::default();
    let curves = |w: f64, d: f64| {
        [
            line([d, d], [w - 6.0, d]),
            arc([w - 6.0, 6.0], 6.0 - d, -FRAC_PI_2, 0.0),
            line([w - d, 6.0], [w - d, 24.0]),
            arc([w - 6.0, 24.0], 6.0 - d, 0.0, FRAC_PI_2),
            line([w - 6.0, 30.0 - d], [d, 30.0 - d]),
            line([d, 30.0 - d], [d, d]),
        ]
    };
    for g in curves(w, 0.0) {
        add(&mut s, g);
    }
    let out: Vec<i32> = curves(w, 3.0).into_iter().map(|g| add(&mut s, g)).collect();
    let origin = [at(0, PointPos::Start), at(-1, PointPos::Start)];
    push(&mut s, ConstraintKind::Coincident, &origin, None);
    for k in 0..4 {
        let joined = [at(k, PointPos::End), at(k + 1, PointPos::Start)];
        push(&mut s, ConstraintKind::Tangent, &joined, None);
    }
    for (a, b) in [(4, 5), (5, 0), (out[4], out[5]), (out[5], out[0])] {
        let joined = [at(a, PointPos::End), at(b, PointPos::Start)];
        push(&mut s, ConstraintKind::Coincident, &joined, None);
    }
    for k in [0, 4] {
        push(&mut s, ConstraintKind::Horizontal, &[edge(k)], None);
    }
    for k in [2, 5] {
        push(&mut s, ConstraintKind::Vertical, &[edge(k)], None);
    }
    for k in [1, 3] {
        push(&mut s, ConstraintKind::Radius, &[edge(k)], Some(6.0));
    }
    let pairs: Vec<(GeoRef, i32)> = (0..6).map(|k| (edge(k as i32), out[k])).collect();
    offset(&mut s, &pairs, 3.0);
    (s, out)
}

/// How far the offset `out` comes apart, where each curve ends and the next
/// starts.
fn apart(s: &SketchState, out: &[i32]) -> f64 {
    let ends = |i: i32| s.geometry[i as usize].geometry.ends().unwrap();
    (0..out.len())
        .map(|k| {
            let (a, b) = (ends(out[k]).1, ends(out[(k + 1) % out.len()]).0);
            (a[0] - b[0]).hypot(a[1] - b[1])
        })
        .fold(0.0, f64::max)
}

/// The width between two of an offset's lines, as a click on each dimensions
/// it (an end of one, the other whole), made larger and smaller: the rectangle
/// follows by as much, and the offset stays whole at its rounds. The solver gave up past a few tenths of a millimetre, and
/// the line slid off its round where it did not.
#[test]
fn a_width_given_on_an_offset_moves_what_it_offsets() {
    let (mut s, out) = rounded(60.0);
    let width = s.constraints.len();
    push(
        &mut s,
        ConstraintKind::Distance,
        &[at(out[2], PointPos::Start), edge(out[5])],
        Some(54.0),
    );
    solve(&mut s);
    settled(&s);
    // the rectangle's height alone is free
    assert_eq!(s.solve.dof, 1, "{:?}", s.solve);
    for w in [54.5, 60.0, 48.0, 70.0, 54.0] {
        s.constraints[width].value = Some(w);
        solve(&mut s);
        settled(&s);
        assert!(
            (ends(&s, 2).0[0] - ends(&s, 5).0[0] - (w + 6.0)).abs() < 1e-6,
            "{w}: {:?} {:?}",
            ends(&s, 2),
            ends(&s, 5)
        );
        assert!(apart(&s, &out) < 1e-6, "{w}: apart by {}", apart(&s, &out));
    }
}

/// The same for a square offset outward, a round about each corner: a size
/// between the ends of one of its lines, which says where they are along it,
/// moves the square, and the line stays at its rounds.
#[test]
fn a_size_between_an_offset_lines_ends_keeps_it_at_its_corners_rounds() {
    let mut s = SketchState::default();
    let corners = [[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]];
    for k in 0..4 {
        add(&mut s, line(corners[k], corners[(k + 1) % 4]));
    }
    let origin = [at(0, PointPos::Start), at(-1, PointPos::Start)];
    push(&mut s, ConstraintKind::Coincident, &origin, None);
    for k in 0..4 {
        let joined = [at(k, PointPos::End), at((k + 1) % 4, PointPos::Start)];
        push(&mut s, ConstraintKind::Coincident, &joined, None);
        let along = [ConstraintKind::Horizontal, ConstraintKind::Vertical][k as usize % 2];
        push(&mut s, along, &[edge(k)], None);
    }
    let sides = [
        line([0.0, -5.0], [20.0, -5.0]),
        line([25.0, 0.0], [25.0, 20.0]),
        line([20.0, 25.0], [0.0, 25.0]),
        line([-5.0, 20.0], [-5.0, 0.0]),
    ];
    let out: Vec<i32> = sides.into_iter().map(|g| add(&mut s, g)).collect();
    let pairs: Vec<(GeoRef, i32)> = (0..4).map(|k| (edge(k as i32), out[k])).collect();
    offset(&mut s, &pairs, -5.0);
    let mut whole = vec![];
    for k in 0..4 {
        let a = k as f64 * FRAC_PI_2;
        let r = add(&mut s, arc(corners[(k + 1) % 4], 5.0, a - FRAC_PI_2, a));
        let next = (k as i32 + 1) % 4;
        push(
            &mut s,
            ConstraintKind::Offset,
            &[
                at(k as i32, PointPos::End),
                edge(r),
                at(next, PointPos::Start),
            ],
            Some(5.0),
        );
        whole.extend([out[k], r]);
    }
    let size = s.constraints.len();
    let ends_of = [at(out[0], PointPos::Start), at(out[0], PointPos::End)];
    push(&mut s, ConstraintKind::Distance, &ends_of, Some(20.0));
    for w in [20.0, 26.0, 14.0] {
        s.constraints[size].value = Some(w);
        solve(&mut s);
        settled(&s);
        assert!(near(ends(&s, 0).1, [w, 0.0]), "{w}: {:?}", ends(&s, 0));
        assert!(apart(&s, &whole) < 1e-6, "{w}: {}", apart(&s, &whole));
    }
}

/// An offset's line trimmed short of its round, to a line across it, stays
/// trimmed there as the distance changes: it no longer runs on into the round,
/// so it is not pulled back to it.
#[test]
fn an_offsets_line_trimmed_away_from_its_round_stays_trimmed() {
    let (mut s, out) = rounded(60.0);
    let cut = add(&mut s, line([40.0, 20.0], [42.0, 40.0]));
    push(&mut s, ConstraintKind::Fix, &[edge(cut)], None);
    let top = out[4] as usize;
    s.geometry[top].geometry = line([40.7, 27.0], [3.0, 27.0]);
    let on = [at(out[4], PointPos::Start), edge(cut)];
    push(&mut s, ConstraintKind::PointOnCurve, &on, None);
    solve(&mut s);
    settled(&s);
    set_distance(&mut s, 4.0);
    solve(&mut s);
    settled(&s);
    assert!(
        near(ends(&s, out[4]).0, [40.6, 26.0]),
        "{:?}",
        ends(&s, out[4])
    );
}
