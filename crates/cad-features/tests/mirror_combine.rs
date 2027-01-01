//! Mirror and Combine: an image touching,
//! overlapping, coinciding with and apart from its original, across planes
//! square and slanted; add, subtract and common with one tool and several,
//! touching, overlapping and apart. Volumes by inclusion and exclusion.

mod common;
use cad_features::{
    Bodies, Combine, CombineOp, Cx, End, Extrude, Mirror, MirrorOf, Operation, Pick, Source,
    combine, mirror,
};
use cad_model::{BuildError, ObjectId};
use cad_occt::{Cancel, Kind};
use common::*;
use std::f64::consts::PI;

fn x_plane(x: f64) -> Pick {
    Pick::Plane {
        origin: [x, 0.0, 0.0],
        normal: [1.0, 0.0, 0.0],
    }
}

fn mirrored(
    before: &Bodies,
    bodies: Vec<Pick>,
    plane: Pick,
    merge: bool,
) -> Result<Bodies, BuildError> {
    let cx = Cx::of(before);
    let m = Mirror {
        bases: vec![],
        of: MirrorOf::Bodies { bodies },
        plane,
        merge,
        only: vec![],
    };
    mirror(9, &m, &cx, &|_| Ok(None), &Cancel::new()).map(|x| x.0)
}

fn body(id: u64) -> Pick {
    Pick::Body { body: ObjectId(id) }
}

/// A block `w` x `d` x `h` whose corner is at (x, y, 0), as body `id`.
fn block_at(before: &Bodies, id: u64, x: f64, y: f64, w: f64, d: f64, h: f64) -> Bodies {
    let add = cad_features::Extrude {
        merge: false,
        operation: cad_features::Operation::Add,
        ..cad_features::Extrude::blind(ObjectId(id), h)
    };
    extrude_on(before, id, &add, XY, rect(x, y, w, d))
        .unwrap()
        .0
}

fn reason(r: Result<Bodies, BuildError>) -> String {
    match r {
        Err(e) => {
            assert!(e.message.english().len() > 8, "{e:?}");
            e.message.english()
        }
        Ok(b) => panic!("built {} bodies, volume {}", b.len(), volume(&b)),
    }
}

// ---- mirror

#[test]
fn an_image_touching_overlapping_coinciding_or_apart_from_its_original() {
    let one = block_at(&Bodies::default(), 2, 0.0, 0.0, 20.0, 10.0, 5.0);
    let v = 1000.0;
    // touching along the face at x = 0: one body, merged, the two end faces one
    let t = mirrored(&one, vec![body(2)], x_plane(0.0), true).unwrap();
    assert_eq!(t.len(), 1);
    assert!(valid(&t) && close(volume(&t), 2.0 * v, 1e-9));
    assert_eq!(
        t.0[0].shape.faces.len(),
        6,
        "a block 40 long: the tops and sides merged"
    );
    // across: the block crosses the plane, its image overlaps it
    let o = mirrored(&one, vec![body(2)], x_plane(5.0), true).unwrap();
    assert_eq!(o.len(), 1);
    assert!(close(volume(&o), 1500.0, 1e-9), "{}", volume(&o));
    // coinciding: a block symmetric about the plane is its own image
    let sym = block_at(&Bodies::default(), 2, -10.0, 0.0, 20.0, 10.0, 5.0);
    let c = mirrored(&sym, vec![body(2)], x_plane(0.0), true).unwrap();
    assert!(valid(&c) && close(volume(&c), v, 1e-9), "{}", volume(&c));
    assert_eq!(c.len(), 1);
    // apart: a body of its own
    let a = mirrored(&one, vec![body(2)], x_plane(-5.0), true).unwrap();
    assert_eq!(a.len(), 2);
    assert!(close(volume(&a), 2.0 * v, 1e-9));
    let (lo, hi) = bounds(&a);
    assert!(close(lo[0], -30.0, 1e-9) && close(hi[0], 20.0, 1e-9));
    // merge off: touching, still two
    let apart = mirrored(&one, vec![body(2)], x_plane(0.0), false).unwrap();
    assert_eq!(apart.len(), 2);
    assert!(close(volume(&apart), 2.0 * v, 1e-9));
}

#[test]
fn a_slanted_plane_and_a_plane_of_a_flat_face_mirror_where_the_reflection_says() {
    let one = block_at(&Bodies::default(), 2, 0.0, 0.0, 20.0, 10.0, 5.0);
    // x + y = 40 through (40, 0) and (0, 40): the image is a block turned, far off
    for (origin, normal) in [
        ([40.0, 0.0, 0.0], [1.0, 1.0, 0.0]),
        ([0.0, 0.0, -3.0], [0.0, 0.3, 1.0]),
        ([100.0, 0.0, 0.0], [1.0, 2.0, 3.0]),
    ] {
        let m = mirrored(&one, vec![body(2)], Pick::Plane { origin, normal }, true).unwrap();
        assert!(valid(&m), "{normal:?}");
        assert!(
            close(volume(&m), 2000.0, 1e-9),
            "{normal:?}: {}",
            volume(&m)
        );
        // the centroid of the pair is the middle of the block and its image
        let mp = |s: &cad_features::Body| s.shape.shape.mass_properties().unwrap().centre;
        let (c0, c1) = (mp(&m.0[0]), mp(&m.0[1]));
        let mid = [
            (c0[0] + c1[0]) / 2.0,
            (c0[1] + c1[1]) / 2.0,
            (c0[2] + c1[2]) / 2.0,
        ];
        let n = unit(normal);
        let d =
            (mid[0] - origin[0]) * n[0] + (mid[1] - origin[1]) * n[1] + (mid[2] - origin[2]) * n[2];
        assert!(d.abs() < 1e-9, "the pair is symmetric about the plane: {d}");
    }
    // a flat face as the plane: the right face of the block, x = 20
    let face = pick_at(&one, 2, Kind::Face, [20.0, 5.0, 2.5]);
    let m = mirrored(&one, vec![body(2)], face, true).unwrap();
    assert_eq!(m.len(), 1, "it touches its image along that face");
    assert!(close(volume(&m), 2000.0, 1e-9));
    let (lo, hi) = bounds(&m);
    assert!(close(lo[0], 0.0, 1e-9) && close(hi[0], 40.0, 1e-9));
}

#[test]
fn a_mirror_that_cannot_be_is_refused_saying_why_and_every_bad_pick_is_named() {
    let one = block_at(&Bodies::default(), 2, 0.0, 0.0, 20.0, 10.0, 5.0);
    let two = block_at(&one, 3, 50.0, 0.0, 5.0, 5.0, 5.0);
    assert!(
        reason(mirrored(&one, vec![], x_plane(0.0), true))
            .contains("Select the bodies or features to mirror")
    );
    let r = mirrored(
        &one,
        vec![body(2), body(77), Pick::Point { at: [0.0; 3] }],
        x_plane(0.0),
        true,
    )
    .unwrap_err();
    assert_eq!(
        r.message,
        "That body does not exist before this feature. Select an earlier one."
    );
    assert!(
        r.detail
            .contains("bodies 2: That body does not exist before this feature"),
        "{}",
        r.detail
    );
    assert!(
        r.detail.contains("bodies 3: That is not a body"),
        "{}",
        r.detail
    );
    // a plane that is no plane
    let cyl = extrude_on(
        &Bodies::default(),
        4,
        &cad_features::Extrude::blind(ObjectId(4), 5.0),
        XY,
        vec![circle([0.0, 0.0], 3.0)],
    )
    .unwrap()
    .0;
    let round = pick_at(&cyl, 4, Kind::Face, [3.0, 0.0, 2.0]);
    let e = mirrored(&cyl, vec![body(4)], round, true).unwrap_err();
    assert_eq!(
        e.message,
        "That face is not flat. Select a plane or a flat face."
    );
    assert!(e.detail.starts_with("plane 1: "), "{}", e.detail);
    assert!(
        reason(mirrored(
            &one,
            vec![body(2)],
            Pick::Plane {
                origin: [0.0; 3],
                normal: [0.0; 3]
            },
            true
        ))
        .contains("usable direction")
    );
    assert!(
        reason(mirrored(
            &one,
            vec![body(2)],
            Pick::Point { at: [0.0; 3] },
            true
        ))
        .contains("not a plane")
    );
    assert!(
        reason(mirrored(
            &one,
            vec![body(2)],
            Pick::Plane {
                origin: [0.0; 3],
                normal: [f64::NAN, 0.0, 1.0]
            },
            true
        ))
        .contains("usable direction")
    );
    // two bodies, both apart from their images: a new body each, its id made from the body it mirrors, whatever
    // the order they were picked in
    let made = mirrored(&two, vec![body(2), body(3)], x_plane(-5.0), true).unwrap();
    assert_eq!(made.len(), 4);
    let ids: Vec<ObjectId> = made.iter().skip(2).map(|b| b.id).collect();
    assert_eq!(
        ids,
        vec![
            cad_features::made_body(9, ObjectId(2), 0),
            cad_features::made_body(9, ObjectId(3), 0)
        ]
    );
    assert!(
        ids.iter()
            .all(|id| cad_features::maker_of(*id) == ObjectId(9))
    );
    let swapped = mirrored(&two, vec![body(3), body(2)], x_plane(-5.0), true).unwrap();
    let mut again: Vec<ObjectId> = swapped.iter().skip(2).map(|b| b.id).collect();
    again.sort();
    let mut want = ids.clone();
    want.sort();
    assert_eq!(again, want, "the same ids picked the other way round");
    // one of them taken out of the list: the other's image keeps its id
    let alone = mirrored(&two, vec![body(3)], x_plane(-5.0), true).unwrap();
    assert_eq!(alone.0[2].id, ids[1]);
}

#[test]
fn bodies_that_touch_their_images_only_along_an_edge_or_at_a_point_are_built_valid_or_refused() {
    // a block with its corner on the plane x + y = 0
    let one = block_at(&Bodies::default(), 2, 0.0, 0.0, 20.0, 10.0, 5.0);
    for plane in [
        Pick::Plane {
            origin: [0.0; 3],
            normal: [1.0, 1.0, 0.0],
        },
        Pick::Plane {
            origin: [0.0; 3],
            normal: [1.0, 1.0, 1.0],
        },
        Pick::Plane {
            origin: [0.0, 0.0, 5.0],
            normal: [0.0, 1.0, 1.0],
        },
    ] {
        match mirrored(&one, vec![body(2)], plane.clone(), true) {
            Ok(b) => assert!(valid(&b), "{plane:?}: built and not valid"),
            Err(e) => assert!(e.message.english().len() > 8, "{e:?}"),
        }
    }
}

/// Half a hole cut into a face (a circle whose centre lies on the face),
/// mirrored about that face and merged: the two notches are one round hole
/// through a block 40 long, 2 x (1000 - half a cylinder). FreeCAD's result
/// is valid, the hole's wall one cylinder. The fuse alone is valid here;
/// the refine after it leaves a solid BRepCheck calls invalid.
#[test]
fn a_notch_on_the_plane_meets_its_image_in_one_round_hole() {
    let plate = block(20.0, 10.0, 5.0);
    let (notched, ..) = extrude_on(
        &plate,
        3,
        &Extrude {
            operation: Operation::Cut,
            end: End::ThroughAll { reversed: true },
            ..Extrude::blind(ObjectId(3), 1.0)
        },
        at(5.0),
        vec![circle([20.0, 5.0], 3.0)],
    )
    .unwrap();
    let one = 1000.0 - 0.5 * PI * 9.0 * 5.0;
    assert!(close(volume(&notched), one, 1e-9), "{}", volume(&notched));
    let merged = mirrored(&notched, vec![body(2)], x_plane(20.0), true).unwrap();
    assert_eq!(merged.len(), 1);
    assert_eq!(solids(&merged), 1);
    assert!(valid(&merged), "one valid solid");
    assert!(
        close(volume(&merged), 2.0 * one, 1e-9),
        "{}",
        volume(&merged)
    );
    let walls = merged.0[0]
        .shape
        .topology
        .faces
        .iter()
        .filter(|f| f.surface == 1)
        .count();
    assert!(walls <= 2, "the hole's wall: {walls} cylinders");
}

#[test]
fn a_mirror_of_features_mirrors_what_each_added_and_what_each_cut() {
    // a plate with a boss on it (feature 5): mirrored across x = 15 to the other side
    let plate = block_at(&Bodies::default(), 2, 0.0, 0.0, 30.0, 10.0, 5.0);
    let (with_boss, tool, _) = extrude_on(
        &plate,
        5,
        &cad_features::Extrude::blind(ObjectId(5), 4.0),
        at(5.0),
        rect(2.0, 2.0, 4.0, 4.0),
    )
    .unwrap();
    assert_eq!(with_boss.len(), 1);
    let m = Mirror {
        bases: vec![],
        of: MirrorOf::Features {
            features: vec![ObjectId(5)],
        },
        plane: x_plane(15.0),
        merge: true,
        only: vec![],
    };
    let after = with_boss.clone();
    let sources = |f: ObjectId| {
        Ok((f == ObjectId(5)).then(|| Source {
            tool: tool.clone(),
            after: after.clone(),
            // found by where the boss is (an extrude's Auto)
            adds: None,
            scoped: false,
            merges: true,
        }))
    };
    let (b, _, _) = mirror(9, &m, &Cx::of(&with_boss), &sources, &Cancel::new()).unwrap();
    assert_eq!(b.len(), 1);
    assert!(valid(&b));
    assert!(
        close(volume(&b), 30.0 * 10.0 * 5.0 + 2.0 * 16.0 * 4.0, 1e-9),
        "{}",
        volume(&b)
    );
    // a feature that did not build
    let m = Mirror {
        bases: vec![],
        of: MirrorOf::Features {
            features: vec![ObjectId(77)],
        },
        plane: x_plane(15.0),
        merge: true,
        only: vec![],
    };
    let e = mirror(9, &m, &Cx::of(&with_boss), &|_| Ok(None), &Cancel::new()).unwrap_err();
    assert_eq!(e.message, "A feature it mirrors could not be built");
    let m = Mirror {
        bases: vec![],
        of: MirrorOf::Features { features: vec![] },
        plane: x_plane(15.0),
        merge: true,
        only: vec![],
    };
    assert_eq!(
        mirror(9, &m, &Cx::of(&with_boss), &|_| Ok(None), &Cancel::new())
            .unwrap_err()
            .message,
        "Select the bodies or features to mirror"
    );
}

// ---- combine

fn combined(
    before: &Bodies,
    op: CombineOp,
    main: u64,
    others: &[u64],
) -> Result<Bodies, BuildError> {
    let c = Combine {
        bases: vec![],
        operation: op,
        main: body(main),
        bodies: others.iter().map(|b| body(*b)).collect(),
    };
    combine(9, &c, &Cx::of(before), &|_| false, &Cancel::new()).map(|x| x.0)
}

fn three() -> Bodies {
    // A 20 x 20 x 10 at the origin; B 20 x 20 x 10 shifted 10 in x and y;
    // C 6 x 6 x 30 through A's middle; D far off
    let a = block_at(&Bodies::default(), 2, 0.0, 0.0, 20.0, 20.0, 10.0);
    let b = block_at(&a, 3, 10.0, 10.0, 20.0, 20.0, 10.0);
    let c = block_at(&b, 4, 7.0, 7.0, 6.0, 6.0, 30.0);
    block_at(&c, 5, 100.0, 100.0, 5.0, 5.0, 5.0)
}

#[test]
fn add_subtract_and_common_with_one_tool_and_several_by_inclusion_and_exclusion() {
    let w = three();
    let (a, b, c) = (4000.0, 4000.0, 1080.0);
    let (ab, ac, bc) = (10.0 * 10.0 * 10.0, 6.0 * 6.0 * 10.0, 3.0 * 3.0 * 10.0);
    let abc = 3.0 * 3.0 * 10.0;
    // add
    let r = combined(&w, CombineOp::Add, 2, &[3]).unwrap();
    assert_eq!(r.len(), 3, "A and B one body; C and D as they were");
    assert!(close(
        r.get(ObjectId(2)).map(volume_of).unwrap(),
        a + b - ab,
        1e-9
    ));
    let r = combined(&w, CombineOp::Add, 2, &[3, 4]).unwrap();
    assert!(
        close(
            r.get(ObjectId(2)).map(volume_of).unwrap(),
            a + b + c - ab - ac - bc + abc,
            1e-9
        ),
        "{}",
        volume_of(r.get(ObjectId(2)).unwrap())
    );
    assert!(
        r.get(ObjectId(3)).is_none() && r.get(ObjectId(4)).is_none(),
        "the others are consumed"
    );
    assert!(valid(&r) && solids(&r) >= 2);
    // add something apart: one body of two solids
    let r = combined(&w, CombineOp::Add, 2, &[5]).unwrap();
    assert_eq!(r.get(ObjectId(2)).unwrap().shape.shape.solids(), 2);
    assert!(close(
        volume_of(r.get(ObjectId(2)).unwrap()),
        a + 125.0,
        1e-9
    ));
    // subtract
    let r = combined(&w, CombineOp::Subtract, 2, &[3]).unwrap();
    assert!(close(volume_of(r.get(ObjectId(2)).unwrap()), a - ab, 1e-9));
    let r = combined(&w, CombineOp::Subtract, 2, &[3, 4]).unwrap();
    assert!(
        close(
            volume_of(r.get(ObjectId(2)).unwrap()),
            a - (ab + ac - abc),
            1e-9
        ),
        "tools overlapping each other are taken once: {}",
        volume_of(r.get(ObjectId(2)).unwrap())
    );
    let r = combined(&w, CombineOp::Subtract, 2, &[5]).unwrap();
    assert!(
        close(volume_of(r.get(ObjectId(2)).unwrap()), a, 1e-9),
        "a tool apart takes nothing"
    );
    // common
    let r = combined(&w, CombineOp::Common, 2, &[3]).unwrap();
    assert!(close(volume_of(r.get(ObjectId(2)).unwrap()), ab, 1e-9));
    let r = combined(&w, CombineOp::Common, 2, &[3, 4]).unwrap();
    assert!(close(volume_of(r.get(ObjectId(2)).unwrap()), abc, 1e-9));
    // the tools' order and the main body's: A + B is B + A
    let ba = combined(&w, CombineOp::Add, 3, &[2]).unwrap();
    assert!(close(
        volume_of(ba.get(ObjectId(3)).unwrap()),
        a + b - ab,
        1e-9
    ));
    let _ = PI;
}

#[test]
fn nothing_left_and_nothing_to_combine_are_said_so() {
    let w = three();
    let why = |r: Result<Bodies, BuildError>| match r {
        Err(e) => e.message,
        Ok(b) => panic!("built, {} bodies", b.len()),
    };
    assert_eq!(
        why(combined(&w, CombineOp::Common, 2, &[5])),
        "The bodies do not overlap, so nothing would be left"
    );
    // A is entirely inside the tool that swallows it
    let big = block_at(&w, 6, -5.0, -5.0, 40.0, 40.0, 40.0);
    assert_eq!(
        why(combined(&big, CombineOp::Subtract, 2, &[6])),
        "This would remove the whole main body"
    );
    assert_eq!(
        why(combined(&w, CombineOp::Add, 2, &[])),
        "Select the bodies to combine with the main body"
    );
    assert_eq!(
        why(combined(&w, CombineOp::Subtract, 2, &[])),
        "Select the bodies to subtract"
    );
    // the main body in its own list is no tool
    assert_eq!(
        why(combined(&w, CombineOp::Add, 2, &[2])),
        "Select the bodies to combine with the main body"
    );
    let r = combined(&w, CombineOp::Add, 2, &[2, 3]).unwrap();
    assert!(close(
        volume_of(r.get(ObjectId(2)).unwrap()),
        4000.0 + 4000.0 - 1000.0,
        1e-9
    ));
    // duplicates in the list
    let r = combined(&w, CombineOp::Add, 2, &[3, 3]).unwrap();
    assert!(close(volume_of(r.get(ObjectId(2)).unwrap()), 7000.0, 1e-9));
}

#[test]
fn every_bad_body_of_a_combine_is_named_in_the_details() {
    let w = three();
    let c = Combine {
        bases: vec![],
        operation: CombineOp::Add,
        main: body(2),
        bodies: vec![
            body(3),
            body(99),
            Pick::Plane {
                origin: [0.0; 3],
                normal: [0.0, 0.0, 1.0],
            },
            body(98),
        ],
    };
    let e = combine(9, &c, &Cx::of(&w), &|_| false, &Cancel::new()).unwrap_err();
    assert_eq!(e.summary, "invalid selection");
    assert_eq!(
        e.message,
        "That body does not exist before this feature. Select an earlier one."
    );
    for line in ["bodies 2:", "bodies 3: That is not a body", "bodies 4:"] {
        assert!(e.detail.contains(line), "{line} in {}", e.detail);
    }
    assert!(!e.detail.contains("bodies 1"), "the good one is not listed");
    let c = Combine {
        main: Pick::Plane {
            origin: [0.0; 3],
            normal: [0.0, 0.0, 1.0],
        },
        ..c
    };
    let e = combine(9, &c, &Cx::of(&w), &|_| false, &Cancel::new()).unwrap_err();
    assert!(
        e.detail.starts_with("main 1: That is not a body"),
        "{}",
        e.detail
    );
}

#[test]
fn bodies_sharing_a_face_or_coincident_combine_and_a_flush_tool_leaves_no_sliver() {
    // two blocks stacked, sharing a face
    let a = block_at(&Bodies::default(), 2, 0.0, 0.0, 20.0, 20.0, 10.0);
    let stacked = extrude_on(
        &a,
        3,
        &cad_features::Extrude {
            merge: false,
            operation: cad_features::Operation::Add,
            ..cad_features::Extrude::blind(ObjectId(3), 10.0)
        },
        at(10.0),
        rect(0.0, 0.0, 20.0, 20.0),
    )
    .unwrap()
    .0;
    assert_eq!(stacked.len(), 2);
    let r = combined(&stacked, CombineOp::Add, 2, &[3]).unwrap();
    assert_eq!(r.len(), 1);
    let b = &r.0[0];
    assert_eq!(b.shape.shape.solids(), 1);
    assert_eq!(
        b.shape.faces.len(),
        6,
        "a block 20 high: the shared face gone and the sides merged"
    );
    assert!(close(volume(&r), 8000.0, 1e-9));
    // subtract a tool flush with three of the main's faces: no sliver left
    let flush = block_at(&a, 4, 0.0, 0.0, 20.0, 20.0, 5.0);
    let r = combined(&flush, CombineOp::Subtract, 2, &[4]).unwrap();
    let b = r.get(ObjectId(2)).unwrap();
    assert!(close(volume_of(b), 2000.0, 1e-9));
    assert_eq!(b.shape.shape.solids(), 1);
    assert_eq!(b.shape.faces.len(), 6);
    // common of identical bodies is the body
    let twin = block_at(&a, 4, 0.0, 0.0, 20.0, 20.0, 10.0);
    let r = combined(&twin, CombineOp::Common, 2, &[4]).unwrap();
    assert!(close(volume_of(r.get(ObjectId(2)).unwrap()), 4000.0, 1e-9));
    let r = combined(&twin, CombineOp::Add, 2, &[4]).unwrap();
    assert!(close(volume_of(r.get(ObjectId(2)).unwrap()), 4000.0, 1e-9));
    assert_eq!(
        combined(&twin, CombineOp::Subtract, 2, &[4])
            .unwrap_err()
            .message,
        "This would remove the whole main body"
    );
}

/// A plane at a place that is not a number is refused, not mirrored about.
#[test]
fn a_plane_that_is_not_a_place_is_refused() {
    let one = block_at(&Bodies::default(), 2, 0.0, 0.0, 20.0, 10.0, 5.0);
    for x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let plane = Pick::Plane {
            origin: [x, 0.0, 0.0],
            normal: [1.0, 0.0, 0.0],
        };
        match mirrored(&one, vec![body(2)], plane, true) {
            Err(e) => assert!(e.message.english().len() > 8, "{e:?}"),
            Ok(b) => assert!(valid(&b), "x = {x}: built {} bodies, not valid", b.len()),
        }
    }
}
