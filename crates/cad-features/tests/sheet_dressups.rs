//! Fillet and Chamfer on sheet metal: they take the corners cut
//! through the sheet, the short edges across it, as a laser cuts them, and refuse what
//! would round the sheet's face, with that reason. Held to closed forms: a round of
//! radius ρ at a square corner takes `ρ²(1 − π/4)` off the flat, a chamfer `a b / 2`.
//! A plate lies on XY from z = 0 to its thickness.

mod common;
use cad_core::sheet_metal::BendRule;
use cad_features::{
    BaseFlange, Bodies, Body, Chamfer, Cx, EdgeFlange, Fillet, FlangeFrom, FlangePosition, Flat,
    Profile, ReliefKind, SheetSide, Target, base_flange, chamfer, edge_flange, fillet, unfold,
};
use cad_model::{BuildError, ObjectId};
use cad_occt::{Cancel, Kind};
use common::*;
use std::f64::consts::PI;

const T: f64 = 2.0;
const R: f64 = 3.0;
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
            rule: BendRule::K(0.4),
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

fn the(b: &Bodies) -> &Body {
    b.iter().next().expect("a body")
}

fn flat(b: &Bodies) -> Flat {
    match unfold(the(b), &|_| None, &Cancel::new()) {
        Ok(f) => f,
        Err(e) => panic!("it should lie flat: {e}"),
    }
}

fn flat_area(b: &Bodies) -> f64 {
    flat(b).shape.shape.volume().expect("volume") / T
}

/// The short edge across the sheet at (x, y).
fn across(b: &Bodies, x: f64, y: f64) -> Target {
    target_at(b, 1, Kind::Edge, [x, y, T / 2.0])
}

fn rounded(b: &Bodies, base: u64, edges: Vec<Target>, radius: f64) -> Result<Bodies, BuildError> {
    fillet(
        9,
        &Fillet {
            base: ObjectId(base),
            bases: vec![],
            edges,
            radius,
            radii: vec![],
        },
        &Cx::of(b),
        &Cancel::new(),
    )
    .map(|(b, _)| b)
}

fn sane(b: &Bodies) {
    assert_eq!(solids(b), 1);
    assert!(valid(b));
    assert!(the(b).sheet.is_some(), "still sheet metal");
}

fn close_to(what: &str, got: f64, want: f64) {
    assert!((got - want).abs() < 1e-5, "{what}: got {got}, want {want}");
}

#[test]
fn a_fillet_rounds_a_plates_corners_as_a_laser_cuts_them() {
    let b = plate_of(rect(0.0, 0.0, W, D));
    let was = flat_area(&b);
    let corners = vec![
        across(&b, 0.0, 0.0),
        across(&b, W, 0.0),
        across(&b, W, D),
        across(&b, 0.0, D),
    ];
    let after = rounded(&b, 1, corners, 5.0).expect("it rounds");
    sane(&after);
    close_to(
        "what four rounds take",
        was - flat_area(&after),
        4.0 * 25.0 * (1.0 - PI / 4.0),
    );
    // its rounds stay arcs in the flat: four of them, each a quarter turn
    let f = flat(&after);
    let arcs = f
        .shape
        .topology
        .edges
        .iter()
        .filter(|e| e.curve == 1 && (e.length - 5.0 * PI / 2.0).abs() < 1e-6)
        .count();
    assert_eq!(arcs, 8, "a quarter circle each corner, top and bottom");
}

/// An inside corner too: a laser cuts that round as readily, which Break Corner does not.
#[test]
fn a_fillet_rounds_an_inside_corner_and_adds_what_it_fills() {
    // an L: 100 by 60 less a 40 by 30 corner
    let b = plate_of(polygon(&[
        [0.0, 0.0],
        [W, 0.0],
        [W, 30.0],
        [60.0, 30.0],
        [60.0, D],
        [0.0, D],
    ]));
    let was = flat_area(&b);
    let after = rounded(&b, 1, vec![across(&b, 60.0, 30.0)], 4.0).expect("it rounds");
    sane(&after);
    close_to(
        "what it fills",
        flat_area(&after) - was,
        16.0 * (1.0 - PI / 4.0),
    );
}

#[test]
fn a_chamfer_takes_a_corner_off_at_two_sizes() {
    let b = plate_of(rect(0.0, 0.0, W, D));
    let was = flat_area(&b);
    let after = chamfer(
        9,
        &Chamfer {
            base: ObjectId(1),
            bases: vec![],
            edges: vec![across(&b, W, D)],
            size: 6.0,
            second: Some(3.0),
            angle: false,
        },
        &Cx::of(&b),
        &Cancel::new(),
    )
    .map(|(b, _)| b)
    .expect("it chamfers");
    sane(&after);
    close_to("what it takes", was - flat_area(&after), 6.0 * 3.0 / 2.0);
}

/// A wall's top corner, across the sheet as a wall stands: its own normal, not the base's.
#[test]
fn a_fillet_rounds_a_walls_top_corner() {
    let b = plate_of(rect(0.0, 0.0, W, D));
    let far = target_at(&b, 1, Kind::Edge, [W / 2.0, D, T]);
    let l = edge_flange(
        2,
        &EdgeFlange {
            base: ObjectId(1),
            edges: vec![far],
            length: 25.0,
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
        },
        &Cx::of(&b),
        &Cancel::new(),
    )
    .expect("a wall");
    let was = flat_area(&l);
    // its top corner at x = W, across the wall in y
    let corner = target_at(&l, 1, Kind::Edge, [W, D - T / 2.0, 25.0]);
    let after = rounded(&l, 2, vec![corner], 5.0).expect("it rounds");
    sane(&after);
    close_to(
        "what it takes",
        was - flat_area(&after),
        25.0 * (1.0 - PI / 4.0),
    );
}

/// Along the sheet's face is no corner a laser cuts: it is refused, saying so, not that it
/// would change the thickness.
#[test]
fn a_fillet_along_the_sheets_face_says_why_not() {
    let b = plate_of(rect(0.0, 0.0, W, D));
    let top = target_at(&b, 1, Kind::Edge, [W / 2.0, D, T]);
    let e = rounded(&b, 1, vec![top], 1.0).expect_err("refused");
    assert!(
        e.message.contains("short edges across the sheet"),
        "{}",
        e.message
    );
    assert!(!e.message.contains("thickness"), "{}", e.message);
}

#[test]
fn a_fillet_whose_radius_changes_says_why_not() {
    let b = plate_of(rect(0.0, 0.0, W, D));
    let e = fillet(
        9,
        &Fillet {
            base: ObjectId(1),
            bases: vec![],
            edges: vec![across(&b, W, D)],
            radius: 4.0,
            radii: vec![[2.0, 6.0]],
        },
        &Cx::of(&b),
        &Cancel::new(),
    )
    .map(|(b, _)| b)
    .expect_err("refused");
    assert!(
        e.message.contains("the same radius along its whole length"),
        "{}",
        e.message
    );
}
