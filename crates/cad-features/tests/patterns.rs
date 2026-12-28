//! Linear and Circular Pattern's places: where
//! each copy goes and what it is called, in the order and with the keys the
//! naming relies on; the limits (counts, instances, numbers that are none);
//! the axis a circular pattern turns about, picked as an edge, a face, a
//! sketch line or an axis, which all give one answer; and the bodies a
//! pattern of bodies makes, named by their place. The patterns' shapes are
//! built and measured in `cad-baselines` (`solids_pattern.rs`).

mod common;
use cad_features::resolve::{axis_of, direction_of};
use cad_features::{
    Bodies, CircularPattern, Cx, Direction, Extrude, LinearPattern, MOST, MirrorOf, Operation,
    Pick, Source, Sources, circular_places, circular_step, linear_places, made_body, pattern,
};
use cad_model::ObjectId;
use cad_occt::{Cancel, Kind, Matrix};
use common::*;

fn apply(m: &Matrix, p: [f64; 3]) -> [f64; 3] {
    let row = |r: usize| m[4 * r] * p[0] + m[4 * r + 1] * p[1] + m[4 * r + 2] * p[2] + m[4 * r + 3];
    [row(0), row(1), row(2)]
}

fn way(direction: [f64; 3], spacing: f64, count: u32) -> Direction {
    Direction {
        direction: Pick::Axis {
            point: [0.0; 3],
            direction,
        },
        spacing,
        count,
        reversed: false,
    }
}

fn linear(first: Direction, second: Option<Direction>, skip: Vec<[u32; 2]>) -> LinearPattern {
    LinearPattern {
        bases: vec![],
        of: MirrorOf::Features { features: vec![] },
        first,
        second,
        skip,
        only: vec![],
    }
}

fn circular(
    axis: Pick,
    count: u32,
    angle: f64,
    equal: bool,
    reversed: bool,
    skip: Vec<u32>,
) -> CircularPattern {
    CircularPattern {
        bases: vec![],
        of: MirrorOf::Features { features: vec![] },
        axis,
        count,
        angle,
        equal,
        reversed,
        skip,
        only: vec![],
    }
}

/// A linear pattern's copies are row by row (the second direction outside),
/// the seed and the skipped left out, each with its key `i + 65536 j`; they
/// are moved by the spacing times their place along the direction, the
/// second added.
#[test]
fn a_linear_patterns_places_are_row_by_row_with_their_keys_and_offsets() {
    let b = block(10.0, 10.0, 10.0);
    let cx = Cx::of(&b);
    let p = linear(
        way([1.0, 0.0, 0.0], 15.0, 3),
        Some(way([0.0, 2.0, 0.0], 7.0, 2)),
        vec![[1, 1]],
    );
    let places = linear_places(&cx, &p).unwrap();
    // (0,0) is the seed and (1,1) is skipped
    let keys: Vec<u32> = places.iter().map(|(_, k)| *k).collect();
    assert_eq!(keys, [1, 2, 65536, 65538]);
    let at = |m: &Matrix| apply(m, [0.0; 3]);
    assert_eq!(at(&places[0].0), [15.0, 0.0, 0.0]);
    assert_eq!(at(&places[1].0), [30.0, 0.0, 0.0]);
    // the second direction's vector is normalised: [0, 2, 0] is up the y axis, 7 apart
    assert_eq!(at(&places[2].0), [0.0, 7.0, 0.0]);
    assert_eq!(at(&places[3].0), [30.0, 7.0, 0.0]);
    // a copy is its source moved: no turn
    for (m, _) in &places {
        assert_eq!(apply(m, [1.0, 2.0, 3.0]).map(|x| (x * 1e9).round()), {
            let o = apply(m, [0.0; 3]);
            [(1.0 + o[0]) * 1e9, (2.0 + o[1]) * 1e9, (3.0 + o[2]) * 1e9].map(f64::round)
        });
    }
}

/// Spacing may be negative (the other way), the direction reversed, and a
/// direction need not be a unit vector; a diagonal is stepped along its
/// length.
#[test]
fn a_linear_patterns_spacing_may_be_negative_and_its_direction_reversed_or_long() {
    let b = block(10.0, 10.0, 10.0);
    let cx = Cx::of(&b);
    let along = |first: Direction| {
        let p = linear(first, None, vec![]);
        linear_places(&cx, &p)
            .unwrap()
            .iter()
            .map(|(m, _)| apply(m, [0.0; 3]))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        along(way([1.0, 0.0, 0.0], -4.0, 3)),
        [[-4.0, 0.0, 0.0], [-8.0, 0.0, 0.0]]
    );
    let mut reversed = way([1.0, 0.0, 0.0], 4.0, 3);
    reversed.reversed = true;
    assert_eq!(along(reversed), [[-4.0, 0.0, 0.0], [-8.0, 0.0, 0.0]]);
    let mut both = way([1.0, 0.0, 0.0], -4.0, 3);
    both.reversed = true;
    assert_eq!(along(both), [[4.0, 0.0, 0.0], [8.0, 0.0, 0.0]]);
    let diagonal = along(way([3.0, 4.0, 0.0], 10.0, 3));
    assert!(
        (diagonal[0][0] - 6.0).abs() < 1e-12 && (diagonal[0][1] - 8.0).abs() < 1e-12,
        "{diagonal:?}"
    );
    assert!(
        (diagonal[1][0] - 12.0).abs() < 1e-12 && (diagonal[1][1] - 16.0).abs() < 1e-12,
        "{diagonal:?}"
    );
}

/// Skips that name no instance, the seed, or an instance twice change
/// nothing more than they say; skipping all of them leaves nothing to copy.
#[test]
fn a_linear_pattern_skips_what_it_names_and_ignores_what_is_not_there() {
    let b = block(10.0, 10.0, 10.0);
    let cx = Cx::of(&b);
    let keys = |skip: Vec<[u32; 2]>| {
        let p = linear(way([1.0, 0.0, 0.0], 5.0, 5), None, skip);
        linear_places(&cx, &p).map(|v| v.iter().map(|(_, k)| *k).collect::<Vec<_>>())
    };
    assert_eq!(keys(vec![]).unwrap(), [1, 2, 3, 4]);
    assert_eq!(keys(vec![[2, 0]]).unwrap(), [1, 3, 4]);
    assert_eq!(
        keys(vec![[2, 0], [2, 0], [0, 0], [9, 9], [1, 3]]).unwrap(),
        [1, 3, 4]
    );
    let all = keys(vec![[1, 0], [2, 0], [3, 0], [4, 0]]).unwrap_err();
    assert!(all.message.contains("nothing to copy"), "{all:?}");
    let one = linear_places(&cx, &linear(way([1.0, 0.0, 0.0], 5.0, 1), None, vec![])).unwrap_err();
    assert!(one.message.contains("nothing to copy"), "{one:?}");
}

/// What cannot be made is refused in a sentence: no count, a number that is
/// none, more instances than the limit allows (10,000, or 65,535 along one
/// direction); the limit itself is allowed.
#[test]
fn a_linear_patterns_limits_are_the_most_it_makes_and_numbers_that_are_numbers() {
    let b = block(10.0, 10.0, 10.0);
    let cx = Cx::of(&b);
    let refused = |p: LinearPattern| linear_places(&cx, &p).unwrap_err().message;
    assert!(refused(linear(way([1.0, 0.0, 0.0], 5.0, 0), None, vec![])).contains("count"));
    assert!(
        refused(linear(
            way([1.0, 0.0, 0.0], 5.0, 3),
            Some(way([0.0, 1.0, 0.0], 5.0, 0)),
            vec![]
        ))
        .contains("count")
    );
    for bad in [f64::NAN, f64::INFINITY] {
        assert!(
            refused(linear(way([1.0, 0.0, 0.0], bad, 3), None, vec![])).contains("not a number")
        );
    }
    assert!(
        !refused(linear(way([0.0; 3], 5.0, 3), None, vec![])).is_empty(),
        "a direction of no length says why"
    );
    assert_eq!(MOST, 10_000);
    let at_most = linear(
        way([1.0, 0.0, 0.0], 1.0, 100),
        Some(way([0.0, 1.0, 0.0], 1.0, 100)),
        vec![],
    );
    assert_eq!(
        linear_places(&cx, &at_most).unwrap().len(),
        9_999,
        "the seed is not a copy"
    );
    let past = linear(
        way([1.0, 0.0, 0.0], 1.0, 101),
        Some(way([0.0, 1.0, 0.0], 1.0, 100)),
        vec![],
    );
    assert!(refused(past).contains("10000"));
    assert!(refused(linear(way([1.0, 0.0, 0.0], 1.0, 70_000), None, vec![])).contains("at most"));
    assert!(refused(linear(way([1.0, 0.0, 0.0], 1.0, u32::MAX), None, vec![])).contains("at most"));
}

/// The angle between a circular pattern's neighbours: a whole turn shared by
/// all of them, less than one by the gaps between, or the angle itself.
#[test]
fn a_circular_patterns_step_is_the_angle_shared_or_given() {
    for (count, angle, equal, step) in [
        (6, 360.0, true, 60.0),
        (4, 360.0, true, 90.0),
        (4, -360.0, true, -90.0),
        (4, 90.0, true, 30.0),
        (2, 180.0, true, 180.0),
        (5, 359.999999999, true, 359.999999999 / 5.0),
        (8, 15.0, false, 15.0),
        (8, 360.0, false, 360.0),
        (3, -30.0, false, -30.0),
        (1, 90.0, true, 90.0),
        (0, 90.0, true, 90.0),
    ] {
        assert!(
            (circular_step(count, angle, equal) - step).abs() < 1e-12,
            "{count} {angle} {equal}: {}",
            circular_step(count, angle, equal)
        );
    }
}

/// A circular pattern turns the seed k steps for the k-th copy, about the
/// axis through its point: a point on the axis stays, one off it goes round
/// at its radius; reversed turns the other way; skipped steps are left out
/// and the rest keep their keys.
#[test]
fn a_circular_patterns_copies_are_turned_k_steps_about_the_axis() {
    let b = block(10.0, 10.0, 10.0);
    let cx = Cx::of(&b);
    let about = Pick::Axis {
        point: [5.0, 5.0, 0.0],
        direction: [0.0, 0.0, 1.0],
    };
    let places =
        circular_places(&cx, &circular(about.clone(), 4, 360.0, true, false, vec![])).unwrap();
    assert_eq!(
        places.iter().map(|(_, k)| *k).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    let seed = [10.0, 5.0, 2.0];
    let want = [[5.0, 10.0, 2.0], [0.0, 5.0, 2.0], [5.0, 0.0, 2.0]];
    for ((m, _), w) in places.iter().zip(want) {
        let got = apply(m, seed);
        assert!(
            (0..3).all(|k| (got[k] - w[k]).abs() < 1e-12),
            "{got:?} for {w:?}"
        );
        // the axis itself does not move
        let on = apply(m, [5.0, 5.0, 9.0]);
        assert!((0..3).all(|k| (on[k] - [5.0, 5.0, 9.0][k]).abs() < 1e-12));
    }
    let back =
        circular_places(&cx, &circular(about.clone(), 4, 360.0, true, true, vec![])).unwrap();
    let got = apply(&back[0].0, seed);
    assert!(
        (got[0] - 5.0).abs() < 1e-12 && (got[1] - 0.0).abs() < 1e-12,
        "{got:?}"
    );
    let skipped = circular_places(
        &cx,
        &circular(about.clone(), 4, 360.0, true, false, vec![2, 2, 0, 9]),
    )
    .unwrap();
    assert_eq!(skipped.iter().map(|(_, k)| *k).collect::<Vec<_>>(), [1, 3]);
    // what cannot be: one instance, every one skipped, a turn that is no number, too many
    let msg = |p: CircularPattern| circular_places(&cx, &p).unwrap_err().message;
    assert!(msg(circular(about.clone(), 1, 360.0, true, false, vec![])).contains("two or more"));
    assert!(
        msg(circular(about.clone(), 3, 360.0, true, false, vec![1, 2]))
            .contains("Every instance is skipped")
    );
    assert!(
        msg(circular(about.clone(), 3, f64::NAN, true, false, vec![])).contains("not a number")
    );
    assert!(msg(circular(about.clone(), 10_001, 360.0, true, false, vec![])).contains("10000"));
    assert_eq!(
        circular_places(&cx, &circular(about, 10_000, 360.0, true, false, vec![]))
            .unwrap()
            .len(),
        9_999
    );
}

/// The axis picked as a cylinder's face, a circle's edge, a straight edge,
/// a sketch's line, a construction line, a plain axis or a disc's normal,
/// all the same line: the pattern's copies are the same, to the last digit.
#[test]
fn the_axis_picked_as_a_face_an_edge_or_a_sketch_line_gives_one_answer() {
    // a post of radius 3, 10 high, at (20, 15), over a plate; its axis is x = 20, y = 15
    let plate = block(40.0, 30.0, 4.0);
    let post = boss(&plate, 3, at(4.0), vec![circle([20.0, 15.0], 3.0)], 10.0);
    let world = World::of(post.clone()).with_sketch(
        30,
        at(0.0),
        vec![
            line([20.0, 15.0], [20.0, 20.0]),
            construction(line([0.0, 15.0], [40.0, 15.0])),
        ],
    );
    let in_post = |kind: Kind, p: [f64; 3]| {
        // the post's body is the third feature's (it merged into the plate: the first body)
        target_at(&post, 2, kind, p)
    };
    let side = Pick::element(in_post(Kind::Face, [23.0, 15.0, 9.0]));
    let rim = Pick::element(in_post(Kind::Edge, [20.0, 18.0, 14.0]));
    // a straight vertical edge of the plate: the line x = 0, y = 0 (not the post's axis)
    let straight = Pick::element(target_at(&post, 2, Kind::Edge, [0.0, 0.0, 2.0]));
    let line_curve = Pick::Curve {
        sketch: ObjectId(30),
        tag: 1,
    };
    let centre_line = Pick::Curve {
        sketch: ObjectId(30),
        tag: 2,
    };
    let reference = |cx: &Cx<'_>, pick: &Pick| axis_of(cx, pick).map(|a| (a.point, a.direction));
    world.with(|cx| {
        let (point, dir) = reference(cx, &side).expect("a cylinder's face");
        assert!(
            (dir[2].abs() - 1.0).abs() < 1e-9 && dir[0].abs() < 1e-9 && dir[1].abs() < 1e-9,
            "{dir:?}"
        );
        // a point on the post's axis: x = 20, y = 15
        assert!(
            (point[0] - 20.0).abs() < 1e-9 && (point[1] - 15.0).abs() < 1e-9,
            "{point:?}"
        );
        // the post's rim, a circle: its axis, the post's (the kernel's
        // axes.line_of)
        let (p2, d2) = reference(cx, &rim).expect("a circle's axis");
        assert!(
            (p2[0] - 20.0).abs() < 1e-9 && (p2[1] - 15.0).abs() < 1e-9 && d2[2].abs() > 0.99,
            "{p2:?} {d2:?}"
        );
        let (p3, d3) = reference(cx, &straight).expect("a straight edge");
        assert!(
            p3[0].abs() < 1e-9 && p3[1].abs() < 1e-9 && d3[2].abs() > 0.99,
            "{p3:?} {d3:?}"
        );
        let (p4, d4) = reference(cx, &line_curve).expect("a sketch line");
        assert!(
            (p4[0] - 20.0).abs() < 1e-9 && d4[1].abs() > 0.99,
            "{p4:?} {d4:?}"
        );
        let (p5, d5) = reference(cx, &centre_line).expect("a centreline");
        assert!(
            d5[0].abs() > 0.99 && (p5[1] - 15.0).abs() < 1e-9,
            "{p5:?} {d5:?}"
        );
        // every way of saying the post's axis turns a seed to the same places
        let by = |pick: Pick| {
            circular_places(cx, &circular(pick, 5, 360.0, true, false, vec![]))
                .unwrap()
                .iter()
                .map(|(m, k)| (apply(m, [26.0, 15.0, 8.0]), *k))
                .collect::<Vec<_>>()
        };
        let by_face = by(side.clone());
        let by_axis = by(Pick::Axis {
            point: [20.0, 15.0, 0.0],
            direction: [0.0, 0.0, 1.0],
        });
        let by_axis_down = by(Pick::Axis {
            point: [20.0, 15.0, 7.0],
            direction: [0.0, 0.0, -1.0],
        });
        let same = |a: &[([f64; 3], u32)], b: &[([f64; 3], u32)]| {
            a.iter()
                .zip(b)
                .all(|(x, y)| x.1 == y.1 && (0..3).all(|k| (x.0[k] - y.0[k]).abs() < 1e-9))
        };
        // the cylinder's face says the axis one way, and an axis picked says it the same way
        assert!(
            same(&by_face, &by_axis) || same(&by_face, &by_axis_down),
            "{by_face:?} {by_axis:?}"
        );
        // the other way round the same line: copy k lands where copy n - k does
        let n = by_axis.len();
        for (k, (p, _)) in by_axis_down.iter().enumerate() {
            let q = by_axis[n - 1 - k].0;
            assert!((0..3).all(|j| (p[j] - q[j]).abs() < 1e-9), "{p:?} {q:?}");
        }
        // the post's top, a disc: its normal through its centre, the
        // post's axis again, and the copies land where the face's did
        let top = Pick::element(in_post(Kind::Face, [20.0, 15.0, 14.0]));
        let (p6, d6) = reference(cx, &top).expect("a flat face's normal");
        assert!(
            (p6[0] - 20.0).abs() < 1e-9
                && (p6[1] - 15.0).abs() < 1e-9
                && (d6[2] - 1.0).abs() < 1e-9,
            "{p6:?} {d6:?}"
        );
        let by_top = by(top);
        assert!(
            same(&by_top, &by_axis) || same(&by_top, &by_axis_down),
            "{by_top:?} {by_axis:?}"
        );
    });
}

/// The direction of a linear pattern picked as a straight edge, a sketch line,
/// an axis, a plane or a flat face (along its normal), all in the model.
#[test]
fn the_direction_picked_as_an_edge_a_sketch_line_a_plane_or_a_face_is_a_direction() {
    let b = block(20.0, 10.0, 5.0);
    let world = World::of(b.clone()).with_sketch(30, at(0.0), vec![line([0.0, 0.0], [3.0, 4.0])]);
    world.with(|cx| {
        let dir = |p: &Pick| direction_of(cx, p).expect("a direction");
        let along_x = Pick::element(target_at(&b, 2, Kind::Edge, [10.0, 0.0, 0.0]));
        let d = dir(&along_x);
        assert!(
            (d[0].abs() - 1.0).abs() < 1e-12 && d[1].abs() < 1e-12,
            "{d:?}"
        );
        let d = dir(&Pick::Curve {
            sketch: ObjectId(30),
            tag: 1,
        });
        assert!(
            (d[0] - 0.6).abs() < 1e-12 && (d[1] - 0.8).abs() < 1e-12,
            "{d:?}"
        );
        let d = dir(&Pick::Axis {
            point: [0.0; 3],
            direction: [0.0, 3.0, 0.0],
        });
        assert!((d[1] - 1.0).abs() < 1e-12, "{d:?}");
        let d = dir(&Pick::Plane {
            origin: [0.0; 3],
            normal: [0.0, 0.0, 2.0],
        });
        assert!((d[2] - 1.0).abs() < 1e-12, "{d:?}");
        // a flat face: along its outward normal
        let top = Pick::element(target_at(&b, 2, Kind::Face, [10.0, 5.0, 5.0]));
        let d = dir(&top);
        assert!((d[2] - 1.0).abs() < 1e-9, "{d:?}");
        let left = Pick::element(target_at(&b, 2, Kind::Face, [0.0, 5.0, 2.5]));
        let d = dir(&left);
        assert!((d[0] + 1.0).abs() < 1e-9, "{d:?}");
        // the sketch as a whole is no direction
        assert!(
            direction_of(
                cx,
                &Pick::Sketch {
                    sketch: ObjectId(30)
                }
            )
            .is_err()
        );
    });
}

/// A pattern of bodies makes a body of each copy, named from the body it
/// copies and its place in the pattern: a longer row keeps the first copies'
/// ids, a skipped instance and the same one back change no other, and a body
/// picked twice is copied once. The seed and every other body are as they
/// were.
#[test]
fn a_pattern_of_bodies_names_each_copy_by_its_place_and_keeps_the_others() {
    let seed = block(6.0, 6.0, 4.0);
    let id = seed.0[0].id;
    let none: Sources = &|_| Ok(None);
    let make = |count: u32, skip: Vec<[u32; 2]>| {
        let p = linear(way([1.0, 0.0, 0.0], 10.0, count), None, skip);
        let cx = Cx::of(&seed);
        let places = linear_places(&cx, &p).unwrap();
        let of = MirrorOf::Bodies {
            bodies: vec![Pick::Body { body: id }, Pick::Body { body: id }],
        };
        pattern(77, &of, &[], &places, &cx, none, &Cancel::new())
            .unwrap()
            .0
    };
    let ids = |b: &cad_features::Bodies| b.iter().map(|x| x.id).collect::<Vec<_>>();
    let four = make(4, vec![]);
    assert_eq!(
        four.len(),
        4,
        "the seed and three copies, the doubled pick copied once"
    );
    assert_eq!(four.0[0].id, id, "the seed as it was");
    let want: Vec<_> = (1..4).map(|k| made_body(77, id, k)).collect();
    assert_eq!(&ids(&four)[1..], &want[..]);
    let six = make(6, vec![]);
    assert_eq!(
        &ids(&six)[..4],
        &ids(&four)[..],
        "a longer row keeps the first copies' ids"
    );
    let skipped = make(6, vec![[2, 0]]);
    assert_eq!(ids(&skipped).len(), 5);
    assert!(!ids(&skipped).contains(&made_body(77, id, 2)));
    for k in [1, 3, 4, 5] {
        assert!(
            ids(&skipped).contains(&made_body(77, id, k)),
            "copy {k} keeps its id when 2 is skipped"
        );
    }
    // each copy is the seed moved by its place: the same volume, 10 k along x
    for (k, copy) in four.iter().enumerate() {
        assert!((volume_of(copy) - 144.0).abs() < 1e-9);
        let lo = copy.shape.shape.mass_properties().unwrap().low;
        assert!((lo[0] - 10.0 * k as f64).abs() < 1e-9, "copy {k}: {lo:?}");
    }
    assert_unique(&four);
    // a body that is not there is refused, naming the pick
    let cx = Cx::of(&seed);
    let places = linear_places(&cx, &linear(way([1.0, 0.0, 0.0], 10.0, 3), None, vec![])).unwrap();
    let of = MirrorOf::Bodies {
        bodies: vec![Pick::Body {
            body: ObjectId(999),
        }],
    };
    assert!(pattern(77, &of, &[], &places, &cx, none, &Cancel::new()).is_err());
    let of = MirrorOf::Bodies { bodies: vec![] };
    assert!(
        pattern(77, &of, &[], &places, &cx, none, &Cancel::new())
            .unwrap_err()
            .message
            .contains("bodies")
    );
}

/// A pattern of a cut whose copy takes the whole of another body takes that
/// body away, and cuts the other bodies its copies reach; the bodies, cut side by side, come out
/// as one cut after another would leave them.
#[test]
fn a_pattern_of_a_cut_takes_away_a_body_a_copy_takes_whole() {
    // three bodies apart along x, 5 high: two 10 x 10 blocks, and a small
    // 4 x 4 one between them that the first copy covers
    let apart = |before: &Bodies, id: u64, x: f64, y: f64, w: f64| {
        let add = Extrude {
            merge: false,
            operation: Operation::Add,
            ..Extrude::blind(ObjectId(id), 5.0)
        };
        extrude_on(before, id, &add, XY, rect(x, y, w, w))
            .unwrap()
            .0
    };
    let one = apart(&Bodies::default(), 2, 0.0, 0.0, 10.0);
    let two = apart(&one, 3, 23.0, 3.0, 4.0);
    let three = apart(&two, 4, 40.0, 0.0, 10.0);
    let ids = |b: &Bodies| b.iter().map(|x| x.id).collect::<Vec<_>>();
    let all = ids(&three);
    assert_eq!(all.len(), 3);
    // feature 5: a 6 x 6 pocket through the first block
    let (cut, tool, _) = extrude_on(
        &three,
        5,
        &Extrude {
            operation: Operation::Cut,
            ..Extrude::blind(ObjectId(5), -5.0)
        },
        at(5.0),
        rect(2.0, 2.0, 6.0, 6.0),
    )
    .unwrap();
    assert!(close(volume(&cut), 320.0 + 80.0 + 500.0, 1e-9));
    let after = cut.clone();
    let sources = move |f: ObjectId| {
        Ok((f == ObjectId(5)).then(|| Source {
            tool: tool.clone(),
            after: after.clone(),
            adds: Some(false),
            scoped: false,
            merges: true,
        }))
    };
    // copies 20 and 40 along x: the small block whole, a pocket in the last
    let cx = Cx::of(&cut);
    let places = linear_places(&cx, &linear(way([1.0, 0.0, 0.0], 20.0, 3), None, vec![])).unwrap();
    let of = MirrorOf::Features {
        features: vec![ObjectId(5)],
    };
    let (b, _, _) = pattern(9, &of, &[], &places, &cx, &sources, &Cancel::new()).unwrap();
    assert_eq!(ids(&b), vec![all[0], all[2]], "the small block taken away");
    assert!(close(volume(&b), 320.0 * 2.0, 1e-9), "{}", volume(&b));
}
