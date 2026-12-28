//! A fillet or chamfer leaves the body it is given as it found it. OCCT's fillet builder writes the tolerances it needs
//! into the vertices and edges of the shape it is built on, whether it builds
//! or not, and a body shares those with the feature before it: a round tried,
//! refused or undone left that body looser than it was, and it built
//! differently after. The case is the wedge of `fillet-fading-crease.json`
//! (a crease fading to tangent), whose top vertex OCCT alone loosened from
//! 1e-7 to 1.3e-3 mm at a 3 mm round. Every vertex's, edge's and face's
//! tolerance of the body given is held to what it was, whatever the call
//! came to.
//!
//! One test in its own file: it sets `CAD_BLEND`, which every fillet in
//! the process reads.

use cad_occt::sweeps::{LoftOptions, loft};
use cad_occt::{Cancel, Curve3, Kind, Shape, chamfer, fillet_radii, sketch_wires};

type V3 = [f64; 3];

fn outline(points: &[[f64; 2]], z: f64) -> Shape {
    let curves: Vec<Curve3> = (0..points.len())
        .map(|i| {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            Curve3 {
                kind: 0,
                start: [a[0], a[1], z],
                end: [b[0], b[1], z],
                ..Default::default()
            }
        })
        .collect();
    sketch_wires(&curves).expect("an outline").0
}

/// A loft from a 40 by 30 outline with a 21.8 degree corner on its front to
/// the same outline 30 mm up with that corner straight: the crease between
/// the two front faces fades from 21.8 degrees to tangent at the top.
fn wedge() -> Shape {
    let low = outline(
        &[
            [0.0, 0.0],
            [20.0, 0.0],
            [40.0, 8.0],
            [40.0, 30.0],
            [0.0, 30.0],
        ],
        0.0,
    );
    let high = outline(
        &[
            [0.0, 0.0],
            [20.0, 0.0],
            [40.0, 0.0],
            [40.0, 30.0],
            [0.0, 30.0],
        ],
        30.0,
    );
    loft(
        &[&low, &high],
        &[],
        LoftOptions::default(),
        None,
        &Cancel::new(),
    )
    .expect("the wedge")
    .shape
}

fn near(a: V3, b: V3) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-6)
}

/// The crease: the edge up from (20, 0, 0) to (20, 0, 30).
fn crease(body: &Shape) -> u32 {
    let t = body.describe().expect("topology");
    let at = t
        .edges
        .iter()
        .position(|e| {
            let (a, b) = ([20.0, 0.0, 0.0], [20.0, 0.0, 30.0]);
            (near(e.start, a) && near(e.end, b)) || (near(e.start, b) && near(e.end, a))
        })
        .expect("the crease");
    at as u32 + 1
}

fn tolerances(body: &Shape) -> Vec<Vec<f64>> {
    Kind::ALL.iter().map(|k| body.tolerances(*k)).collect()
}

#[test]
fn a_fillet_or_chamfer_leaves_the_body_it_is_given_as_it_found_it() {
    let body = wedge();
    assert!(body.is_valid().expect("checked"), "the wedge is valid");
    let edge = crease(&body);
    let before = tolerances(&body);
    let cancel = Cancel::new();
    // the order the app's own blend is tried in, then OCCT's fillet alone,
    // which is the one that wrote into the body
    for blend in [None, Some("off")] {
        if let Some(said) = blend {
            // SAFETY: the only test in this binary, so nothing else reads the
            // environment while it is set
            unsafe { std::env::set_var("CAD_BLEND", said) };
        }
        for radius in [1.0, 3.0] {
            let came = fillet_radii(&body, &[edge], &[radius], &[radius], &cancel);
            assert_eq!(
                tolerances(&body),
                before,
                "a {radius} mm round (CAD_BLEND {blend:?}, {}) changed the body's tolerances",
                if came.is_ok() { "built" } else { "refused" }
            );
        }
    }
    for size in [1.0, 3.0] {
        let came = chamfer(&body, &[edge], &[0], &[size], &[size], false, &cancel);
        assert_eq!(
            tolerances(&body),
            before,
            "a {size} mm chamfer ({}) changed the body's tolerances",
            if came.is_ok() { "built" } else { "refused" }
        );
    }
}
