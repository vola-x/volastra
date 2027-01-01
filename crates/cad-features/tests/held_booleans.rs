//! Features held to the check every boolean and slice answers by
//! (`cad-occt/cpp/sound.cpp`): a Combine
//! that would lose a body is refused saying so, never answered without it;
//! a Cut and a Combine of a body sewn from faces a little apart (as a skin
//! sewn from surfaces is) build, though the first check refused them as
//! having lost part of a body.

use cad_features::{Bodies, Body, Combine, CombineOp, Cut, CutMode, Cx, Pick, combine, cut};
use cad_model::{BuildError, ObjectId};
use cad_occt::{Cancel, Shape, fills, make_faces, prism, sketch_wires, solids::moved};
use cad_topo::NamedShape;

/// A tube swept from the axis of a post of its own diameter, and the post:
/// OCCT's add of the two lost the tube, and its checker passed it.
const TUBE_ON_POST: &str = include_str!("../../cad-occt/tests/fixtures/tube-on-post.brep");

fn body(id: u64, shape: Shape) -> Body {
    Body {
        id: ObjectId(id),
        changed_by: ObjectId(id),
        shape: NamedShape::roots(id, shape).unwrap(),
        sheet: None,
        from: None,
    }
}

fn pick(id: u64) -> Pick {
    Pick::Body { body: ObjectId(id) }
}

fn volume(b: &Bodies) -> f64 {
    b.0.iter().map(|b| b.shape.volume().unwrap()).sum()
}

fn line(a: [f64; 2], b: [f64; 2]) -> cad_occt::Curve3 {
    cad_occt::Curve3 {
        kind: 0,
        start: [a[0], a[1], 0.0],
        end: [b[0], b[1], 0.0],
        ..Default::default()
    }
}

/// A block `w` x `h` x `d`, its corner at `at`.
fn block(at: [f64; 3], w: f64, h: f64, d: f64) -> Shape {
    let (wires, _) = sketch_wires(&[
        line([0.0, 0.0], [w, 0.0]),
        line([w, 0.0], [w, h]),
        line([w, h], [0.0, h]),
        line([0.0, h], [0.0, 0.0]),
    ])
    .unwrap();
    let faces = make_faces(&wires).unwrap();
    let b = prism(&faces.shape, [0.0, 0.0, d], &Cancel::new())
        .unwrap()
        .shape;
    moved(
        &b,
        [
            1.0, 0.0, 0.0, at[0], 0.0, 1.0, 0.0, at[1], 0.0, 0.0, 1.0, at[2],
        ],
    )
    .unwrap()
}

/// A cube `l` on a side about the origin, sewn from six square faces each
/// `gap` short of its edges, the sewing's tolerance closing the gaps.
fn sewn_cube(l: f64, gap: f64) -> Shape {
    let h = l / 2.0;
    let faces: Vec<Shape> = [
        ([h, 0.0, 0.0], [1.0, 0.0, 0.0]),
        ([-h, 0.0, 0.0], [-1.0, 0.0, 0.0]),
        ([0.0, h, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, -h, 0.0], [0.0, -1.0, 0.0]),
        ([0.0, 0.0, h], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, -h], [0.0, 0.0, -1.0]),
    ]
    .into_iter()
    .map(|(o, n)| Shape::plane_face(o, n, h - gap).unwrap())
    .collect();
    let refs: Vec<&Shape> = faces.iter().collect();
    let shell = fills::sew(&refs, 4.0 * gap, &Cancel::new()).unwrap().shape;
    fills::closed_solids(&shell).unwrap().shape
}

fn combined(
    before: &Bodies,
    op: CombineOp,
    main: u64,
    others: &[u64],
) -> Result<Bodies, BuildError> {
    let c = Combine {
        bases: vec![],
        operation: op,
        main: pick(main),
        bodies: others.iter().map(|b| pick(*b)).collect(),
    };
    combine(9, &c, &Cx::of(before), &|_| false, &Cancel::new()).map(|x| x.0)
}

/// The tube and the post added: every way OCCT is tried comes out with part
/// of a body gone on a Mac, so it is refused, in words that say what to change.
/// On Windows one way holds, and its answer is the whole of both. Never
/// answered with the tube gone.
#[test]
fn a_combine_that_would_lose_a_body_is_refused_saying_so() {
    let p = Shape::from_brep_text(TUBE_ON_POST)
        .unwrap()
        .children()
        .unwrap();
    let before = Bodies(vec![body(2, p[1].clone()), body(3, p[0].clone())]);
    match combined(&before, CombineOp::Add, 2, &[3]) {
        Err(e) => assert!(
            e.message.contains("Part of a body was lost")
                && e.message.contains("Move or resize one"),
            "{}",
            e.message
        ),
        Ok(made) => {
            // the two less their common part, as 20,000 points in and out of
            // them say too
            let made = volume(&made);
            assert!((made - 644_852.8).abs() < 1.0, "answered, {made} mm3");
        }
    }
}

/// A sewn body cut in two across a slant: two bodies that make it up.
#[test]
fn a_cut_of_a_sewn_body_builds_its_pieces() {
    for gap in [0.002, 0.05] {
        let before = Bodies(vec![body(2, sewn_cube(1000.0, gap))]);
        let c = Cut {
            bases: vec![],
            mode: CutMode::Standard,
            tool: Some(Pick::Plane {
                origin: [123.0, 0.0, 0.0],
                normal: [1.0, 0.2, 0.1],
            }),
            bodies: vec![ObjectId(2)],
            delete: vec![],
            deleted: vec![],
            along: None,
        };
        let (after, _) = cut(9, &c, &Cx::of(&before), &Cancel::new())
            .unwrap_or_else(|e| panic!("gap {gap}: {}", e.message));
        assert_eq!(after.0.len(), 2, "gap {gap}");
        assert!((volume(&after) - volume(&before)).abs() < 1e-4 * volume(&before));
    }
}

/// A block taken off a sewn body's corner, and the two added.
#[test]
fn a_combine_across_a_sewn_bodys_corner_builds() {
    let before = Bodies(vec![
        body(2, sewn_cube(1000.0, 0.01)),
        body(3, block([350.0, 350.0, 350.0], 300.0, 300.0, 300.0)),
    ]);
    let shared = 150f64.powi(3);
    for (op, want) in [
        (CombineOp::Subtract, 1e9 - shared),
        (CombineOp::Add, 1e9 + 2.7e7 - shared),
        (CombineOp::Common, shared),
    ] {
        let made =
            combined(&before, op, 2, &[3]).unwrap_or_else(|e| panic!("{op:?}: {}", e.message));
        let v = volume(&made);
        assert!((v - want).abs() < 1e-4 * want, "{op:?}: {v}, not {want}");
    }
}
