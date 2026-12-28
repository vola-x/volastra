//! Every relation against every kind of reference it could be given
//! (`corpus::matrix_all`; the corpus keeps a sixth, which FreeCAD records
//! and `tests/corpus.rs` compares): what the engine does with each,
//! whatever FreeCAD does. `CAD_MATRIX_ALL=1` runs the whole product
//! (about nine thousand sketches); otherwise the sixth. For each:
//!
//! - nothing panics and nothing comes back that is not a number;
//! - a relation the engine takes is met by what it solves to, and one it
//!   refuses is named malformed and moves nothing;
//! - a dimension of what the geometry measures moves nothing;
//! - solving what was solved says the same and moves nothing;
//! - the relation, made a reference, holds nothing and measures the same.
//!
//! And a table of what the usual relations cost: the freedoms each takes
//! from free geometry.

mod common;

use cad_gcs::corpus::Case;
use common::*;

fn all() -> Vec<Case> {
    if std::env::var_os("CAD_MATRIX_ALL").is_some() {
        corpus::matrix_all()
    } else {
        corpus::cases()
            .into_iter()
            .filter(|c| c.family == "matrix")
            .collect()
    }
}

/// Whether the last relation is in a form FreeCAD's constructor takes
/// (`corpus::constructible`): the forms every relation is defined in.
fn usual_form(s: &SketchState) -> bool {
    let c = &s.constraints[s.constraints.len() - 1];
    let pattern: Vec<bool> = [Some(c.first), c.second, c.third]
        .into_iter()
        .flatten()
        .map(|r| r.pos != Pos::None)
        .collect();
    corpus::constructible(c.kind, &pattern)
}

fn finite(s: &SketchState) -> bool {
    serde_json::to_string(&s.geometry).is_ok_and(|t| !t.contains("null"))
}

#[test]
fn every_relation_is_met_or_refused_and_nothing_else_happens() {
    let cases = all();
    assert!(cases.len() > 1000, "{}", cases.len());
    let mut taken = 0;
    let mut refused = 0;
    for case in &cases {
        let s = solve_state(&case.state);
        let tag = &case.name;
        assert!(finite(&s), "{tag}: not a number");
        let relation = case.state.constraints.len() - 1;
        let rows = cad_gcs::testing::rows(&case.state);
        if !s.solve.malformed.is_empty() {
            refused += 1;
            assert_eq!(
                s.solve.status,
                SolveStatus::Malformed,
                "{tag}: {:?}",
                s.solve
            );
            assert_eq!(ids(&s.solve.malformed), vec![relation as u32], "{tag}");
            assert_eq!(rows[relation], 0, "{tag}: a refused relation makes rows");
            assert_eq!(off(&s, &case.state), 0.0, "{tag}: moved while refusing");
            continue;
        }
        taken += 1;
        // a relation taken makes rows, unless it is a reference or a Fix,
        // which holds by making what it holds constant
        let c = &case.state.constraints[relation];
        assert!(
            rows[relation] > 0 || !c.driving || c.kind == K::Fix,
            "{tag}"
        );
        // no curve the sketch drew is collapsed to meet it
        let len = |g: &Geometry| match g {
            Geometry::Line { start, end } => dist(*start, *end),
            _ => 1.0,
        };
        assert!(
            !s.geometry
                .iter()
                .zip(&case.state.geometry)
                .any(|(a, b)| len(&a.geometry) < 1e-6 && len(&b.geometry) > 1e-3),
            "{tag}: a line collapsed: {:?}",
            s.solve
        );
        if matches!(
            s.solve.status,
            SolveStatus::Ok | SolveStatus::Redundant | SolveStatus::PartiallyRedundant
        ) {
            let r = corpus::worst_residual(&s);
            assert!(r < 1e-6, "{tag}: solved with {r:e} unmet: {:?}", s.solve);
        }
        // solved again, the same
        let again = solve_state(&s);
        assert_eq!(again.solve.status, s.solve.status, "{tag}");
        assert_eq!(again.solve.dof, s.solve.dof, "{tag}");
        if matches!(s.solve.status, SolveStatus::Ok) {
            assert!(
                off(&again, &s) < 1e-6,
                "{tag}: solved again, moved {}",
                off(&again, &s)
            );
        }
        // a dimension of what is measured moves nothing
        let kind = case.state.constraints[relation].kind;
        if kind.is_dimensional()
            && matches!(s.solve.status, SolveStatus::Ok)
            && usual_form(&case.state)
        {
            assert!(
                off(&s, &case.state) < 1e-6,
                "{tag}: a measured dimension moved {}",
                off(&s, &case.state)
            );
        }
    }
    assert!(
        taken > 300 && refused > 100,
        "{taken} taken, {refused} refused"
    );
}

/// The relation as a reference: it moves nothing, and measures what it
/// would have held, to the value it was made with.
#[test]
fn a_dimension_made_a_reference_holds_nothing_and_reads_the_same() {
    let mut checked = 0;
    for case in all() {
        let last = case.state.constraints.len() - 1;
        if !case.state.constraints[last].kind.is_dimensional() || case.name.contains("spline") {
            continue;
        }
        let before = solve_state(&case.state);
        if before.solve.status != SolveStatus::Ok {
            continue;
        }
        let mut state = case.state.clone();
        state.constraints[last].driving = false;
        state.constraints[last].value = Some(1234.5);
        let s = solve_state(&state);
        assert_eq!(
            s.solve.status,
            SolveStatus::Ok,
            "{}: {:?}",
            case.name,
            s.solve
        );
        assert!(
            off(&s, &case.state) < 1e-9,
            "{}: a reference moved geometry",
            case.name
        );
        let read = s.constraints[last].value.unwrap();
        let held = case.state.constraints[last].value.unwrap();
        assert!(
            near(read.abs(), held.abs(), 1e-6 * (1.0 + held.abs())),
            "{}: reads {read}, measured {held}",
            case.name
        );
        checked += 1;
    }
    // (a hundred and three before a point alone stopped being read as its
    // curve's length or sweep, refused now)
    assert!(checked > 90, "{checked}");
}

/// What each usual relation costs: the freedoms it takes from free,
/// generic geometry (the rows it makes, none dependent). The numbers are
/// planegcs's.
#[test]
fn the_usual_relations_take_the_freedom_planegcs_takes() {
    let mut b = Builder::default();
    let l1 = b.line([0.0, 0.0], [10.0, 2.0]);
    let l2 = b.line([3.0, 9.0], [12.0, 13.0]);
    let c1 = b.circle([30.0, 0.0], 4.0);
    let c2 = b.circle([40.0, 5.0], 6.0);
    let a1 = b.arc([50.0, 0.0], 5.0, 0.3, 2.0);
    let a2 = b.arc([62.0, 3.0], 6.0, 0.5, 2.4);
    let p = b.point([20.0, 20.0]);
    let q = b.point([25.0, 22.0]);
    let base = solved(&b).solve.dof;
    assert_eq!(base, 4 + 4 + 3 + 3 + 5 + 5 + 2 + 2);
    let value = |kind: K| {
        // what a dimension of this kind measures at the drawn geometry
        let mut t = b.clone();
        t.measured(kind, at(l1, Pos::Start), Some(at(l1, Pos::End)))
    };
    let _ = value;
    // (kind, first, second, third, value, freedoms taken)
    type Row = (
        &'static str,
        K,
        GeoRef,
        Option<GeoRef>,
        Option<GeoRef>,
        Option<f64>,
        i32,
    );
    let table: Vec<Row> = vec![
        (
            "coincident points",
            K::Coincident,
            at(l1, Pos::End),
            Some(at(l2, Pos::Start)),
            None,
            None,
            2,
        ),
        (
            "coincident line end and arc end",
            K::Coincident,
            at(l1, Pos::End),
            Some(at(a1, Pos::Start)),
            None,
            None,
            2,
        ),
        (
            "horizontal line",
            K::Horizontal,
            edge(l1),
            None,
            None,
            None,
            1,
        ),
        ("vertical line", K::Vertical, edge(l1), None, None, None, 1),
        (
            "horizontal points",
            K::Horizontal,
            at(p, Pos::Start),
            Some(at(q, Pos::Start)),
            None,
            None,
            1,
        ),
        (
            "parallel",
            K::Parallel,
            edge(l1),
            Some(edge(l2)),
            None,
            None,
            1,
        ),
        (
            "perpendicular",
            K::Perpendicular,
            edge(l1),
            Some(edge(l2)),
            None,
            None,
            1,
        ),
        (
            "collinear",
            K::Collinear,
            edge(l1),
            Some(edge(l2)),
            None,
            None,
            2,
        ),
        (
            "equal lines",
            K::Equal,
            edge(l1),
            Some(edge(l2)),
            None,
            None,
            1,
        ),
        (
            "equal circles",
            K::Equal,
            edge(c1),
            Some(edge(c2)),
            None,
            None,
            1,
        ),
        (
            "equal arcs",
            K::Equal,
            edge(a1),
            Some(edge(a2)),
            None,
            None,
            1,
        ),
        (
            "concentric",
            K::Concentric,
            edge(c1),
            Some(edge(c2)),
            None,
            None,
            2,
        ),
        (
            "concentric circle and arc",
            K::Concentric,
            edge(c1),
            Some(edge(a1)),
            None,
            None,
            2,
        ),
        (
            "tangent line and circle",
            K::Tangent,
            edge(l1),
            Some(edge(c1)),
            None,
            None,
            1,
        ),
        (
            "tangent circles",
            K::Tangent,
            edge(c1),
            Some(edge(c2)),
            None,
            None,
            1,
        ),
        (
            "tangent circle and arc",
            K::Tangent,
            edge(c1),
            Some(edge(a1)),
            None,
            None,
            1,
        ),
        (
            "tangent line end to arc end",
            K::Tangent,
            at(l1, Pos::End),
            Some(at(a1, Pos::Start)),
            None,
            None,
            3,
        ),
        (
            "midpoint",
            K::Midpoint,
            at(p, Pos::Start),
            Some(edge(l1)),
            None,
            None,
            2,
        ),
        (
            "point on line",
            K::PointOnCurve,
            at(p, Pos::Start),
            Some(edge(l1)),
            None,
            None,
            1,
        ),
        (
            "point on circle",
            K::PointOnCurve,
            at(p, Pos::Start),
            Some(edge(c1)),
            None,
            None,
            1,
        ),
        (
            "point on arc",
            K::PointOnCurve,
            at(p, Pos::Start),
            Some(edge(a1)),
            None,
            None,
            1,
        ),
        (
            "symmetric about a line",
            K::Symmetric,
            at(p, Pos::Start),
            Some(at(q, Pos::Start)),
            Some(edge(l1)),
            None,
            2,
        ),
        (
            "symmetric about a point",
            K::Symmetric,
            at(p, Pos::Start),
            Some(at(q, Pos::Start)),
            Some(at(l2, Pos::Start)),
            None,
            2,
        ),
        ("length", K::Distance, edge(l1), None, None, Some(7.0), 1),
        (
            "distance of points",
            K::Distance,
            at(p, Pos::Start),
            Some(at(q, Pos::Start)),
            None,
            Some(7.0),
            1,
        ),
        (
            "distance of a point to a line",
            K::Distance,
            at(p, Pos::Start),
            Some(edge(l1)),
            None,
            Some(7.0),
            1,
        ),
        (
            "rim to a line",
            K::Distance,
            edge(c1),
            Some(edge(l1)),
            None,
            Some(7.0),
            1,
        ),
        (
            "rim to a rim",
            K::Distance,
            edge(c1),
            Some(edge(c2)),
            None,
            Some(3.0),
            1,
        ),
        (
            "arc length",
            K::Distance,
            edge(a1),
            None,
            None,
            Some(9.0),
            1,
        ),
        (
            "distance x",
            K::DistanceX,
            at(l1, Pos::Start),
            Some(at(l2, Pos::End)),
            None,
            Some(7.0),
            1,
        ),
        (
            "distance y of a line",
            K::DistanceY,
            edge(l1),
            None,
            None,
            Some(7.0),
            1,
        ),
        (
            "a point's x",
            K::DistanceX,
            at(p, Pos::Start),
            None,
            None,
            Some(7.0),
            1,
        ),
        (
            "radius of a circle",
            K::Radius,
            edge(c1),
            None,
            None,
            Some(7.0),
            1,
        ),
        (
            "radius of an arc",
            K::Radius,
            edge(a1),
            None,
            None,
            Some(7.0),
            1,
        ),
        ("diameter", K::Diameter, edge(c1), None, None, Some(7.0), 1),
        (
            "angle of a line",
            K::Angle,
            edge(l1),
            None,
            None,
            Some(33.0),
            1,
        ),
        (
            "angle between lines",
            K::Angle,
            edge(l1),
            Some(edge(l2)),
            None,
            Some(33.0),
            1,
        ),
        (
            "angle of an arc",
            K::Angle,
            edge(a1),
            None,
            None,
            Some(80.0),
            1,
        ),
        ("fix a line", K::Fix, edge(l1), None, None, None, 4),
        ("fix a circle", K::Fix, edge(c1), None, None, None, 3),
        ("fix an arc", K::Fix, edge(a1), None, None, None, 5),
        ("fix a point", K::Fix, edge(p), None, None, None, 2),
    ];
    let mut bad = vec![];
    for (name, kind, first, second, third, value, taken) in table {
        let mut t = b.clone();
        t.rel(kind, first, second, third, value);
        let s = solve_state(&t.s);
        if !matches!(s.solve.status, SolveStatus::Ok) {
            bad.push(format!("{name}: {:?}", s.solve));
            continue;
        }
        let got = base - s.solve.dof;
        if got != taken {
            bad.push(format!("{name}: took {got} freedoms, expected {taken}"));
        }
        let r = corpus::worst_residual(&s);
        if r > 1e-8 {
            bad.push(format!("{name}: {r:e} unmet"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The relation forms the engine and FreeCAD read differently, settled: a malformed form refused with a sentence; a form
/// clear in either order read the same; a line's middle a point of it, as
/// the protocol says; FreeCAD's surprising readings refused.
#[test]
fn relation_forms_read_as_settled() {
    let mut b = Builder::default();
    let l = b.line([0.0, 0.0], [10.0, 2.0]);
    let m = b.line([3.0, 9.0], [12.0, 13.0]);
    let c = b.circle([30.0, 0.0], 4.0);
    let a = b.arc([50.0, 0.0], 5.0, 0.3, 2.0);
    let p = b.point([20.0, 20.0]);
    let q = b.point([25.0, 22.0]);
    let with = |kind: K, refs: &[GeoRef], value: Option<f64>| {
        let mut t = b.clone();
        t.rel(
            kind,
            refs[0],
            refs.get(1).copied(),
            refs.get(2).copied(),
            value,
        );
        solve_state(&t.s)
    };
    // rule 1: one point alone measures nothing; the sentence names it
    for (kind, value) in [(K::Distance, 7.0), (K::Angle, 30.0)] {
        for pos in [Pos::Start, Pos::End, Pos::Mid] {
            let s = with(kind, &[at(l, pos)], Some(value));
            assert_eq!(s.solve.status, SolveStatus::Malformed, "{kind:?} {pos:?}");
            let said = s.solve.message.clone().unwrap_or_default();
            assert!(said.starts_with("Relation 0 is not valid"), "{said}");
            assert_eq!(off(&s, &b.s), 0.0);
        }
    }
    // rule 2: the edge first and the point second read as the other way
    for (kind, point, curve) in [
        (K::Perpendicular, at(m, Pos::Start), edge(l)),
        (K::Tangent, at(a, Pos::Start), edge(l)),
        (K::PointOnCurve, at(p, Pos::Start), edge(c)),
    ] {
        let one = with(kind, &[point, curve], None);
        let other = with(kind, &[curve, point], None);
        assert_solved(&one);
        assert_eq!(one.solve, other.solve, "{kind:?}");
        assert!(off(&one, &other) < 1e-12, "{kind:?}");
    }
    let one = with(
        K::Symmetric,
        &[at(p, Pos::Start), at(q, Pos::Start), edge(l)],
        None,
    );
    for refs in [
        [at(p, Pos::Start), edge(l), at(q, Pos::Start)],
        [edge(l), at(p, Pos::Start), at(q, Pos::Start)],
    ] {
        let other = with(K::Symmetric, &refs, None);
        assert_solved(&other);
        assert_eq!(one.solve, other.solve);
        assert!(off(&one, &other) < 1e-12);
    }
    // rule 3: a line's middle is a point of it
    let s = with(K::Coincident, &[at(p, Pos::Start), at(l, Pos::Mid)], None);
    assert_solved(&s);
    assert!(dist(point_of(&s, p, Pos::Start), middle(geo(&s, l))) < 1e-9);
    // rules 1 and 4: FreeCAD's surprising readings refused
    for (kind, refs) in [
        (K::Collinear, vec![edge(l), edge(a)]),
        (K::Collinear, vec![at(l, Pos::Start), at(m, Pos::End)]),
        (K::Concentric, vec![at(p, Pos::Start), edge(c)]),
        (K::Concentric, vec![at(a, Pos::Start), edge(c)]),
        (K::Midpoint, vec![at(p, Pos::Start), edge(a)]),
        (K::Midpoint, vec![at(p, Pos::Start), at(l, Pos::End)]),
        (K::Tangent, vec![at(c, Pos::Mid), edge(l)]),
        (K::Perpendicular, vec![at(a, Pos::Mid), at(m, Pos::End)]),
        (K::Parallel, vec![at(l, Pos::Start), edge(m)]),
        (K::Equal, vec![at(l, Pos::Start), at(m, Pos::Start)]),
    ] {
        let s = with(kind, &refs, None);
        assert_eq!(s.solve.status, SolveStatus::Malformed, "{kind:?} {refs:?}");
        assert!(s.solve.message.is_some(), "{kind:?}");
        assert_eq!(off(&s, &b.s), 0.0, "{kind:?}");
    }
    for (kind, value) in [(K::Radius, 3.0), (K::Diameter, 6.0)] {
        let s = with(kind, &[at(c, Pos::Mid)], Some(value));
        assert_eq!(s.solve.status, SolveStatus::Malformed, "{kind:?}");
    }
}
