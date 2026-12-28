//! Relating, every relation picked both ways, on geometry generated in thirty places
//! each: a relation the user adds between two free curves keeps the first pick put
//! and turns or slides the second to meet it; where the second pick is a curve's end,
//! that end moves alone. What is decided is tested here, whatever the places:
//!
//! - the first pick stays exactly where it was;
//! - the relation is met, the sketch solved;
//! - nothing collapses: no length, radius or sweep shrinks to a part of
//!   what it was (but a curve whose end moves alone grows or shrinks to
//!   where the end goes, never to nothing), and a bystander is not
//!   touched;
//! - an Equal changes the second's length or radius to the first's and
//!   nothing else;
//! - where the second pick is a curve's edge, its shape is kept;
//! - where it is a curve's end, the curve's other end stays exactly where
//!   it was (a B-spline's every control point but the end's), but where
//!   the end alone cannot meet the relation (a line's end made tangent to
//!   an arc's held): then its shape is kept, the curve moving whole.
//!
//! Contradictory relations are named conflicting with the geometry where
//! it was drawn, never met by collapsing a line.

mod common;

use common::*;

/// A curve to relate: how it is made at a place and an angle, and the
/// quantity that is its shape.
#[derive(Clone, Copy, Debug)]
enum Make {
    Line,
    Arc,
    Circle,
    Point,
    /// A cubic Bezier, as the Bezier tool draws one.
    Spline,
}

fn make(b: &mut Builder, what: Make, rng: &mut Rng, around: P) -> i32 {
    let at2 = |rng: &mut Rng, r: f64| {
        let a = rng.range(0.0, std::f64::consts::TAU);
        let d = rng.range(0.0, r);
        [around[0] + d * a.cos(), around[1] + d * a.sin()]
    };
    match what {
        Make::Line => {
            let c = at2(rng, 6.0);
            let (len, t) = (rng.range(12.0, 30.0), rng.range(-1.4, 1.4));
            b.line(
                [c[0] - 0.5 * len * t.cos(), c[1] - 0.5 * len * t.sin()],
                [c[0] + 0.5 * len * t.cos(), c[1] + 0.5 * len * t.sin()],
            )
        }
        Make::Arc => {
            let c = at2(rng, 6.0);
            let a0 = rng.range(0.0, 6.0);
            b.arc(c, rng.range(6.0, 12.0), a0, a0 + rng.range(0.8, 2.4))
        }
        Make::Circle => {
            let c = at2(rng, 6.0);
            b.circle(c, rng.range(4.0, 10.0))
        }
        Make::Point => {
            let c = at2(rng, 6.0);
            b.point(c)
        }
        Make::Spline => {
            let c = at2(rng, 6.0);
            let (len, t) = (rng.range(16.0, 30.0), rng.range(-1.4, 1.4));
            let (u, n) = ([t.cos(), t.sin()], [-t.sin(), t.cos()]);
            let mut poles = vec![];
            for k in 0..4 {
                let along = len * (k as f64 / 3.0 - 0.5);
                let off = rng.range(-5.0, 5.0);
                poles.push([
                    c[0] + along * u[0] + off * n[0],
                    c[1] + along * u[1] + off * n[1],
                ]);
            }
            b.geo(corpus::spline(&poles, 3), false)
        }
    }
}

/// Whether the end other than `pos` of curve `i` is where it was: a
/// line's or an arc's other end, a B-spline's every control point but the
/// one at `pos`.
fn other_end_stayed(before: &SketchState, after: &SketchState, i: i32, pos: Pos) -> bool {
    match geo(before, i) {
        Geometry::BSpline { .. } => {
            let (p, q) = (poles_of(geo(before, i)), poles_of(geo(after, i)));
            let moving = if pos == Pos::Start { 0 } else { p.len() - 1 };
            p.iter()
                .zip(&q)
                .enumerate()
                .all(|(k, (a, b))| k == moving || dist(*a, *b) < 1e-9)
        }
        _ => {
            let far = if pos == Pos::Start {
                Pos::End
            } else {
                Pos::Start
            };
            dist(point_of(before, i, far), point_of(after, i, far)) < 1e-8
        }
    }
}

/// Lengths, radii and sweeps of a curve: its shape.
fn shape(g: &Geometry) -> Vec<f64> {
    match g {
        Geometry::Line { .. } => vec![length(g)],
        Geometry::Arc {
            radius,
            start_angle,
            end_angle,
            ..
        } => vec![*radius, end_angle - start_angle],
        Geometry::Circle { radius, .. } => vec![*radius],
        _ => vec![],
    }
}

fn same_shape(a: &Geometry, b: &Geometry) -> bool {
    shape(a)
        .iter()
        .zip(shape(b))
        .all(|(x, y)| near(*x, y, 1e-7))
}

fn stayed(after: &SketchState, before: &SketchState, i: i32) -> bool {
    corpus::curve_distance(geo(after, i), geo(before, i)).is_some_and(|d| d < 1e-9)
}

/// A relation, the curves it takes, and the reference to each (an edge,
/// an end, a centre or a point: an end picked second moves alone).
struct Spec {
    name: &'static str,
    kind: K,
    makes: (Make, Make),
    first: Pos,
    second: Pos,
    /// An Equal sizes the second.
    sizes: bool,
}

fn specs() -> Vec<Spec> {
    use Make::*;
    let s = |name, kind, a, b, first, second, sizes| Spec {
        name,
        kind,
        makes: (a, b),
        first,
        second,
        sizes,
    };
    vec![
        s(
            "parallel",
            K::Parallel,
            Line,
            Line,
            Pos::None,
            Pos::None,
            false,
        ),
        s(
            "perpendicular",
            K::Perpendicular,
            Line,
            Line,
            Pos::None,
            Pos::None,
            false,
        ),
        s(
            "collinear",
            K::Collinear,
            Line,
            Line,
            Pos::None,
            Pos::None,
            false,
        ),
        s(
            "equal lines",
            K::Equal,
            Line,
            Line,
            Pos::None,
            Pos::None,
            true,
        ),
        s("equal arcs", K::Equal, Arc, Arc, Pos::None, Pos::None, true),
        s(
            "equal circles",
            K::Equal,
            Circle,
            Circle,
            Pos::None,
            Pos::None,
            true,
        ),
        s(
            "equal circle and arc",
            K::Equal,
            Circle,
            Arc,
            Pos::None,
            Pos::None,
            true,
        ),
        s(
            "concentric",
            K::Concentric,
            Circle,
            Arc,
            Pos::None,
            Pos::None,
            false,
        ),
        s(
            "tangent line and circle",
            K::Tangent,
            Line,
            Circle,
            Pos::None,
            Pos::None,
            false,
        ),
        s(
            "tangent line and arc",
            K::Tangent,
            Line,
            Arc,
            Pos::None,
            Pos::None,
            false,
        ),
        s(
            "tangent circles",
            K::Tangent,
            Circle,
            Circle,
            Pos::None,
            Pos::None,
            false,
        ),
        s(
            "tangent arcs",
            K::Tangent,
            Arc,
            Arc,
            Pos::None,
            Pos::None,
            false,
        ),
        s(
            "point on a line",
            K::PointOnCurve,
            Point,
            Line,
            Pos::Start,
            Pos::None,
            false,
        ),
        s(
            "point on a circle",
            K::PointOnCurve,
            Point,
            Circle,
            Pos::Start,
            Pos::None,
            false,
        ),
        s(
            "point on an arc",
            K::PointOnCurve,
            Point,
            Arc,
            Pos::Start,
            Pos::None,
            false,
        ),
        s(
            "a line's end on a line",
            K::PointOnCurve,
            Line,
            Line,
            Pos::End,
            Pos::None,
            false,
        ),
        s(
            "midpoint of a line",
            K::Midpoint,
            Point,
            Line,
            Pos::Start,
            Pos::None,
            false,
        ),
        s(
            "a line's end at a line's middle",
            K::Midpoint,
            Line,
            Line,
            Pos::End,
            Pos::None,
            false,
        ),
        // an end picked second moves alone
        s(
            "coincident points",
            K::Coincident,
            Point,
            Point,
            Pos::Start,
            Pos::Start,
            false,
        ),
        s(
            "a line's end at a point",
            K::Coincident,
            Line,
            Point,
            Pos::End,
            Pos::Start,
            false,
        ),
        s(
            "a line's end at a line's start",
            K::Coincident,
            Line,
            Line,
            Pos::End,
            Pos::Start,
            false,
        ),
        s(
            "a line's end at an arc's end",
            K::Coincident,
            Line,
            Arc,
            Pos::End,
            Pos::End,
            false,
        ),
        s(
            "an arc's start at an arc's centre",
            K::Coincident,
            Arc,
            Arc,
            Pos::Start,
            Pos::Mid,
            false,
        ),
        s(
            "tangent line end to arc start",
            K::Tangent,
            Line,
            Arc,
            Pos::End,
            Pos::Start,
            false,
        ),
        s(
            "tangent arc end to line start",
            K::Tangent,
            Arc,
            Line,
            Pos::End,
            Pos::Start,
            false,
        ),
        s(
            "an arc's end at an arc's start",
            K::Coincident,
            Arc,
            Arc,
            Pos::End,
            Pos::Start,
            false,
        ),
        s(
            "an arc's end at a point",
            K::Coincident,
            Arc,
            Point,
            Pos::End,
            Pos::Start,
            false,
        ),
        s(
            "an arc's end on a line",
            K::PointOnCurve,
            Arc,
            Line,
            Pos::End,
            Pos::None,
            false,
        ),
        s(
            "an arc's end at a line's middle",
            K::Midpoint,
            Arc,
            Line,
            Pos::End,
            Pos::None,
            false,
        ),
        s(
            "a line's end on a circle",
            K::PointOnCurve,
            Line,
            Circle,
            Pos::End,
            Pos::None,
            false,
        ),
        s(
            "a line's end at a circle's centre",
            K::Coincident,
            Line,
            Circle,
            Pos::End,
            Pos::Mid,
            false,
        ),
        s(
            "a spline's start at a line's end",
            K::Coincident,
            Spline,
            Line,
            Pos::Start,
            Pos::End,
            false,
        ),
        s(
            "a spline's end on a line",
            K::PointOnCurve,
            Spline,
            Line,
            Pos::End,
            Pos::None,
            false,
        ),
    ]
}

#[test]
fn a_relation_picked_either_way_keeps_the_first_pick_and_collapses_nothing() {
    let mut cases = 0;
    // per relation of an end picked second: how often it moved alone, and
    // how often (a tangency it cannot meet so) its curve moved whole
    let mut ends: Vec<(&str, usize, usize)> = vec![];
    for spec in specs() {
        let mut alone = 0;
        let mut whole = 0;
        for seed in 0..30u64 {
            let mut rng = Rng::new(1000 + seed * 7919);
            let mut b = Builder::default();
            let a = make(&mut b, spec.makes.0, &mut rng, [0.0, 0.0]);
            let c = make(&mut b, spec.makes.1, &mut rng, [30.0, 12.0]);
            let bystander = b.line([100.0, 100.0], [120.0, 110.0]);
            let refs = [at(a, spec.first), at(c, spec.second)];
            for pick in [RefSlot::First, RefSlot::Second] {
                let mut t = b.s.clone();
                let id = t.constraints.len() as u32;
                t.constraints.push(Constraint {
                    id: ConstraintId(id),
                    kind: spec.kind,
                    first: refs[0],
                    second: Some(refs[1]),
                    third: None,
                    value: None,
                    name: None,
                    driving: true,
                    active: true,
                    label: None,
                    expression: None,
                });
                let mut s = t.clone();
                cad_gcs::relate_with(
                    &mut cad_gcs::Solver::new(),
                    &mut s,
                    None,
                    &[(ConstraintId(id), pick)],
                );
                let tag = format!("{} seed {seed} picked {pick:?}", spec.name);
                cases += 1;
                assert_eq!(s.solve.status, SolveStatus::Ok, "{tag}: {:?}", s.solve);
                assert_met(&s, 1e-8);
                let (still, moved) = match pick {
                    RefSlot::First => (a, c),
                    _ => (c, a),
                };
                assert!(stayed(&s, &t, still), "{tag}: the first pick moved");
                assert!(stayed(&s, &t, bystander), "{tag}: the bystander moved");
                // the second pick: an edge, a curve's end, or a point
                let (second, made) = if pick == RefSlot::First {
                    (spec.second, spec.makes.1)
                } else {
                    (spec.first, spec.makes.0)
                };
                let second_is_end = matches!(second, Pos::Start | Pos::End)
                    && matches!(made, Make::Line | Make::Arc | Make::Spline);
                // nothing collapses; a curve whose end moves alone takes
                // the size the end gives it, never nothing
                for i in [a, c] {
                    let stretches = i == moved && second_is_end;
                    for (x, y) in shape(geo(&t, i)).iter().zip(shape(geo(&s, i))) {
                        assert!(
                            y.abs() > 0.5 * x.abs() || spec.sizes || (stretches && y.abs() > 1e-6),
                            "{tag}: curve {i} shrank from {x} to {y}"
                        );
                    }
                }
                // the second's shape is kept where it is an edge picked; an
                // Equal gives it the first's length or radius and no more
                let second_is_edge = second == Pos::None;
                if second_is_end {
                    // its curve's other end stays where it was, but where
                    // the end alone cannot meet a tangency at the first's
                    // end, held, or would bend an arc past four times or a
                    // quarter of its length (the solver's STRETCH): then it moves whole, its shape kept.
                    // A line or a spline always moves its end alone.
                    if other_end_stayed(&t, &s, moved, second) {
                        alone += 1;
                    } else {
                        assert!(
                            (spec.kind == K::Tangent || matches!(made, Make::Arc))
                                && same_shape(geo(&t, moved), geo(&s, moved)),
                            "{tag}: its other end moved"
                        );
                        whole += 1;
                    }
                }
                if spec.sizes {
                    let want = shape(geo(&t, still))[0];
                    assert!(
                        near(shape(geo(&s, moved))[0], want, 1e-7),
                        "{tag}: not the first's size"
                    );
                    // an arc's sweep is kept under Equal
                    let (x, y) = (shape(geo(&t, moved)), shape(geo(&s, moved)));
                    if x.len() == 2 {
                        assert!(near(x[1], y[1], 1e-7), "{tag}: the sweep changed");
                    }
                } else if second_is_edge {
                    assert!(
                        same_shape(geo(&t, moved), geo(&s, moved)),
                        "{tag}: the second's shape changed"
                    );
                }
            }
        }
        if alone + whole > 0 {
            ends.push((spec.name, alone, whole));
        }
    }
    assert!(cases >= 1900, "{cases}");
    // an end picked second moved alone in every case but tangencies and an
    // arc it would stretch past its size: a line's end at a tangency never
    // can (its other end off the tangent); an arc's can where the
    // tangency's way, decided where it is drawn, is the way of the one
    // circle through both its ends and tangent there (13 and 10 of 60
    // here), bent to the line with its other end put; and an arc's end
    // moves alone in some of every other case (a third of them at least
    // here), a line's or a spline's in all of them
    for (name, alone, whole) in ends {
        match name {
            "tangent line end to arc start" | "tangent arc end to line start" => {
                assert!(
                    alone >= 10 && whole >= 30,
                    "{name}: {alone} alone, {whole} whole"
                )
            }
            _ => assert!(alone >= whole / 2 && alone > 0, "{name}: {alone}, {whole}"),
        }
    }
}

/// A relation that holds already moves nothing, picked either way.
#[test]
fn a_relation_that_already_holds_moves_nothing_either_way() {
    let mut b = Builder::default();
    let l = b.line([0.0, 0.0], [10.0, 0.0]);
    let m = b.line([20.0, 5.0], [30.0, 5.0]);
    let c = b.circle([0.0, 30.0], 5.0);
    let d = b.circle([0.0, 30.0], 5.0);
    let rels: Vec<(K, GeoRef, GeoRef)> = vec![
        (K::Parallel, edge(l), edge(m)),
        (K::Equal, edge(l), edge(m)),
        (K::Equal, edge(c), edge(d)),
        (K::Concentric, edge(c), edge(d)),
        (K::Coincident, at(l, Pos::End), at(l, Pos::End)),
    ];
    for (kind, x, y) in rels {
        for pick in [RefSlot::First, RefSlot::Second] {
            let mut t = b.s.clone();
            t.constraints.push(Constraint {
                id: ConstraintId(0),
                kind,
                first: x,
                second: Some(y),
                third: None,
                value: None,
                name: None,
                driving: true,
                active: true,
                label: None,
                expression: None,
            });
            let before = t.clone();
            cad_gcs::relate_with(
                &mut cad_gcs::Solver::new(),
                &mut t,
                None,
                &[(ConstraintId(0), pick)],
            );
            assert!(
                matches!(t.solve.status, SolveStatus::Ok | SolveStatus::Redundant),
                "{kind:?} {pick:?}: {:?}",
                t.solve
            );
            assert!(
                off(&t, &before) < 1e-12,
                "{kind:?} {pick:?}: moved {}",
                off(&t, &before)
            );
        }
    }
}

/// Relations that cannot both hold, one added by the relation command:
/// named conflicting, nothing moved.
fn contradiction(name: &str, build: impl Fn() -> (SketchState, Constraint)) {
    for pick in [RefSlot::First, RefSlot::Second] {
        let (mut s, c) = build();
        let id = ConstraintId(s.constraints.len() as u32);
        s.constraints.push(Constraint { id, ..c });
        let before = s.clone();
        cad_gcs::relate_with(&mut cad_gcs::Solver::new(), &mut s, None, &[(id, pick)]);
        assert_eq!(
            s.solve.status,
            SolveStatus::Conflicting,
            "{name} {pick:?}: {:?}",
            s.solve
        );
        assert!(
            s.solve.conflicting.contains(&id),
            "{name} {pick:?}: {:?}",
            s.solve
        );
        assert_eq!(
            off(&s, &before),
            0.0,
            "{name} {pick:?}: moved while conflicting"
        );
    }
}

fn rel(kind: K, first: GeoRef, second: Option<GeoRef>) -> Constraint {
    Constraint {
        id: ConstraintId(0),
        kind,
        first,
        second,
        third: None,
        value: None,
        name: None,
        driving: true,
        active: true,
        label: None,
        expression: None,
    }
}

#[test]
fn dimensions_that_contradict_a_relation_added_are_named_and_nothing_moves() {
    contradiction("equal circles of different radii", || {
        let mut b = Builder::default();
        let c = b.circle([0.0, 0.0], 3.0);
        let d = b.circle([20.0, 0.0], 5.0);
        b.dim(K::Radius, edge(c), None, 3.0);
        b.dim(K::Radius, edge(d), None, 5.0);
        (b.s, rel(K::Equal, edge(c), Some(edge(d))))
    });
    contradiction("coincident points both dimensioned apart", || {
        let mut b = Builder::default();
        let p = b.point([0.0, 0.0]);
        let q = b.point([5.0, 5.0]);
        for (pt, x, y) in [(p, 0.0, 0.0), (q, 5.0, 5.0)] {
            b.dim(K::DistanceX, origin(), Some(at(pt, Pos::Start)), x);
            b.dim(K::DistanceY, origin(), Some(at(pt, Pos::Start)), y);
        }
        (
            b.s,
            rel(K::Coincident, at(p, Pos::Start), Some(at(q, Pos::Start))),
        )
    });
    contradiction(
        "concentric circles with their centres dimensioned apart",
        || {
            let mut b = Builder::default();
            let c = b.circle([0.0, 0.0], 3.0);
            let d = b.circle([20.0, 0.0], 5.0);
            b.dim(K::DistanceX, origin(), Some(at(c, Pos::Mid)), 0.0);
            b.dim(K::DistanceY, origin(), Some(at(c, Pos::Mid)), 0.0);
            b.dim(K::DistanceX, origin(), Some(at(d, Pos::Mid)), 20.0);
            b.dim(K::DistanceY, origin(), Some(at(d, Pos::Mid)), 0.0);
            (b.s, rel(K::Concentric, edge(c), Some(edge(d))))
        },
    );
    contradiction(
        "a line and a circle dimensioned apart, made tangent",
        || {
            let mut b = Builder::default();
            let l = b.line([0.0, 0.0], [10.0, 0.0]);
            let c = b.circle([5.0, 20.0], 3.0);
            for (pt, x, y) in [
                (at(l, Pos::Start), 0.0, 0.0),
                (at(l, Pos::End), 10.0, 0.0),
                (at(c, Pos::Mid), 5.0, 20.0),
            ] {
                b.dim(K::DistanceX, origin(), Some(pt), x);
                b.dim(K::DistanceY, origin(), Some(pt), y);
            }
            b.dim(K::Radius, edge(c), None, 3.0);
            (b.s, rel(K::Tangent, edge(l), Some(edge(c))))
        },
    );
}

/// Parallel between a line held horizontal and one held vertical: no
/// solution but a line of no length. Conflicting, as drawn.
#[test]
fn parallel_between_a_horizontal_and_a_vertical_line_conflicts() {
    contradiction("parallel horizontal and vertical", || {
        let mut b = Builder::default();
        let l = b.line([0.0, 0.0], [20.0, 0.0]);
        let m = b.line([30.0, 0.0], [30.0, 15.0]);
        b.r1(K::Horizontal, edge(l));
        b.r1(K::Vertical, edge(m));
        (b.s, rel(K::Parallel, edge(l), Some(edge(m))))
    });
}

#[test]
fn perpendicular_between_two_horizontal_lines_conflicts() {
    contradiction("perpendicular horizontals", || {
        let mut b = Builder::default();
        let l = b.line([0.0, 0.0], [20.0, 0.0]);
        let m = b.line([30.0, 5.0], [50.0, 5.0]);
        b.r1(K::Horizontal, edge(l));
        b.r1(K::Horizontal, edge(m));
        (b.s, rel(K::Perpendicular, edge(l), Some(edge(m))))
    });
}

/// The same, added as any edit (the plain solve): the same verdict.
#[test]
fn contradictory_relations_added_as_any_edit_conflict_too() {
    let mut b = Builder::default();
    let l = b.line([0.0, 0.0], [20.0, 0.0]);
    let m = b.line([30.0, 0.0], [30.0, 15.0]);
    b.r1(K::Horizontal, edge(l));
    b.r1(K::Vertical, edge(m));
    b.r2(K::Parallel, edge(l), edge(m));
    let before = b.s.clone();
    let s = solved(&b);
    assert_eq!(s.solve.status, SolveStatus::Conflicting, "{:?}", s.solve);
    assert_eq!(off(&s, &before), 0.0);
}
