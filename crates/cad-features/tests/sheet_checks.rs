//! The manufacturing checks: each fires on a generated case with the
//! number worked by hand, and stays quiet on its neighbour. A plate lies on XY from z = 0
//! to its thickness; a right-angle flange on its far edge starts its bend `R + T` back.

mod common;
use cad_core::sheet_metal::{BendRow, BendRule, BendTable, KRow, KTable, SheetLimits};
use cad_features::{
    BaseFlange, Bodies, Body, Checked, Cx, EdgeFlange, Finding, FindingKind, FlangeFrom,
    FlangePosition, Profile, ReliefKind, SheetSide, Target, base_flange, edge_flange, normal_cut,
    sheet_checks, unfold,
};
use cad_model::ObjectId;
use cad_occt::{Cancel, Kind};
use common::*;

const T: f64 = 2.0;
const R: f64 = 3.0;
const K: f64 = 0.4;
const W: f64 = 100.0;
const D: f64 = 60.0;

fn plate_of(geos: Vec<(cad_protocol::sketch::Geometry, bool)>) -> Bodies {
    let sk = sketch_on(XY, geos);
    let w = wires(1000, &sk);
    base_flange(
        1,
        &BaseFlange {
            profile: Profile::Sketch(ObjectId(1000)),
            thickness: T,
            radius: R,
            rule: BendRule::K(K),
            side: SheetSide::One,
            depth: 0.0,
            mid_depth: false,
        },
        &XY,
        &w,
        &Cancel::new(),
    )
    .expect("a plate")
}

fn spec(edges: Vec<Target>, length: f64) -> EdgeFlange {
    EdgeFlange {
        base: ObjectId(1),
        edges,
        length,
        angle: 90.0,
        from: FlangeFrom::OuterSharp,
        position: FlangePosition::MaterialInside,
        flip: false,
        radius: None,
        start_offset: 0.0,
        end_offset: 0.0,
        relief: ReliefKind::Rectangular,
        relief_width: None,
        relief_depth: None,
        gap: 1.0,
    }
}

fn edge(b: &Bodies, p: [f64; 3]) -> Target {
    target_at(b, 1, Kind::Edge, p)
}

fn the(b: &Bodies) -> &Body {
    b.iter().next().expect("a body")
}

/// A plate with a flange of this length on its far edge.
fn an_l(length: f64) -> Bodies {
    let b = plate_of(rect(0.0, 0.0, W, D));
    let far = edge(&b, [W / 2.0, D, T]);
    edge_flange(2, &spec(vec![far], length), &Cx::of(&b), &Cancel::new()).expect("a flange")
}

fn cut_on_top(b: &Bodies, geos: Vec<(cad_protocol::sketch::Geometry, bool)>) -> Bodies {
    let plane = at(T);
    let sk = sketch_on(plane, geos);
    let w = wires(2000, &sk);
    normal_cut(9, &plane, &w, b, &Default::default(), &Cancel::new())
        .expect("it cuts")
        .0
}

fn checks(b: &Bodies, limits: &SheetLimits) -> Checked {
    checks_under(b, limits, None)
}

fn checks_under(b: &Bodies, limits: &SheetLimits, rule: Option<BendRule>) -> Checked {
    let own = move |_| rule.clone();
    match sheet_checks(the(b), &own, limits, &Cancel::new()) {
        Ok(c) => c,
        Err(e) => panic!("it should be read: {e}"),
    }
}

fn of(c: &Checked, kind: FindingKind) -> Vec<&Finding> {
    c.findings.iter().filter(|f| f.kind == kind).collect()
}

fn long(f: &Finding) -> f64 {
    let [a, b] = f.line.expect("it says what it measured");
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn says(f: &Finding, words: &str) {
    assert!(
        f.message.contains(words),
        "{} should say {words}",
        f.message
    );
}

const USUAL: SheetLimits = SheetLimits {
    hole_to_bend: None,
    flange: None,
    relief_width: None,
    relief_depth: None,
};

#[test]
fn a_plain_flange_has_nothing_to_say() {
    let c = checks(&an_l(40.0), &USUAL);
    assert_eq!(c.findings, [], "nothing wrong here");
    assert_eq!(c.bends, 1, "and it looked");
    assert_eq!(c.holes, 0);
    // what it held it to, worked out for this sheet
    assert_eq!(c.used.hole_to_bend, 2.5 * T);
    assert_eq!(c.used.flange, [4.0 * R, 4.0 * R]);
    assert_eq!(c.used.relief_width, T);
    assert_eq!(c.used.relief_depth, [R, R]);
}

#[test]
fn a_hole_too_near_a_bend_is_said_with_its_distance() {
    // the bend starts at y = 55; a circle of radius 3 at y = 49 reaches 52
    let near = cut_on_top(&an_l(40.0), vec![circle([50.0, 49.0], 3.0)]);
    let c = checks(&near, &USUAL);
    assert_eq!(c.holes, 1);
    let found = of(&c, FindingKind::HoleNearBend);
    assert_eq!(found.len(), 1, "{:?}", c.findings);
    says(found[0], "A hole is 3 mm from the start of Bend 1");
    says(found[0], "The limit is 5 mm");
    assert!((long(found[0]) - 3.0).abs() < 1e-6, "{}", long(found[0]));
    assert!(found[0].bend.is_some());
    assert!(!found[0].faces.is_empty(), "something to light");
    // its neighbour, further off: the first clear place is 5 from the bend
    let clear = cut_on_top(&an_l(40.0), vec![circle([50.0, 47.0], 3.0)]);
    assert_eq!(checks(&clear, &USUAL).findings, []);
    // a limit typed is the limit
    let tight = SheetLimits {
        hole_to_bend: Some(2.0),
        ..USUAL
    };
    assert_eq!(checks(&near, &tight).findings, []);
    let wide = SheetLimits {
        hole_to_bend: Some(9.0),
        ..USUAL
    };
    assert_eq!(
        of(&checks(&clear, &wide), FindingKind::HoleNearBend).len(),
        1
    );
}

#[test]
fn a_cut_out_is_measured_the_same_and_named_for_what_it_is() {
    // a rectangle reaching y = 53
    let near = cut_on_top(&an_l(40.0), rect(30.0, 40.0, 20.0, 13.0));
    let c = checks(&near, &USUAL);
    let found = of(&c, FindingKind::HoleNearBend);
    assert_eq!(found.len(), 1, "{:?}", c.findings);
    says(found[0], "A cut-out is 2 mm from");
    assert!((long(found[0]) - 2.0).abs() < 1e-6);
    let clear = cut_on_top(&an_l(40.0), rect(30.0, 30.0, 20.0, 20.0));
    assert_eq!(checks(&clear, &USUAL).findings, []);
}

#[test]
fn a_hole_past_the_end_of_a_bend_is_measured_to_where_the_bend_stops() {
    // a flange on the far edge's middle, stopping 30 from each end: x 30 to 70
    let b = plate_of(rect(0.0, 0.0, W, D));
    let far = edge(&b, [W / 2.0, D, T]);
    let wall = EdgeFlange {
        start_offset: 30.0,
        end_offset: 30.0,
        relief_width: Some(T),
        relief_depth: Some(R),
        ..spec(vec![far], 40.0)
    };
    let l = edge_flange(2, &wall, &Cx::of(&b), &Cancel::new()).expect("a flange");
    // beside the bend's end, at y = 50: square to it, it is past the bend's line
    let beyond = cut_on_top(&l, vec![circle([10.0, 50.0], 2.0)]);
    assert_eq!(
        of(&checks(&beyond, &USUAL), FindingKind::HoleNearBend).len(),
        0,
        "20 mm off along the line"
    );
    let beside = cut_on_top(&l, vec![circle([25.0, 53.0], 1.0)]);
    let c = checks(&beside, &USUAL);
    let found = of(&c, FindingKind::HoleNearBend);
    assert_eq!(found.len(), 1, "{:?}", c.findings);
    // from (25, 53) to the start line's end (30, 55), less the radius
    let want = (5f64.powi(2) + 2f64.powi(2)).sqrt() - 1.0;
    assert!((long(found[0]) - want).abs() < 1e-6, "{}", long(found[0]));
}

#[test]
fn a_hole_across_a_bend_is_said_to_run_onto_it() {
    let across = cut_on_top(
        &an_l(40.0),
        vec![circle(
            [50.0, D - (R + T) + 90f64.to_radians() * (R + K * T) / 2.0],
            9.0,
        )],
    );
    let c = checks(&across, &USUAL);
    let found = of(&c, FindingKind::HoleNearBend);
    assert!(!found.is_empty(), "{:?}", c.findings);
    says(found[0], "A hole is on Bend 1");
}

#[test]
fn a_short_flange_is_said_with_its_length_to_the_sharp() {
    // 4 r is 12 here: a flange asked for 10 to the sharp is 10
    let c = checks(&an_l(10.0), &USUAL);
    let found = of(&c, FindingKind::ShortFlange);
    assert_eq!(found.len(), 1, "{:?}", c.findings);
    says(found[0], "The leg at Bend 1 is 10 mm to the virtual sharp");
    says(found[0], "A press brake needs 12 mm");
    // what it drew is the straight part, to the sharp less the setback
    assert!((long(found[0]) - (10.0 - (R + T))).abs() < 1e-6);
    assert!(!found[0].faces.is_empty());
    // its neighbour at the limit
    assert_eq!(
        of(&checks(&an_l(12.0), &USUAL), FindingKind::ShortFlange).len(),
        0
    );
    // and typed
    let shop = SheetLimits {
        flange: Some(9.0),
        ..USUAL
    };
    assert_eq!(
        of(&checks(&an_l(10.0), &shop), FindingKind::ShortFlange).len(),
        0
    );
}

#[test]
fn a_leg_is_held_by_its_longest_part() {
    // a tab cut out of the leg's side leaves it short only part of the way along
    let tall = an_l(40.0);
    let plane = plane_through([0.0, D, 0.0], [0.0, 1.0, 0.0]);
    let sk = sketch_on(plane, rect(-40.0, 15.0, 30.0, 40.0));
    let w = wires(2000, &sk);
    if let Ok((notched, _)) = normal_cut(9, &plane, &w, &tall, &Default::default(), &Cancel::new())
    {
        assert_eq!(
            of(&checks(&notched, &USUAL), FindingKind::ShortFlange).len(),
            0,
            "the rest of its length still holds it"
        );
    }
}

#[test]
fn a_small_relief_is_said_for_each_way_it_is_small() {
    let b = plate_of(rect(0.0, 0.0, W, D));
    let far = edge(&b, [W / 2.0, D, T]);
    let build = |width: f64, depth: f64| {
        let x = EdgeFlange {
            start_offset: 30.0,
            end_offset: 30.0,
            relief_width: Some(width),
            relief_depth: Some(depth),
            ..spec(vec![far.clone()], 40.0)
        };
        edge_flange(2, &x, &Cx::of(&b), &Cancel::new()).expect("a flange")
    };
    // its neighbour, at the limits: as wide as the thickness, as deep as the radius
    assert_eq!(
        of(&checks(&build(T, R), &USUAL), FindingKind::SmallRelief).len(),
        0
    );
    // too narrow, at both its ends
    let narrow = build(0.5, R);
    let c = checks(&narrow, &USUAL);
    let found = of(&c, FindingKind::SmallRelief);
    assert_eq!(found.len(), 2, "{:?}", c.findings);
    says(found[0], "0.5 mm wide");
    says(found[0], "The limit is 2 mm");
    assert!(!found[0].faces.is_empty());
    // too shallow
    let shallow = build(T, 1.0);
    let c = checks(&shallow, &USUAL);
    let found = of(&c, FindingKind::SmallRelief);
    assert_eq!(found.len(), 2, "{:?}", c.findings);
    says(found[0], "goes 1 mm past the start of the bend");
    says(found[0], "The limit is 3 mm");
    // both, limits typed
    let shop = SheetLimits {
        relief_width: Some(0.5),
        relief_depth: Some(1.0),
        ..USUAL
    };
    assert_eq!(
        of(&checks(&build(0.5, 1.0), &shop), FindingKind::SmallRelief).len(),
        0
    );
    // a flange the whole edge's length has none to be small
    assert_eq!(
        of(&checks(&an_l(40.0), &USUAL), FindingKind::SmallRelief).len(),
        0
    );
}

/// A plate with a slot 20 wide up its far edge, and a flange on each of the slot's sides.
/// In the flat they reach into the slot towards each other.
fn slotted(length: f64) -> Bodies {
    let b = plate_of(polygon(&[
        [0.0, 0.0],
        [W, 0.0],
        [W, D],
        [60.0, D],
        [60.0, 20.0],
        [40.0, 20.0],
        [40.0, D],
        [0.0, D],
    ]));
    let side = |x: f64, offset: f64| EdgeFlange {
        start_offset: offset,
        end_offset: offset,
        ..spec(vec![edge(&b, [x, 40.0, T])], length)
    };
    let one = edge_flange(2, &side(40.0, 5.0), &Cx::of(&b), &Cancel::new()).expect("one flange");
    let other = EdgeFlange {
        edges: vec![edge(&one, [60.0, 40.0, T])],
        ..side(60.0, 8.0)
    };
    edge_flange(3, &other, &Cx::of(&one), &Cancel::new()).expect("the other")
}

#[test]
fn a_flat_that_overlaps_itself_is_said() {
    // each reaches 35 + 5.97 + (15 - 5) = 50.97 from its side: past the middle of the slot
    let over = slotted(15.0);
    let c = checks(&over, &USUAL);
    let found = of(&c, FindingKind::Overlap);
    assert_eq!(found.len(), 1, "one place: {:?}", c.findings);
    says(found[0], "overlaps itself");
    assert!(!found[0].faces.is_empty(), "the walls to light");
    assert!(found[0].line.is_some(), "where, in the flat");
    // its neighbour, which does not reach
    let apart = slotted(12.0);
    assert_eq!(of(&checks(&apart, &USUAL), FindingKind::Overlap).len(), 0);
    assert!(unfold(the(&apart), &|_| None, &Cancel::new()).is_ok());
}

/// Walls round an L plate's inside corner lie over one another flat, whichever else are
/// there: with three of them the outline still made one face, the overlap a hole in it. One place, whichever of the two walls' edges cross.
#[test]
fn walls_round_an_inside_corner_have_no_flat() {
    let b = plate_of(polygon(&[
        [0.0, 0.0],
        [W, 0.0],
        [W, 30.0],
        [50.0, 30.0],
        [50.0, D],
        [0.0, D],
    ]));
    let at = |x: f64, y: f64| edge(&b, [x, y, T]);
    let inside = vec![at(75.0, 30.0), at(50.0, 45.0)];
    let more = [inside.clone(), vec![at(25.0, D)]].concat();
    for edges in [inside, more] {
        let made = edge_flange(2, &spec(edges, 20.0), &Cx::of(&b), &Cancel::new()).expect("walls");
        match unfold(the(&made), &|_| None, &Cancel::new()) {
            Err(cad_features::Unfold::Refused { message, .. }) => {
                assert!(message.english().contains("overlaps itself"), "{message}")
            }
            other => panic!("no flat to cut: {:?}", other.map(|_| ())),
        }
        let c = checks(&made, &USUAL);
        let found = of(&c, FindingKind::Overlap);
        assert_eq!(found.len(), 1, "one place: {:?}", c.findings);
    }
}

#[test]
fn a_bend_past_its_table_is_said_and_one_inside_it_is_not() {
    let din = BendRule::Material {
        name: "Steel".into(),
        table: BendTable::din_6935(),
        from: None,
    };
    // r/t 1.5: inside DIN's range
    let c = checks_under(&an_l(40.0), &USUAL, Some(din.clone()));
    assert_eq!(of(&c, FindingKind::RadiusOffTable).len(), 0);
    // r/t 0.25: below it
    let b = plate_of(rect(0.0, 0.0, W, D));
    let far = edge(&b, [W / 2.0, D, T]);
    let tight = EdgeFlange {
        radius: Some(0.5),
        ..spec(vec![far.clone()], 40.0)
    };
    let sharp = edge_flange(2, &tight, &Cx::of(&b), &Cancel::new()).expect("a flange");
    let c = checks_under(&sharp, &USUAL, Some(din.clone()));
    let found = of(&c, FindingKind::RadiusOffTable);
    assert_eq!(found.len(), 1, "{:?}", c.findings);
    says(found[0], "r/t of 0.25 is below its table's 0.65");
    says(found[0], "0.278");
    // r/t 20: above DIN's rows, where the standard itself says K stays
    let open = EdgeFlange {
        radius: Some(40.0),
        ..spec(vec![far.clone()], 80.0)
    };
    let wide = edge_flange(2, &open, &Cx::of(&b), &Cancel::new()).expect("a flange");
    assert_eq!(
        of(
            &checks_under(&wide, &USUAL, Some(din)),
            FindingKind::RadiusOffTable
        )
        .len(),
        0
    );
    // a measured table stopping short of it is another matter
    let measured = BendRule::Material {
        name: "Press 2".into(),
        table: BendTable::new(vec![
            BendRow {
                thickness: 0.0,
                r_over_t: 1.0,
                k: 0.35,
            },
            BendRow {
                thickness: 0.0,
                r_over_t: 4.0,
                k: 0.45,
            },
        ])
        .unwrap(),
        from: None,
    };
    let found = checks_under(&wide, &USUAL, Some(measured));
    says(
        of(&found, FindingKind::RadiusOffTable)[0],
        "above its table's 4.00",
    );
    // and an old K table too
    let old = BendRule::Table(
        KTable::new(vec![
            KRow {
                r_over_t: 2.0,
                k: 0.4,
            },
            KRow {
                r_over_t: 3.0,
                k: 0.45,
            },
        ])
        .unwrap(),
    );
    let found = checks_under(&sharp, &USUAL, Some(old));
    assert_eq!(of(&found, FindingKind::RadiusOffTable).len(), 1);
    // one K, one row, or a length typed have nothing to be past
    for rule in [
        BendRule::K(0.4),
        BendRule::Allowance(3.0),
        BendRule::Material {
            name: "FAA".into(),
            table: BendTable::faa_aircraft(),
            from: None,
        },
    ] {
        let c = checks_under(&sharp, &USUAL, Some(rule));
        assert_eq!(of(&c, FindingKind::RadiusOffTable).len(), 0);
    }
}

/// A flange stopping short of an edge's ends takes only what it should: the cutter that
/// makes its reliefs once reached far enough to take the far side of a slot.
#[test]
fn a_flange_in_a_slot_leaves_the_slots_far_side_alone() {
    let b = plate_of(polygon(&[
        [0.0, 0.0],
        [W, 0.0],
        [W, D],
        [60.0, D],
        [60.0, 20.0],
        [40.0, 20.0],
        [40.0, D],
        [0.0, D],
    ]));
    let x = EdgeFlange {
        start_offset: 5.0,
        end_offset: 5.0,
        ..spec(vec![edge(&b, [40.0, 40.0, T])], 15.0)
    };
    let one = edge_flange(2, &x, &Cx::of(&b), &Cancel::new()).expect("a flange");
    // the slot's far side is one whole edge still
    let far = edge(&one, [60.0, 40.0, T]);
    assert!(matches!(far, Target { .. }));
}

#[test]
fn a_body_that_is_no_sheet_is_refused_not_read() {
    let b = block(10.0, 10.0, 10.0);
    assert!(sheet_checks(the(&b), &|_| None, &USUAL, &Cancel::new()).is_err());
}
