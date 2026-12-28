//! Relating: a relation the user adds between free geometry keeps what
//! they picked first where it is, and turns or slides the second to meet
//! it, keeping its length (a line's) or its radius and sweep (an arc's);
//! geometry grows or shrinks only where no such move meets the relation
//! (Equal between two lengths, or the second held where it cannot reach).
//! Where the second pick is fixed or held by its own relations, the first
//! moves instead. Where the second pick is a curve's end, that end moves
//! alone and the curve's other end stays: a line stretches and turns about
//! it, an arc keeps its centre and radius where the end reaches along its
//! circle and changes them by the least change where it cannot, a B-spline
//! moves its end control point.
//!
//! Each relation on lines and arcs, picked in both orders; the second
//! fixed or held, so the first moves; a chain the second drags along; a
//! relation that cannot keep a length; Equal and Midpoint changing one;
//! ends picked second: two ends made coincident, a profile closed, an end
//! put on a line and at a line's middle, at an arc's end on its circle and
//! off it, a tangency where a line and an arc meet, a spline's end, a
//! corner, and ends that cannot meet the relation alone. The plain solve
//! (FreeCAD's way, the least change of the parameters) is the foil: it
//! changes both lines' lengths.

use cad_gcs::corpus;
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind as K, GeoId, GeoRef, Geometry, GeometryItem,
    PointPos as Pos, RefSlot, SketchState, SolveStatus,
};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

fn line(a: [f64; 2], b: [f64; 2]) -> Geometry {
    Geometry::Line { start: a, end: b }
}

fn arc(c: [f64; 2], r: f64, a0: f64, a1: f64) -> Geometry {
    Geometry::Arc {
        center: c,
        radius: r,
        start_angle: a0,
        end_angle: a1,
    }
}

fn circle(c: [f64; 2], r: f64) -> Geometry {
    Geometry::Circle {
        center: c,
        radius: r,
    }
}

fn point(p: [f64; 2]) -> Geometry {
    Geometry::Point { at: p }
}

fn sketch(g: Vec<Geometry>) -> SketchState {
    SketchState {
        geometry: g
            .into_iter()
            .enumerate()
            .map(|(i, geometry)| GeometryItem {
                id: GeoId(i as i32),
                geometry,
                construction: false,
            })
            .collect(),
        ..Default::default()
    }
}

fn at(g: i32, pos: Pos) -> GeoRef {
    GeoRef { geo: GeoId(g), pos }
}

fn edge(g: i32) -> GeoRef {
    at(g, Pos::None)
}

fn origin() -> GeoRef {
    at(GeoId::H_AXIS.0, Pos::Start)
}

fn push(s: &mut SketchState, kind: K, refs: &[GeoRef], value: Option<f64>) -> ConstraintId {
    let id = ConstraintId(s.constraints.len() as u32);
    s.constraints.push(Constraint {
        id,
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
    id
}

/// `s` with relations that already hold, solved (nothing moves).
fn held(mut s: SketchState, relations: &[(K, &[GeoRef], Option<f64>)]) -> SketchState {
    for (kind, refs, value) in relations {
        push(&mut s, *kind, refs, *value);
    }
    cad_gcs::solve(&mut s);
    assert!(
        matches!(s.solve.status, SolveStatus::Ok),
        "the sketch before: {:?}",
        s.solve
    );
    s
}

/// The relation added to `s` as the relation command adds it, `first`
/// the reference picked first.
fn relate(s: &SketchState, kind: K, refs: &[GeoRef], first: RefSlot) -> SketchState {
    let mut out = s.clone();
    let id = push(&mut out, kind, refs, None);
    cad_gcs::relate_with(&mut cad_gcs::Solver::new(), &mut out, None, &[(id, first)]);
    out
}

/// The same relation added as any edit (FreeCAD's way).
fn plain(s: &SketchState, kind: K, refs: &[GeoRef]) -> SketchState {
    let mut out = s.clone();
    push(&mut out, kind, refs, None);
    cad_gcs::solve(&mut out);
    out
}

fn g(s: &SketchState, i: i32) -> &Geometry {
    &s.geometry[i as usize].geometry
}

fn ends(g: &Geometry) -> ([f64; 2], [f64; 2]) {
    match *g {
        Geometry::Line { start, end } => (start, end),
        _ => panic!("a line: {g:?}"),
    }
}

fn length(g: &Geometry) -> f64 {
    let (a, b) = ends(g);
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn middle(g: &Geometry) -> [f64; 2] {
    let (a, b) = ends(g);
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}

fn direction(g: &Geometry) -> [f64; 2] {
    let (a, b) = ends(g);
    let l = length(g);
    [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
}

/// An arc's or circle's centre, radius and sweep (0 for a circle).
fn round(g: &Geometry) -> ([f64; 2], f64, f64) {
    match *g {
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => (center, radius, end_angle - start_angle),
        Geometry::Circle { center, radius } => (center, radius, 0.0),
        _ => panic!("an arc or a circle: {g:?}"),
    }
}

/// A line's or an arc's start or end.
fn point_at(g: &Geometry, pos: Pos) -> [f64; 2] {
    match *g {
        Geometry::Line { start, end } => {
            if pos == Pos::Start {
                start
            } else {
                end
            }
        }
        Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            let a = if pos == Pos::Start {
                start_angle
            } else {
                end_angle
            };
            [center[0] + radius * a.cos(), center[1] + radius * a.sin()]
        }
        _ => panic!("a line or an arc: {g:?}"),
    }
}

/// The curve's other end.
fn other(pos: Pos) -> Pos {
    if pos == Pos::Start {
        Pos::End
    } else {
        Pos::Start
    }
}

fn poles(g: &Geometry) -> Vec<[f64; 2]> {
    match g {
        Geometry::BSpline { poles, .. } => poles.clone(),
        _ => panic!("a spline: {g:?}"),
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-7
}

fn near2(a: [f64; 2], b: [f64; 2]) -> bool {
    near(a[0], b[0]) && near(a[1], b[1])
}

/// Where it was: the same curve to within rounding.
fn stayed(after: &SketchState, before: &SketchState, i: i32) -> bool {
    corpus::curve_distance(g(after, i), g(before, i)).is_some_and(|d| d < 1e-9)
}

/// Every relation met and the sketch solved.
fn solved(s: &SketchState) {
    assert_eq!(s.solve.status, SolveStatus::Ok, "{:?}", s.solve);
    let r = corpus::worst_residual(s);
    assert!(r < 1e-9, "a relation left {r:e}");
}

/// Both orders a relation between two picks can be picked in: its
/// references as given with the first stays, or the second.
const ORDERS: [(RefSlot, usize, usize); 2] = [(RefSlot::First, 0, 1), (RefSlot::Second, 1, 0)];

/// Two free lines 13.5 degrees apart, 33.5 and 30.8 mm long
/// (Perpendicular as any edit left them 16 and 11 mm here
/// before that changed, 23 and 1.3 mm on FreeCAD).
fn two_lines() -> SketchState {
    sketch(vec![
        line([-40.0, 10.0], [-10.0, 25.0]),
        line([5.0, 5.0], [35.0, 12.0]),
    ])
}

#[test]
fn perpendicular_and_parallel_turn_the_second_about_its_middle() {
    let s = two_lines();
    for kind in [K::Perpendicular, K::Parallel] {
        for (first, still, turned) in ORDERS {
            let out = relate(&s, kind, &[edge(0), edge(1)], first);
            solved(&out);
            let (still, turned) = (still as i32, turned as i32);
            assert!(
                stayed(&out, &s, still),
                "{kind:?} {first:?}: the first moved"
            );
            let (a, b) = (g(&s, turned), g(&out, turned));
            assert!(near(length(b), length(a)), "{kind:?} {first:?}: its length");
            assert!(
                near2(middle(b), middle(a)),
                "{kind:?} {first:?}: about its middle"
            );
            let (u, v) = (direction(g(&out, still)), direction(b));
            let dot = u[0] * v[0] + u[1] * v[1];
            if kind == K::Perpendicular {
                assert!(dot.abs() < 1e-9);
            } else {
                assert!(near(dot.abs(), 1.0));
            }
        }
        // the references the other way round, the first of them picked
        // first: the same
        let swapped = relate(&s, kind, &[edge(1), edge(0)], RefSlot::First);
        let second = relate(&s, kind, &[edge(0), edge(1)], RefSlot::Second);
        assert!(stayed(&swapped, &second, 0) && stayed(&swapped, &second, 1));
    }
    // as any edit, the least change of the parameters moves both, neither
    // kept where it was as relating keeps the first; and it turns them,
    // never meets the relation by shrinking them (planegcs's Perpendicular, scaled by the lengths as built, left them
    // 16 and 11 mm, FreeCAD 23 and 1.3)
    let p = plain(&s, K::Perpendicular, &[edge(0), edge(1)]);
    solved(&p);
    assert!(!stayed(&p, &s, 0) && !stayed(&p, &s, 1), "{p:?}");
    for i in [0, 1] {
        assert!(length(g(&p, i)) > 0.95 * length(g(&s, i)), "{p:?}");
    }
}

#[test]
fn collinear_swings_the_second_onto_the_first() {
    let s = two_lines();
    for (first, still, moved) in ORDERS {
        let out = relate(&s, K::Collinear, &[edge(0), edge(1)], first);
        solved(&out);
        let (still, moved) = (still as i32, moved as i32);
        assert!(stayed(&out, &s, still));
        assert!(near(length(g(&out, moved)), length(g(&s, moved))));
        // onto the first's line, its middle where it comes nearest
        let (a, b) = ends(g(&out, still));
        let u = direction(g(&out, still));
        let m = middle(g(&s, moved));
        let t = (m[0] - a[0]) * u[0] + (m[1] - a[1]) * u[1];
        let foot = [a[0] + t * u[0], a[1] + t * u[1]];
        assert!(near2(middle(g(&out, moved)), foot), "{first:?}");
        let _ = b;
    }
}

#[test]
fn equal_lines_keep_the_first_and_size_the_second() {
    let s = sketch(vec![
        line([-40.0, 10.0], [-10.0, 25.0]),
        line([5.0, 5.0], [25.0, 9.0]),
    ]);
    for (first, still, sized) in ORDERS {
        let out = relate(&s, K::Equal, &[edge(0), edge(1)], first);
        solved(&out);
        let (still, sized) = (still as i32, sized as i32);
        assert!(stayed(&out, &s, still), "{first:?}");
        let (a, b) = (g(&s, sized), g(&out, sized));
        assert!(
            near(length(b), length(g(&s, still))),
            "{first:?}: its length"
        );
        // grown or shrunk where it lies, about its middle
        assert!(near2(middle(b), middle(a)));
        assert!(near2(direction(b), direction(a)));
    }
}

#[test]
fn equal_arcs_take_the_first_ones_radius() {
    let s = sketch(vec![
        arc([0.0, 0.0], 10.0, 0.2, 1.4),
        arc([30.0, 5.0], 6.0, 1.0, 2.5),
    ]);
    for (first, still, sized) in ORDERS {
        let out = relate(&s, K::Equal, &[edge(0), edge(1)], first);
        solved(&out);
        let (still, sized) = (still as i32, sized as i32);
        assert!(stayed(&out, &s, still), "{first:?}");
        let (c0, _, w0) = round(g(&s, sized));
        let (c, r, w) = round(g(&out, sized));
        assert!(near(r, round(g(&s, still)).1), "{first:?}: {r}");
        assert!(
            near2(c, c0) && near(w, w0),
            "{first:?}: its centre and sweep"
        );
    }
}

#[test]
fn a_line_and_an_arc_made_tangent_slide_the_second() {
    // apart: the arc's rim 4 off the line
    let s = sketch(vec![
        line([0.0, 0.0], [30.0, 6.0]),
        arc([14.0, 15.0], 7.0, 3.6, 5.8),
    ]);
    for (first, still, slid) in ORDERS {
        let out = relate(&s, K::Tangent, &[edge(0), edge(1)], first);
        solved(&out);
        let (still, slid) = (still as i32, slid as i32);
        assert!(stayed(&out, &s, still), "{first:?}");
        if slid == 1 {
            let ((c0, r0, w0), (c, r, w)) = (round(g(&s, 1)), round(g(&out, 1)));
            assert!(near(r, r0) && near(w, w0), "radius and sweep kept");
            // straight towards the line: its centre moved across it
            let u = direction(g(&s, 0));
            let along = (c[0] - c0[0]) * u[0] + (c[1] - c0[1]) * u[1];
            assert!(along.abs() < 1e-7, "{c:?} from {c0:?}");
        } else {
            // the least change keeping its length: slid, and turned a
            // little about where it comes nearest
            assert!(near(length(g(&out, 0)), length(g(&s, 0))), "its length");
        }
    }
}

/// A tangency where a line and an arc meet, its references their ends
/// there (the relation command's for two edges joined): the end picked
/// second stays at the joint, which the first holds, and its curve's other
/// end stays too where that can meet it.
#[test]
fn tangent_where_they_meet_bends_an_arc_picked_second_and_turns_a_line() {
    // a line, and an arc from its end, 25 degrees off tangent
    let turn = 25f64.to_radians();
    let s = sketch(vec![
        line([-20.0, 0.0], [0.0, 0.0]),
        arc(
            [10.0 * turn.sin(), 10.0 * turn.cos()],
            10.0,
            -FRAC_PI_2 - turn,
            0.4,
        ),
    ]);
    let joint = [0.0, 0.0];
    let refs = [at(0, Pos::End), at(1, Pos::Start)];
    // the line first: the arc keeps its end where it is and bends to meet
    // the line, its centre square above the joint and as far from its end
    let out = relate(&s, K::Tangent, &refs, RefSlot::First);
    solved(&out);
    assert!(stayed(&out, &s, 0));
    let far = point_at(g(&s, 1), Pos::End);
    assert!(near2(point_at(g(&out, 1), Pos::Start), joint));
    assert!(near2(point_at(g(&out, 1), Pos::End), far), "its end stays");
    let (c, r, w) = round(g(&out, 1));
    let want = (far[0] * far[0] + far[1] * far[1]) / (2.0 * far[1]);
    assert!(near2(c, [0.0, want]) && near(r, want), "{c:?} {r}");
    assert!(w > 0.0 && w < PI, "an arc from the joint to its end: {w}");
    // the arc first: the line's end alone cannot meet it (its start off
    // the arc's tangent), so the line turns about the joint, its length
    // kept, as before the end rule
    let out = relate(&s, K::Tangent, &refs, RefSlot::Second);
    solved(&out);
    assert!(stayed(&out, &s, 1));
    assert!(near(length(g(&out, 0)), 20.0), "the line's length");
    assert!(near2(ends(g(&out, 0)).1, joint), "turned about the joint");
}

#[test]
fn concentric_moves_the_second_onto_the_first() {
    let s = sketch(vec![
        circle([0.0, 0.0], 5.0),
        arc([8.0, 3.0], 9.0, 0.5, 2.0),
    ]);
    for (first, still, moved) in ORDERS {
        let out = relate(&s, K::Concentric, &[edge(0), edge(1)], first);
        solved(&out);
        let (still, moved) = (still as i32, moved as i32);
        assert!(stayed(&out, &s, still), "{first:?}");
        let ((c, r, w), (c0, r0, w0)) = (round(g(&out, moved)), round(g(&s, moved)));
        assert!(near2(c, round(g(&s, still)).0) && near(r, r0) && near(w, w0));
        let _ = c0;
    }
}

#[test]
fn coincident_ends_move_the_end_picked_second_alone() {
    // a line's end and an arc's start, and two lines' ends
    let s = sketch(vec![
        line([0.0, 0.0], [20.0, 4.0]),
        arc([30.0, 12.0], 6.0, 3.3, 4.6),
        line([24.0, -3.0], [40.0, -10.0]),
    ]);
    for (other_curve, pos) in [(1, Pos::Start), (2, Pos::Start)] {
        let refs = [at(0, Pos::End), at(other_curve, pos)];
        for (first, still, moved) in ORDERS {
            let out = relate(&s, K::Coincident, &refs, first);
            solved(&out);
            let tag = format!("{other_curve} {first:?}");
            let (still, moved) = (refs[still], refs[moved]);
            let (a, b) = (still.geo.0, moved.geo.0);
            assert!(stayed(&out, &s, a), "{tag}: the first moved");
            assert!(
                stayed(&out, &s, 3 - other_curve),
                "{tag}: the third stays out of it"
            );
            // the second's end onto the first's, alone: its other end
            // where it was
            let target = point_at(g(&s, a), still.pos);
            assert!(near2(point_at(g(&out, b), moved.pos), target), "{tag}");
            let far = other(moved.pos);
            assert!(
                near2(point_at(g(&out, b), far), point_at(g(&s, b), far)),
                "{tag}: its other end moved"
            );
        }
    }
    // the arc's start, 12.8 from its centre where its radius is 6, cannot
    // reach the line's end along its circle: its centre and radius change,
    // and it stays an arc from its start to its end
    let out = relate(
        &s,
        K::Coincident,
        &[at(0, Pos::End), at(1, Pos::Start)],
        RefSlot::First,
    );
    let (_, r, w) = round(g(&out, 1));
    assert!(!near(r, 6.0) && w > 0.0 && w < PI, "{:?}", g(&out, 1));
}

/// The corners of an L, drawn from the origin.
const L: [[f64; 2]; 6] = [
    [0.0, 0.0],
    [40.0, 0.0],
    [40.0, 10.0],
    [10.0, 10.0],
    [10.0, 30.0],
    [0.0, 30.0],
];

/// An L drawn as six lines joined end to end, the last stopping at
/// `last`, short of the first's start; `level` holds them horizontal and
/// vertical, as the Line tool draws them.
fn open_l(last: [f64; 2], level: bool) -> SketchState {
    let mut lines: Vec<Geometry> = L.windows(2).map(|w| line(w[0], w[1])).collect();
    lines.push(line(L[5], last));
    let mut rels: Vec<(K, Vec<GeoRef>)> = (0..5)
        .map(|i| (K::Coincident, vec![at(i, Pos::End), at(i + 1, Pos::Start)]))
        .collect();
    if level {
        for i in 0..6 {
            let kind = if i % 2 == 0 {
                K::Horizontal
            } else {
                K::Vertical
            };
            rels.push((kind, vec![edge(i)]));
        }
    }
    let rels: Vec<(K, &[GeoRef], Option<f64>)> =
        rels.iter().map(|(k, r)| (*k, r.as_slice(), None)).collect();
    held(sketch(lines), &rels)
}

/// Closing a profile moves the end that closes it and nothing else: the
/// curve's other end stays, so no neighbour joined to it moves (before that changed the last line moved whole, keeping its length, and took
/// the chain with it).
#[test]
fn closing_a_profile_moves_the_closing_end_alone() {
    let refs = [at(0, Pos::Start), at(5, Pos::End)];
    // drawn freely, the last line stopping off the first's start
    let gap = [1.5, 2.5];
    let s = open_l(gap, false);
    // the first's start picked first: the last line turns and stretches
    // about its start to it
    let out = relate(&s, K::Coincident, &refs, RefSlot::First);
    solved(&out);
    for i in 0..5 {
        assert!(stayed(&out, &s, i), "line {i} moved");
    }
    let (a, b) = ends(g(&out, 5));
    assert!(near2(a, L[5]) && near2(b, L[0]), "{a:?} {b:?}");
    // the other way round: the first line's start goes to the last's end
    let out = relate(&s, K::Coincident, &refs, RefSlot::Second);
    solved(&out);
    for i in 1..6 {
        assert!(stayed(&out, &s, i), "line {i} moved");
    }
    let (a, b) = ends(g(&out, 0));
    assert!(near2(a, gap) && near2(b, L[1]), "{a:?} {b:?}");
    // drawn as the Line tool draws it, each line held horizontal or
    // vertical, the last stopping short along its own line: it stretches
    // down to the start
    let short = [0.0, 2.5];
    let s = open_l(short, true);
    let out = relate(&s, K::Coincident, &refs, RefSlot::First);
    solved(&out);
    for i in 0..5 {
        assert!(stayed(&out, &s, i), "level, line {i} moved");
    }
    let (a, b) = ends(g(&out, 5));
    assert!(near2(a, L[5]) && near2(b, L[0]), "level: {a:?} {b:?}");
    // the first line's start, picked second, cannot go up alone (it is
    // horizontal) and moving the first line whole changes a length
    // further round (the chain cannot shift, its last line put): the end
    // picked first moves alone instead, the fewest shapes changed
    let out = relate(&s, K::Coincident, &refs, RefSlot::Second);
    solved(&out);
    for i in 0..5 {
        assert!(stayed(&out, &s, i), "level, the other way: line {i} moved");
    }
    let (a, b) = ends(g(&out, 5));
    assert!(near2(a, L[5]) && near2(b, L[0]), "level: {a:?} {b:?}");
}

#[test]
fn a_midpoint_either_way_moves_what_was_picked_second() {
    // a line's end and another line's middle, 10 apart
    let s = sketch(vec![
        line([-30.0, 10.0], [30.0, 22.0]),
        line([8.0, -25.0], [-12.0, -5.0]),
    ]);
    let point = at(1, Pos::End);
    // the point picked first: the line slides under it, unturned
    let out = relate(&s, K::Midpoint, &[point, edge(0)], RefSlot::First);
    solved(&out);
    assert!(stayed(&out, &s, 1));
    assert!(near2(middle(g(&out, 0)), [-12.0, -5.0]));
    assert!(near(length(g(&out, 0)), length(g(&s, 0))));
    assert!(near2(direction(g(&out, 0)), direction(g(&s, 0))));
    // the line picked first: the end, picked second, moves alone to its
    // middle, the other line turning and stretching about its start
    // (it slid whole before)
    let out = relate(&s, K::Midpoint, &[point, edge(0)], RefSlot::Second);
    solved(&out);
    assert!(stayed(&out, &s, 0));
    let (a, b) = ends(g(&out, 1));
    assert!(near2(a, [8.0, -25.0]), "its start stays: {a:?}");
    assert!(near2(b, middle(g(&s, 0))), "{b:?}");
}

#[test]
fn a_point_on_a_line_either_way_moves_what_was_picked_second() {
    let s = sketch(vec![
        line([0.0, 0.0], [40.0, 10.0]),
        line([10.0, 20.0], [22.0, 14.0]),
    ]);
    let end = at(1, Pos::End);
    // the end picked first: the line slides and turns under it, keeping
    // its length
    let out = relate(&s, K::PointOnCurve, &[end, edge(0)], RefSlot::First);
    solved(&out);
    assert!(stayed(&out, &s, 1));
    assert!(near(length(g(&out, 0)), length(g(&s, 0))));
    // the line picked first: the end moves alone onto it where it comes
    // nearest, its line turning about its start
    let out = relate(&s, K::PointOnCurve, &[end, edge(0)], RefSlot::Second);
    solved(&out);
    assert!(stayed(&out, &s, 0));
    let (a, b) = ends(g(&out, 1));
    assert!(
        near2(a, [10.0, 20.0]) && near2(b, [24.0, 6.0]),
        "{a:?} {b:?}"
    );
}

/// An end made coincident with an arc's end, either picked first: an
/// arc's end picked second goes round its circle where what it meets is
/// on it, its centre, radius and start kept; elsewhere its start stays
/// and its centre and radius change by the least change of its
/// parameters. A line's end picked second moves alone.
#[test]
fn an_arcs_end_picked_second_keeps_its_circle_where_it_can() {
    let on = [10.0 * 2.2f64.cos(), 10.0 * 2.2f64.sin()];
    let s = sketch(vec![
        arc([0.0, 0.0], 10.0, 0.3, 1.5),
        // a line ending on the arc's circle, past its end
        line([-20.0, -5.0], on),
        // a line ending off it
        line([20.0, 20.0], [5.0, 14.0]),
    ]);
    let start = point_at(g(&s, 0), Pos::Start);
    // on its circle: the arc goes round to it, its sweep alone changing
    let out = relate(
        &s,
        K::Coincident,
        &[at(1, Pos::End), at(0, Pos::End)],
        RefSlot::First,
    );
    solved(&out);
    assert!(stayed(&out, &s, 1) && stayed(&out, &s, 2));
    let (c, r, w) = round(g(&out, 0));
    assert!(near2(c, [0.0, 0.0]) && near(r, 10.0), "{c:?} {r}");
    assert!(near(w, 2.2 - 0.3), "its sweep: {w}");
    assert!(near2(point_at(g(&out, 0), Pos::Start), start));
    // off it: its start stays, its end goes to the line's, and its centre
    // and radius change, by the least change of its parameters (mm and
    // radians as they are): no circle through both ends nearer
    let target = [5.0, 14.0];
    let out = relate(
        &s,
        K::Coincident,
        &[at(2, Pos::End), at(0, Pos::End)],
        RefSlot::First,
    );
    solved(&out);
    assert!(stayed(&out, &s, 2) && stayed(&out, &s, 1));
    assert!(near2(point_at(g(&out, 0), Pos::Start), start));
    assert!(near2(point_at(g(&out, 0), Pos::End), target));
    let (c, r, _) = round(g(&out, 0));
    assert!(!near(r, 10.0), "its radius changes: {r}");
    // the circles through both ends, their centres along the line
    // halfway between them; each measured from the arc as drawn
    let mid = [(start[0] + target[0]) / 2.0, (start[1] + target[1]) / 2.0];
    let (dx, dy) = (target[0] - start[0], target[1] - start[1]);
    let n = [-dy / dx.hypot(dy), dx / dx.hypot(dy)];
    let unwrap = |a: f64, near: f64| a + TAU * ((near - a) / TAU).round();
    let off = |t: f64| {
        let c = [mid[0] + t * n[0], mid[1] + t * n[1]];
        let r = (start[0] - c[0]).hypot(start[1] - c[1]);
        let a0 = unwrap((start[1] - c[1]).atan2(start[0] - c[0]), 0.3);
        let a1 = unwrap((target[1] - c[1]).atan2(target[0] - c[0]), 1.5);
        c[0] * c[0] + c[1] * c[1] + (r - 10.0).powi(2) + (a0 - 0.3).powi(2) + (a1 - 1.5).powi(2)
    };
    let t = (c[0] - mid[0]) * n[0] + (c[1] - mid[1]) * n[1];
    for dt in [-1e-3, 1e-3] {
        assert!(
            off(t + dt) > off(t),
            "a nearer circle {dt} along: {c:?} {r}"
        );
    }
    // the arc's end picked first: the line's end goes to it, the line
    // turning about its start
    let out = relate(
        &s,
        K::Coincident,
        &[at(2, Pos::End), at(0, Pos::End)],
        RefSlot::Second,
    );
    solved(&out);
    assert!(stayed(&out, &s, 0));
    let (a, b) = ends(g(&out, 2));
    let end = point_at(g(&s, 0), Pos::End);
    assert!(near2(a, [20.0, 20.0]) && near2(b, end), "{a:?} {b:?}");
}

/// A spline's end picked second moves its end control point alone.
#[test]
fn a_splines_end_picked_second_moves_its_end_control_point_alone() {
    let s = sketch(vec![
        line([-20.0, 0.0], [0.0, 5.0]),
        corpus::spline(&[[3.0, 8.0], [10.0, 20.0], [25.0, 18.0], [32.0, 6.0]], 3),
    ]);
    let out = relate(
        &s,
        K::Coincident,
        &[at(0, Pos::End), at(1, Pos::Start)],
        RefSlot::First,
    );
    solved(&out);
    assert!(stayed(&out, &s, 0));
    let (before, after) = (poles(g(&s, 1)), poles(g(&out, 1)));
    assert!(near2(after[0], [0.0, 5.0]), "{after:?}");
    for k in 1..4 {
        assert!(near2(after[k], before[k]), "control point {k}: {after:?}");
    }
}

/// An end joined to another curve's (a corner) moves with it, alone: both
/// curves stretch about their other ends.
#[test]
fn a_corner_picked_second_moves_alone() {
    let s = sketch(vec![
        line([0.0, 0.0], [10.0, 10.0]),
        line([10.0, 10.0], [20.0, 0.0]),
        line([-5.0, 15.0], [25.0, 15.0]),
    ]);
    let s = held(
        s,
        &[(K::Coincident, &[at(0, Pos::End), at(1, Pos::Start)], None)],
    );
    // the third line picked first, then the corner: straight up onto it
    let out = relate(
        &s,
        K::PointOnCurve,
        &[at(1, Pos::Start), edge(2)],
        RefSlot::Second,
    );
    solved(&out);
    assert!(stayed(&out, &s, 2));
    let ((a, b), (c, d)) = (ends(g(&out, 0)), ends(g(&out, 1)));
    assert!(near2(a, [0.0, 0.0]) && near2(d, [20.0, 0.0]), "{a:?} {d:?}");
    assert!(
        near2(b, [10.0, 15.0]) && near2(c, [10.0, 15.0]),
        "{b:?} {c:?}"
    );
}

/// Where the end alone cannot meet the relation, its curve moves whole as
/// before; never a curve collapsed.
#[test]
fn an_end_that_cannot_meet_it_alone_moves_its_curve_whole() {
    // a line held vertical, its start put on a point off its line: it
    // slides across whole, its length kept
    let s = held(
        sketch(vec![point([12.0, 3.0]), line([0.0, 10.0], [0.0, 30.0])]),
        &[(K::Vertical, &[edge(1)], None)],
    );
    let out = relate(
        &s,
        K::Coincident,
        &[at(0, Pos::Start), at(1, Pos::Start)],
        RefSlot::First,
    );
    solved(&out);
    assert!(stayed(&out, &s, 0));
    let (a, b) = ends(g(&out, 1));
    assert!(
        near2(a, [12.0, 3.0]) && near2(b, [12.0, 23.0]),
        "{a:?} {b:?}"
    );
    // an end put where its own line's other end is: alone it would leave
    // a line of no length, so the line slides whole there
    let s = sketch(vec![
        line([-10.0, 5.0], [10.0, 5.0]),
        line([10.0, 5.0], [10.0, 20.0]),
    ]);
    let out = relate(
        &s,
        K::Coincident,
        &[at(0, Pos::End), at(1, Pos::End)],
        RefSlot::First,
    );
    solved(&out);
    assert!(stayed(&out, &s, 0));
    assert!(near2(ends(g(&out, 1)).1, [10.0, 5.0]));
    assert!(near(length(g(&out, 1)), 15.0), "{:?}", g(&out, 1));
}

#[test]
fn two_arcs_made_tangent_slide_the_second() {
    let s = sketch(vec![
        arc([0.0, 0.0], 10.0, -0.5, 1.5),
        arc([25.0, 6.0], 5.0, 2.0, 4.0),
    ]);
    for (first, still, slid) in ORDERS {
        let out = relate(&s, K::Tangent, &[edge(0), edge(1)], first);
        solved(&out);
        let (still, slid) = (still as i32, slid as i32);
        assert!(stayed(&out, &s, still), "{first:?}");
        let ((c, r, w), (c0, r0, w0)) = (round(g(&out, slid)), round(g(&s, slid)));
        assert!(near(r, r0) && near(w, w0), "{first:?}: its shape");
        // along the line of centres
        let o = round(g(&s, still)).0;
        let cross = (c0[0] - o[0]) * (c[1] - o[1]) - (c0[1] - o[1]) * (c[0] - o[0]);
        assert!(cross.abs() < 1e-6, "{first:?}: {c:?}");
        let d = (c[0] - o[0]).hypot(c[1] - o[1]);
        assert!(near(d, 15.0), "{first:?}: touching outside, {d}");
    }
}

#[test]
fn a_second_pick_fixed_or_held_moves_the_first() {
    let s = two_lines();
    // fixed
    let fixed = held(s.clone(), &[(K::Fix, &[edge(1)], None)]);
    let out = relate(
        &fixed,
        K::Perpendicular,
        &[edge(0), edge(1)],
        RefSlot::First,
    );
    solved(&out);
    assert!(stayed(&out, &fixed, 1), "the fixed line");
    assert!(near(length(g(&out, 0)), length(g(&s, 0))));
    assert!(
        near2(middle(g(&out, 0)), middle(g(&s, 0))),
        "turned about its middle"
    );
    // held horizontal by its own relation: it cannot turn
    let level = sketch(vec![
        line([-40.0, 10.0], [-10.0, 25.0]),
        line([5.0, 5.0], [35.0, 5.0]),
    ]);
    let level = held(level, &[(K::Horizontal, &[edge(1)], None)]);
    let out = relate(
        &level,
        K::Perpendicular,
        &[edge(0), edge(1)],
        RefSlot::First,
    );
    solved(&out);
    assert!(stayed(&out, &level, 1));
    let (a, b) = ends(g(&out, 0));
    assert!(near(a[0], b[0]), "vertical: {a:?} {b:?}");
    assert!(near(length(g(&out, 0)), length(g(&level, 0))));
    // dimensioned: an angle to the axis, and a length
    let at30 = held(
        two_lines(),
        &[
            (K::Angle, &[edge(1)], Some(13.1340223063963)),
            (K::Distance, &[edge(1)], Some(length(g(&s, 1)))),
        ],
    );
    let out = relate(&at30, K::Parallel, &[edge(0), edge(1)], RefSlot::First);
    solved(&out);
    assert!(stayed(&out, &at30, 1));
    assert!(near(length(g(&out, 0)), length(g(&s, 0))));
}

#[test]
fn a_chain_turns_with_the_second_keeping_its_lengths() {
    // the second line joined end to end to a third, free
    let s = sketch(vec![
        line([-40.0, 10.0], [-10.0, 25.0]),
        line([5.0, 5.0], [35.0, 12.0]),
        line([35.0, 12.0], [45.0, 30.0]),
    ]);
    let s = held(
        s,
        &[(K::Coincident, &[at(1, Pos::End), at(2, Pos::Start)], None)],
    );
    let out = relate(&s, K::Perpendicular, &[edge(0), edge(1)], RefSlot::First);
    solved(&out);
    assert!(stayed(&out, &s, 0));
    for i in [1, 2] {
        assert!(near(length(g(&out, i)), length(g(&s, i))), "line {i}");
    }
    assert!(
        near2(ends(g(&out, 1)).1, ends(g(&out, 2)).0),
        "still joined"
    );
}

#[test]
fn a_length_that_cannot_be_kept_changes() {
    // the second line from the origin, held there; the first fixed: its
    // end out of the second's reach, so the second stretches to it
    let s = sketch(vec![
        line([20.0, 30.0], [40.0, 32.0]),
        line([0.0, 0.0], [10.0, -3.0]),
    ]);
    let s = held(
        s,
        &[
            (K::Fix, &[edge(0)], None),
            (K::Coincident, &[at(1, Pos::Start), origin()], None),
        ],
    );
    let out = relate(
        &s,
        K::Coincident,
        &[at(0, Pos::End), at(1, Pos::End)],
        RefSlot::First,
    );
    solved(&out);
    assert!(stayed(&out, &s, 0));
    let (a, b) = ends(g(&out, 1));
    assert!(
        near2(a, [0.0, 0.0]) && near2(b, [40.0, 32.0]),
        "{a:?} {b:?}"
    );
}

#[test]
fn a_midpoint_that_must_change_a_length_changes_the_seconds() {
    // a point held by dimensions, a line from the origin: the line's
    // middle on the point can only be had by its length
    let s = sketch(vec![point([12.0, 9.0]), line([0.0, 0.0], [8.0, -4.0])]);
    let s = held(
        s,
        &[
            (K::DistanceX, &[origin(), at(0, Pos::Start)], Some(12.0)),
            (K::DistanceY, &[origin(), at(0, Pos::Start)], Some(9.0)),
            (K::Coincident, &[at(1, Pos::Start), origin()], None),
        ],
    );
    for first in [RefSlot::First, RefSlot::Second] {
        let out = relate(&s, K::Midpoint, &[at(0, Pos::Start), edge(1)], first);
        solved(&out);
        assert!(stayed(&out, &s, 0));
        let (a, b) = ends(g(&out, 1));
        assert!(
            near2(a, [0.0, 0.0]) && near2(b, [24.0, 18.0]),
            "{first:?}: {b:?}"
        );
    }
}

#[test]
fn a_line_made_horizontal_turns_about_its_middle() {
    let s = sketch(vec![line([0.0, 0.0], [20.0, 9.0])]);
    let out = relate(&s, K::Horizontal, &[edge(0)], RefSlot::First);
    solved(&out);
    let (a, b) = ends(g(&out, 0));
    assert!(near(a[1], b[1]));
    assert!(near(length(g(&out, 0)), length(g(&s, 0))));
    assert!(near2(middle(g(&out, 0)), middle(g(&s, 0))));
    // as any edit: shortened to where its ends were across
    let p = plain(&s, K::Horizontal, &[edge(0)]);
    assert!(near(length(g(&p, 0)), 20.0));
}

#[test]
fn a_relation_that_cannot_hold_is_named_and_moves_nothing() {
    // a point dimensioned 5 from the origin, put on the origin
    let p = held(
        sketch(vec![point([5.0, 2.0])]),
        &[(K::DistanceX, &[origin(), at(0, Pos::Start)], Some(5.0))],
    );
    let out = relate(
        &p,
        K::Coincident,
        &[at(0, Pos::Start), origin()],
        RefSlot::First,
    );
    assert_eq!(
        out.solve.status,
        SolveStatus::Conflicting,
        "{:?}",
        out.solve
    );
    assert_eq!(out.geometry, p.geometry);
    let s = sketch(vec![
        line([0.0, 0.0], [20.0, 0.0]),
        line([30.0, 0.0], [30.0, 15.0]),
    ]);
    let s = held(
        s,
        &[
            (K::Horizontal, &[edge(0)], None),
            (K::Vertical, &[edge(1)], None),
        ],
    );
    // and one that holds already moves nothing
    let mut twice = s.clone();
    let id = push(&mut twice, K::Horizontal, &[edge(0)], None);
    cad_gcs::relate_with(
        &mut cad_gcs::Solver::new(),
        &mut twice,
        None,
        &[(id, RefSlot::First)],
    );
    assert_eq!(twice.solve.status, SolveStatus::Redundant);
    assert_eq!(twice.geometry, s.geometry);
}

#[test]
fn symmetric_keeps_the_first_pick() {
    // two points about a line: the point picked first stays
    let s = sketch(vec![
        line([0.0, -20.0], [0.0, 20.0]),
        point([-15.0, 5.0]),
        point([12.0, 9.0]),
    ]);
    let refs = [at(1, Pos::Start), at(2, Pos::Start), edge(0)];
    for (first, still) in [
        (RefSlot::First, 1),
        (RefSlot::Second, 2),
        (RefSlot::Third, 0),
    ] {
        let mut out = s.clone();
        let id = push(&mut out, K::Symmetric, &refs, None);
        cad_gcs::relate_with(&mut cad_gcs::Solver::new(), &mut out, None, &[(id, first)]);
        solved(&out);
        assert!(stayed(&out, &s, still), "{first:?}");
        assert!(near(length(g(&out, 0)), 40.0));
    }
    let _ = PI;
}

/// The corpus's relating cases (`corpus::relating`, recorded on FreeCAD,
/// which moves both and changes lengths): each, as the engine solves it,
/// meets its relation with what was picked first where it was. A second
/// pick that is an edge keeps its curve's shape (but its length or radius
/// under Equal); one that is an end moves alone, its curve's other end
/// where it was, but where that cannot meet the relation (a line made
/// tangent where it meets an arc held): its shape is kept.
#[test]
fn the_corpus_relations_keep_the_first_pick_and_move_an_end_alone() {
    let shape = |g: &Geometry| -> Vec<f64> {
        match *g {
            Geometry::Line { .. } => vec![length(g)],
            Geometry::Arc { .. } | Geometry::Circle { .. } => {
                let (_, r, w) = round(g);
                vec![r, w]
            }
            _ => vec![],
        }
    };
    let (mut seen, mut alone, mut turned) = (0, 0, 0);
    for case in corpus::cases().iter().filter(|c| c.family == "relate") {
        let out = corpus::solve(case);
        solved(&out);
        let c = case.state.constraints.last().unwrap();
        let refs = [Some(c.first), c.second];
        let first = refs[case.picked.unwrap().index()].unwrap().geo.0;
        let picked = refs[1 - case.picked.unwrap().index()].unwrap();
        let second = picked.geo.0;
        assert!(
            stayed(&out, &case.state, first),
            "{}: the first pick",
            case.name
        );
        let (a, b) = (shape(g(&case.state, second)), shape(g(&out, second)));
        let kept = a.iter().zip(&b).all(|(x, y)| near(*x, *y));
        if matches!(picked.pos, Pos::Start | Pos::End) {
            let far = other(picked.pos);
            let put = near2(
                point_at(g(&out, second), far),
                point_at(g(&case.state, second), far),
            );
            if put {
                alone += 1;
            } else {
                // only where a tangency at a joint cannot be met so
                assert!(
                    c.kind == K::Tangent && kept,
                    "{}: its other end moved, its shape {a:?} became {b:?}",
                    case.name
                );
                turned += 1;
            }
        } else {
            for (k, (x, y)) in a.iter().zip(&b).enumerate() {
                // Equal sizes the second (its length, an arc's radius)
                if c.kind == K::Equal && k == 0 {
                    assert!(near(*y, shape(g(&case.state, first))[0]), "{}", case.name);
                } else {
                    assert!(near(*x, *y), "{}: {a:?} became {b:?}", case.name);
                }
            }
        }
        seen += 1;
    }
    assert_eq!(seen, 48);
    // alone: the four coincident cases, the midpoint and on cases with the
    // line picked first (two each) and the joints' arcs picked second
    // (two, each bent to the line with its end put); turned whole: the
    // joints' lines picked second (two)
    assert_eq!((alone, turned), (10, 2));
}
