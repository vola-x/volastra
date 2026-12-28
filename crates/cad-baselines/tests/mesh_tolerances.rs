//! The tolerance, at the ends of its range (`tol_*`): the angle a mesh is made
//! with is `min(0.1, 5d + 0.005)`, rounded once (a fused multiply-add) where two
//! roundings would move the nodes of a cylinder's patch at about a third of the
//! tolerances below 0.019; the tolerance may be a thousand times the shape or a
//! micron on a small round, and OCCT refuses what is under 1e-7.

use cad_baselines::mesh_checks::*;
use cad_occt::{
    Cancel, Curve3, OcctError, Shape, Tessellation, freecad_angular, make_faces, prism,
    sketch_wires, tessellate,
};

/// The angle two roundings give.
fn two_roundings(d: f64) -> f64 {
    (d * 5.0 + 0.005).min(0.1)
}

fn mesh_with(shape: &Shape, d: f64, angle: f64) -> Result<Tessellation, OcctError> {
    tessellate(shape, d, angle, true, &Cancel::new())
}

/// A box.
fn block(w: f64, h: f64, d: f64) -> Shape {
    let c = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
    let line = |a: [f64; 2], b: [f64; 2]| Curve3 {
        kind: 0,
        start: [a[0], a[1], 0.0],
        end: [b[0], b[1], 0.0],
        ..Default::default()
    };
    let curves: Vec<Curve3> = (0..4).map(|i| line(c[i], c[(i + 1) % 4])).collect();
    let (wires, _) = sketch_wires(&curves).unwrap();
    let faces = make_faces(&wires).unwrap();
    prism(&faces.shape, [0.0, 0.0, d], &Cancel::new())
        .unwrap()
        .shape
}

#[test]
fn the_tolerances_at_the_ends_of_the_range_mesh() {
    let problems = check_family("tol", &Checks::default());
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// Twenty tolerances where the angle's last bit is not the same with one rounding
/// and with two, and a cylinder's nodes show it at most of them: an engine that
/// lost the fusing would move meshes that are kept.
#[test]
fn the_angles_last_bit_moves_a_cylinders_nodes() {
    let c = case("tol_knife_edges");
    let shape = c.shape();
    let mut told_apart = 0;
    for &d in &c.deflections {
        let (fused, plain) = (freecad_angular(d), two_roundings(d));
        assert_ne!(fused, plain, "{d}: the two arithmetics part here");
        let (a, b) = (mesh_with(&shape, d, fused), mesh_with(&shape, d, plain));
        told_apart += usize::from(a.unwrap() != b.unwrap());
    }
    assert!(
        told_apart * 2 >= c.deflections.len(),
        "only {told_apart} of {} tolerances tell the arithmetics apart",
        c.deflections.len()
    );
}

/// The angle is capped at a tenth of a radian and is more than 0.005 for any
/// tolerance above zero: the formula at its ends and either side of its knee.
#[test]
fn the_angle_is_a_tenth_at_most_and_five_thousandths_at_least() {
    for d in [
        1e-7,
        1e-6,
        1e-3,
        0.018999,
        0.019,
        0.019000001,
        0.05,
        1.0,
        1e9,
    ] {
        let a = freecad_angular(d);
        assert!((0.005..=0.1).contains(&a), "{d}: {a}");
    }
    assert_eq!(freecad_angular(1.0), 0.1);
    assert_eq!(freecad_angular(f64::INFINITY), 0.1);
    assert!(freecad_angular(1e-7) < 0.0050006);
    // monotone in the tolerance, whatever the rounding
    let mut last = 0.0;
    let mut d = 1e-7;
    while d < 1.0 {
        let a = freecad_angular(d);
        assert!(a >= last, "{d}: {a} after {last}");
        last = a;
        d *= 1.01;
    }
}

/// A box at tolerances from zero to the largest float: refused at zero, below it
/// and at a NaN; refused by OCCT under 1e-7 (the least float that is at least 1e-7
/// is taken, the one below it not); meshed at all others in the box's twelve
/// triangles.
#[test]
fn a_tolerance_too_small_or_no_number_is_refused_and_any_other_taken() {
    let b = block(10.0, 20.0, 30.0);
    let mesh = |d: f64| mesh_with(&b, d, freecad_angular(d));
    for d in [0.0, -0.0, -1.0, -1e-300, f64::NEG_INFINITY, f64::NAN] {
        let why = mesh(d).expect_err("refused").to_string();
        assert!(why.contains("tolerance must be positive"), "{d}: {why}");
    }
    let below = f64::from_bits(1e-7f64.to_bits() - 1);
    for d in [f64::from_bits(1), f64::MIN_POSITIVE, 1e-20, 1e-9, below] {
        let why = mesh(d).expect_err("refused by OCCT").to_string();
        assert!(why.contains("initParameters"), "{d}: {why}");
    }
    let above = f64::from_bits(1e-7f64.to_bits() + 1);
    for d in [1e-7, above, 1e-4, 0.05, 1.0, 1e3, 1e30, 1e300, f64::MAX] {
        let t = mesh(d).expect("meshed");
        assert_eq!((t.triangles(), t.face_corners.len()), (12, 6), "{d}");
    }
}

/// What a client sends that is no tolerance: the protocol answers in words and
/// the engine goes on.
#[test]
fn a_tolerance_that_is_no_number_is_refused_by_the_protocol_in_words() {
    use cad_engine::Engine;
    use serde_json::json;
    let mut e = Engine::default();
    let doc = e
        .handle("doc.new", json!({"label": "Limits", "part": true}))
        .unwrap()
        .0["id"]
        .clone();
    for bad in [json!(0.0), json!(-1.0), json!(-1e-300)] {
        let err = e
            .handle(
                "shape.tessellate",
                json!({"doc": doc, "object": "Part", "linear_deflection": bad, "angular_deflection": 5.7}),
            )
            .expect_err("refused");
        assert_eq!(
            err.message, "The mesh tolerance must be more than 0",
            "{bad}"
        );
    }
    // NaN and infinity are not JSON numbers (a client's serializer writes null
    // or fails), a string is not one: refused by the parameters, in words
    for bad in [
        json!(f64::NAN),
        json!(f64::INFINITY),
        json!("0.05"),
        json!([0.05]),
    ] {
        let r = e.handle(
            "shape.tessellate",
            json!({"doc": doc, "object": "Part", "linear_deflection": bad, "angular_deflection": 5.7}),
        );
        assert!(r.is_err(), "{bad}: {r:?}");
    }
    // and the engine still answers
    assert!(e.handle("doc.list", json!({})).is_ok());
}
