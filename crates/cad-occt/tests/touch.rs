//! Whether two shapes come within a tolerance (`Shape::within`,
//! `cpp/ops.cpp`'s `shapes_touch`) against the least distance
//! OCCT measures between them (`Shape::distance_to`): the same answer for
//! every pair, on generated shapes. `within` measures each pair of their
//! elements only as far as the tolerance and stops at the first within it,
//! where the least distance measured every pair near enough to beat the
//! nearest found so far: a pattern's copies beside bodies they do not touch
//! were slow to say so.

use cad_occt::sweeps::{LoftOptions, loft};
use cad_occt::{Cancel, Curve3, Shape, make_faces, prism, sketch_wires, solids::moved};

fn line(a: [f64; 2], b: [f64; 2]) -> Curve3 {
    Curve3 {
        kind: 0,
        start: [a[0], a[1], 0.0],
        end: [b[0], b[1], 0.0],
        ..Default::default()
    }
}

fn circle(z: f64, r: f64) -> Curve3 {
    Curve3 {
        kind: 1,
        centre: [0.0, 0.0, z],
        normal: [0.0, 0.0, 1.0],
        x_axis: [1.0, 0.0, 0.0],
        radius: r,
        ..Default::default()
    }
}

/// A block `w` x `h` x `d` with its corner at the origin.
fn block(w: f64, h: f64, d: f64) -> Shape {
    let (wires, _) = sketch_wires(&[
        line([0.0, 0.0], [w, 0.0]),
        line([w, 0.0], [w, h]),
        line([w, h], [0.0, h]),
        line([0.0, h], [0.0, 0.0]),
    ])
    .unwrap();
    let faces = make_faces(&wires).unwrap();
    prism(&faces.shape, [0.0, 0.0, d], &Cancel::new())
        .unwrap()
        .shape
}

/// A freeform bulb about Z: lofted smooth through circles of radius 10, 14
/// and 9 at heights 0, 10 and 20, its side a B-spline surface.
fn bulb() -> Shape {
    let sections: Vec<Shape> = [(0.0, 10.0), (10.0, 14.0), (20.0, 9.0)]
        .into_iter()
        .map(|(z, r)| sketch_wires(&[circle(z, r)]).unwrap().0)
        .collect();
    let refs: Vec<&Shape> = sections.iter().collect();
    loft(&refs, &[], LoftOptions::default(), None, &Cancel::new())
        .unwrap()
        .shape
}

fn shifted(s: &Shape, by: [f64; 3]) -> Shape {
    moved(
        s,
        [
            1.0, 0.0, 0.0, by[0], 0.0, 1.0, 0.0, by[1], 0.0, 0.0, 1.0, by[2],
        ],
    )
    .unwrap()
}

/// `within` answers as the least distance does, at a tolerance under,
/// about and over the gaps the cases are made with.
fn alike(name: &str, a: &Shape, b: &Shape) -> bool {
    let d = a.distance_to(b).unwrap();
    let mut any = false;
    for tol in [1e-7, 1e-6, 1e-5, 1e-3, 0.1, 1.0] {
        let within = a.within(b, tol).unwrap();
        assert_eq!(
            within,
            d < tol,
            "{name}: within {tol} says {within}, the least distance is {d}"
        );
        any |= within;
    }
    any
}

#[test]
fn blocks_apart_by_every_gap_and_touching_every_way_answer_as_the_distance() {
    let a = block(10.0, 10.0, 10.0);
    let small = block(2.0, 2.0, 2.0);
    // face to face, apart by gaps either side of each tolerance
    for gap in [0.0, 5e-7, 2e-6, 5e-6, 5e-4, 0.05, 0.5, 2.0] {
        alike(
            &format!("face to face {gap}"),
            &a,
            &shifted(&small, [10.0 + gap, 4.0, 4.0]),
        );
    }
    // an edge on a face, an edge along an edge, a corner on a corner
    let (c, h) = (std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::SQRT_2);
    let on_edge = moved(
        &small,
        [c, -c, 0.0, 10.0 + h, c, c, 0.0, 3.0, 0.0, 0.0, 1.0, 4.0],
    )
    .unwrap();
    alike("an edge on a face", &a, &on_edge);
    let along = moved(
        &small,
        [
            0.0, -1.0, 0.0, 12.0, 1.0, 0.0, 0.0, 3.0, 0.0, 0.0, 1.0, 10.0,
        ],
    )
    .unwrap();
    alike("an edge along an edge", &a, &along);
    alike(
        "corner on a corner",
        &a,
        &shifted(&small, [10.0, 10.0, 10.0]),
    );
    // one inside the other, no boundary near: within, as the distance says
    assert!(alike("inside", &a, &shifted(&small, [4.0, 4.0, 4.0])));
}

#[test]
fn freeform_bodies_near_and_apart_answer_as_the_distance() {
    let b = bulb();
    let small = block(2.0, 2.0, 2.0);
    // a block against the bulb's widest section and a hair off it
    for gap in [-0.01, 0.0, 5e-7, 2e-6, 5e-4, 0.05, 0.5] {
        alike(
            &format!("block by the bulb {gap}"),
            &b,
            &shifted(&small, [14.0 + gap, -1.0, 9.0]),
        );
    }
    // two bulbs side by side: overlapping, about touching, apart
    for gap in [-1.0, -1e-3, 0.0, 1e-6, 1e-3, 0.3, 3.0] {
        alike(
            &format!("bulbs {gap}"),
            &b,
            &shifted(&b, [28.0 + gap, 0.0, 0.0]),
        );
    }
    // a block in the bulb's waist, under its overhang: near it everywhere
    // in its box, touching nothing
    alike(
        "block under the overhang",
        &b,
        &shifted(&small, [12.0, -1.0, 17.0]),
    );
}
