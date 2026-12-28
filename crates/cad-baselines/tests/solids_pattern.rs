//! Linear and Circular Pattern: the
//! volume of holes touching, a hair apart and overlapping in closed form,
//! rings of holes, slots that cut a plate in pieces, grooves and rings along a
//! shaft, patterns of patterns, skips, negative spacing, bodies in a row,
//! a hundred and a thousand instances, and the names of a copy across
//! changes of the count and the spacing.

mod common;

use cad_baselines::naming::Outcome;
use common::*;
use serde_json::{Value, json};
use std::f64::consts::PI;

const BORE: f64 = 3.3; // an M6 clearance hole, 6.6 across

fn plate(w: f64, d: f64, t: f64) -> Vec<Value> {
    vec![
        sketch("s1", rect(1, 0.0, 0.0, w, d), xy()),
        extrude("e1", "s1", t),
    ]
}

fn hole_at(x: f64, y: f64, z: f64) -> Value {
    json!({"id": "h1", "type": "hole", "face": [x, y, z], "points": [[x, y, z]], "size": "M6"})
}

fn way(direction: [f64; 3], spacing: f64, count: u32) -> Value {
    json!({"direction": direction, "spacing": spacing, "count": count})
}

fn linear(
    of: &str,
    items: &[&str],
    first: Value,
    second: Option<Value>,
    skip: Vec<[u32; 2]>,
    id: &str,
) -> Value {
    let mut p = json!({"id": id, "type": "linear_pattern", "of": of, "first": first, "skip": skip});
    p[if of == "bodies" { "bodies" } else { "features" }] = json!(items);
    if let Some(s) = second {
        p["second"] = s;
    }
    p
}

fn circular(of: &str, items: &[&str], count: u32, axis: Value, extra: Value, id: &str) -> Value {
    let mut p =
        json!({"id": id, "type": "circular_pattern", "of": of, "axis": axis, "count": count});
    p[if of == "bodies" { "bodies" } else { "features" }] = json!(items);
    for (k, v) in extra.as_object().unwrap() {
        p[k] = v.clone();
    }
    p
}

fn z_axis_at(x: f64, y: f64) -> Value {
    json!({"point": [x, y, 0], "direction": [0, 0, 1]})
}

/// The area two circles of radius r a distance d apart share.
fn lens(r: f64, d: f64) -> f64 {
    2.0 * r * r * (d / (2.0 * r)).acos() - d / 2.0 * (4.0 * r * r - d * d).sqrt()
}

/// Five holes in a row on a 80 x 40 x 10 plate, from tangent (6.6 apart) to
/// overlapping neighbours (down to 3.5, where only neighbours meet): the
/// removed volume is five bores less the lenses neighbours share; apart, five bores.
#[test]
fn a_row_of_holes_takes_the_bores_less_the_lenses_neighbours_share() {
    for pitch in [9.0, 6.7, 6.6, 6.5, 6.0, 5.0, 4.0, 3.5] {
        let mut f = plate(80.0, 40.0, 10.0);
        f.push(hole_at(40.0, 20.0, 10.0));
        f.last_mut().unwrap()["points"] = json!([[10.0, 20.0, 10.0]]);
        f.push(linear(
            "features",
            &["h1"],
            way([1.0, 0.0, 0.0], pitch, 5),
            None,
            vec![],
            "lp1",
        ));
        let b = built(f).bodies();
        assert!(valid(&b), "pitch {pitch}");
        let shared = if pitch < 2.0 * BORE {
            4.0 * lens(BORE, pitch)
        } else {
            0.0
        };
        let want = 32000.0 - 10.0 * (5.0 * PI * BORE * BORE - shared);
        assert_close(&format!("pitch {pitch}"), volume(&b), want, 1e-9);
        assert_eq!(solids(&b), 1, "pitch {pitch}");
    }
}

/// Rings of holes round a flange 60 across and 8 thick, M5 holes (5.5)
/// 20 from the axis: while neighbours do not meet (chords of 5.5 or more:
/// up to 22) the flange less n bores; from 23 on they chain into a ring and
/// the flange is two solids, the disc and the rim.
#[test]
fn a_ring_of_holes_takes_n_bores_until_neighbours_meet_and_then_cuts_the_flange_in_two() {
    let flange = || {
        vec![
            sketch("s1", vec![circle(1, [0.0, 0.0], 30.0)], xy()),
            extrude("e1", "s1", 8.0),
            json!({"id": "h1", "type": "hole", "face": [0.0, 0.0, 8.0], "points": [[20.0, 0.0, 8.0]], "size": "M5"}),
        ]
    };
    let r = 2.75;
    for n in [2u32, 3, 5, 7, 12, 20, 22] {
        let mut f = flange();
        f.push(circular(
            "features",
            &["h1"],
            n,
            z_axis_at(0.0, 0.0),
            json!({}),
            "cp1",
        ));
        let b = built(f).bodies();
        assert!(valid(&b), "{n}");
        assert_close(
            &format!("{n} holes"),
            volume(&b),
            PI * 900.0 * 8.0 - f64::from(n) * PI * r * r * 8.0,
            1e-9,
        );
        assert_eq!(solids(&b), 1, "{n}");
    }
    for n in [23u32, 36, 60] {
        let mut f = flange();
        f.push(circular(
            "features",
            &["h1"],
            n,
            z_axis_at(0.0, 0.0),
            json!({}),
            "cp1",
        ));
        let b = built(f).bodies();
        assert!(valid(&b), "{n}");
        assert_eq!(
            solids(&b),
            2,
            "{n} holes overlapping in a ring cut the flange in two"
        );
        assert!(volume(&b) < PI * 900.0 * 8.0 - PI * 20.0 * 8.0, "{n}");
    }
}

/// Partial turns: the angle shared by n instances (n - 1 gaps) or given
/// between neighbours; a copy a full turn round lands on the seed and takes
/// nothing more; a negative angle turns the other way and skipped ones are gone.
#[test]
fn partial_turns_place_the_copies_where_the_angles_say() {
    let flange = |extra: Value, count: u32| {
        let mut f = vec![
            sketch("s1", vec![circle(1, [0.0, 0.0], 30.0)], xy()),
            extrude("e1", "s1", 8.0),
            json!({"id": "h1", "type": "hole", "face": [0.0, 0.0, 8.0], "points": [[20.0, 0.0, 8.0]], "size": "M5"}),
        ];
        f.push(circular(
            "features",
            &["h1"],
            count,
            z_axis_at(0.0, 0.0),
            extra,
            "cp1",
        ));
        built(f).bodies()
    };
    let one = PI * 2.75 * 2.75 * 8.0;
    let full = PI * 900.0 * 8.0;
    // 90 degrees shared by 4: 0, 30, 60, 90; the holes' centres are 10.35 apart: all separate
    let b = flange(json!({"angle": 90.0}), 4);
    assert_close("quarter turn", volume(&b), full - 4.0 * one, 1e-9);
    // a half turn shared by 2: opposite
    let b = flange(json!({"angle": 180.0}), 2);
    assert_close("half turn", volume(&b), full - 2.0 * one, 1e-9);
    // eight 15 degrees apart (not equal): 5.2 apart, overlapping neighbours by the lens
    let b = flange(json!({"angle": 15.0, "equal": false}), 8);
    let chord = 2.0 * 20.0 * (7.5f64.to_radians()).sin();
    let neighbours = 7.0 * lens(2.75, chord) * 8.0;
    assert_close(
        "eight 15 apart",
        volume(&b),
        full - 8.0 * one + neighbours,
        1e-9,
    );
    // nine 45 degrees apart: the ninth is the seed again
    let b = flange(json!({"angle": 45.0, "equal": false}), 9);
    assert_close("a copy on the seed", volume(&b), full - 8.0 * one, 1e-9);
    // the other way round, skipping the second: three holes
    let b = flange(json!({"angle": -30.0, "equal": false, "skip": [2]}), 4);
    assert_close("negative and skipped", volume(&b), full - 3.0 * one, 1e-9);
    // reversed with a negative angle is the original direction
    let a = flange(json!({"angle": 30.0, "equal": false}), 4);
    let c = flange(json!({"angle": -30.0, "equal": false, "reversed": true}), 4);
    assert_close("reversed twice", volume(&a), volume(&c), 1e-12);
    for k in 0..3 {
        let (ca, cc) = (centre(&a, 0), centre(&c, 0));
        assert!((ca[k] - cc[k]).abs() < 1e-9);
    }
}

/// Slots through all cut a plate in pieces: four slots 4 wide across a 80 x
/// 40 x 10 plate leave five solids and take 4 x 4 x 40 x 10; one skipped
/// leaves four; each piece is a body (a body is one solid),
/// the copies cut from the pieces the first slot left as from one body.
#[test]
fn slots_through_all_cut_a_plate_in_pieces_a_body_each() {
    let slot = |skip: Vec<[u32; 2]>| {
        let mut f = plate(80.0, 40.0, 10.0);
        f.push(sketch("s2", rect(20, 5.0, -2.0, 4.0, 44.0), at(10.0)));
        f.push(json!({"id": "c1", "type": "extrude", "profile": "s2", "op": "cut", "end": {"through": true}, "reversed": true}));
        f.push(linear(
            "features",
            &["c1"],
            way([1.0, 0.0, 0.0], 15.0, 4),
            None,
            skip,
            "lp1",
        ));
        built(f).bodies()
    };
    let b = slot(vec![]);
    assert_eq!(b.len(), 5);
    assert_eq!(solids(&b), 5);
    assert_close("four slots", volume(&b), 32000.0 - 4.0 * 1600.0, 1e-9);
    let b = slot(vec![[2, 0]]);
    assert_eq!(b.len(), 4);
    assert_eq!(solids(&b), 4);
    assert_close("three slots", volume(&b), 32000.0 - 3.0 * 1600.0, 1e-9);
}

/// Grooves and rings turned along a shaft (80 long, 6 across): a groove from
/// 4 out to 6 (a ring of 2 x 2) six times takes 6 x 2 pi (36 - 16)/2... the
/// shaft pi 36 80 less six grooves of pi (36 - 16) 2; rings from 6 out to 8 add
/// pi (64 - 36) 2 each.
#[test]
fn grooves_and_rings_along_a_shaft_take_and_add_what_a_turn_does() {
    let axis = json!({"point": [0, 0, 0], "direction": [1, 0, 0]});
    let shaft = vec![
        sketch(
            "s1",
            poly(1, &[[0.0, 0.0], [80.0, 0.0], [80.0, 6.0], [0.0, 6.0]]),
            xy(),
        ),
        json!({"id": "r1", "type": "revolve", "profile": "s1", "op": "add", "axis": axis, "angle": 360}),
    ];
    let mut f = shaft.clone();
    f.push(sketch("s2", rect(20, 10.0, 4.0, 2.0, 3.0), xy()));
    f.push(json!({"id": "r2", "type": "revolve", "profile": "s2", "op": "cut", "axis": axis, "angle": 360}));
    f.push(linear(
        "features",
        &["r2"],
        way([1.0, 0.0, 0.0], 10.0, 6),
        None,
        vec![],
        "lp1",
    ));
    let b = built(f).bodies();
    assert!(valid(&b));
    assert_close(
        "six grooves",
        volume(&b),
        PI * 36.0 * 80.0 - 6.0 * PI * (36.0 - 16.0) * 2.0,
        1e-9,
    );
    let mut f = shaft;
    f.push(sketch("s2", rect(20, 10.0, 5.0, 2.0, 3.0), xy()));
    f.push(json!({"id": "r2", "type": "revolve", "profile": "s2", "op": "add", "axis": axis, "angle": 360}));
    f.push(linear(
        "features",
        &["r2"],
        way([1.0, 0.0, 0.0], 10.0, 6),
        None,
        vec![],
        "lp1",
    ));
    let b = built(f).bodies();
    assert_close(
        "six rings",
        volume(&b),
        PI * 36.0 * 80.0 + 6.0 * PI * (64.0 - 36.0) * 2.0,
        1e-9,
    );
    assert_eq!(solids(&b), 1, "the rings are one with the shaft");
}

/// A pattern of a pattern copies the first pattern's copies, not its seed:
/// a row of 3 turned 4 times round a point makes the seed, the row's two
/// copies, and each of those turned three more times: 1 + 2 x 4 holes, and a
/// ring turned along a row makes 1 + 3 x 2 more... counted, each a bore.
#[test]
fn a_pattern_of_a_pattern_copies_the_first_patterns_copies_not_its_seed() {
    let base = || {
        let mut f = plate(120.0, 120.0, 10.0);
        f.push(hole_at(60.0, 60.0, 10.0));
        f.last_mut().unwrap()["points"] = json!([[70.0, 60.0, 10.0]]);
        f
    };
    let bore = |n: f64| 120.0 * 120.0 * 10.0 - n * PI * BORE * BORE * 10.0;
    // a row of 3 (the seed and two copies 12 apart), the two copies turned 3 more times about the centre
    let mut f = base();
    f.push(linear(
        "features",
        &["h1"],
        way([1.0, 0.0, 0.0], 12.0, 3),
        None,
        vec![],
        "lp1",
    ));
    f.push(circular(
        "features",
        &["lp1"],
        4,
        z_axis_at(60.0, 60.0),
        json!({}),
        "cp1",
    ));
    let b = built(f).bodies();
    assert_close("row then ring", volume(&b), bore(1.0 + 2.0 * 4.0), 1e-9);
    // a ring of 3 (the seed and two copies), the two copies repeated along a row of 3 (20 apart):
    // two rows of two more, 1 + 2 + 2 x 2 holes
    let mut f = base();
    f.push(circular(
        "features",
        &["h1"],
        3,
        z_axis_at(60.0, 60.0),
        json!({}),
        "cp1",
    ));
    f.push(linear(
        "features",
        &["cp1"],
        way([1.0, 0.0, 0.0], 20.0, 3),
        None,
        vec![],
        "lp1",
    ));
    let b = built(f).bodies();
    assert_close(
        "ring then row",
        volume(&b),
        bore(1.0 + 2.0 + 2.0 * 2.0),
        1e-9,
    );
    // a pattern of nothing to copy (a row of one) is refused
    let mut f = base();
    f.push(linear(
        "features",
        &["h1"],
        way([1.0, 0.0, 0.0], 12.0, 1),
        None,
        vec![],
        "lp1",
    ));
    assert!(refused(f).contains("nothing to copy"));
}

/// Skips and signs: every other copy skipped, a column of one in the first
/// direction, a negative spacing and a reversed direction placing the same
/// holes; a grid with a diagonal skipped; a sheared grid.
#[test]
fn skips_signs_and_grids_place_the_holes_the_script_says() {
    let one = PI * BORE * BORE * 10.0;
    let run = |extra: Vec<Value>, at: [f64; 3]| {
        let mut f = plate(80.0, 40.0, 10.0);
        f.push(hole_at(40.0, 20.0, 10.0));
        f.last_mut().unwrap()["points"] = json!([at]);
        f.extend(extra);
        built(f).bodies()
    };
    let v = |n: f64| 32000.0 - n * one;
    let b = run(
        vec![linear(
            "features",
            &["h1"],
            way([1.0, 0.0, 0.0], 8.0, 8),
            None,
            vec![[1, 0], [3, 0], [5, 0], [7, 0]],
            "lp1",
        )],
        [10.0, 20.0, 10.0],
    );
    assert_close("every other", volume(&b), v(4.0), 1e-9);
    let b = run(
        vec![linear(
            "features",
            &["h1"],
            way([1.0, 0.0, 0.0], 10.0, 1),
            Some(way([0.0, 1.0, 0.0], -8.0, 3)),
            vec![],
            "lp1",
        )],
        [10.0, 30.0, 10.0],
    );
    assert_close("a column down", volume(&b), v(3.0), 1e-9);
    let neg = run(
        vec![linear(
            "features",
            &["h1"],
            way([1.0, 0.0, 0.0], -12.0, 4),
            None,
            vec![],
            "lp1",
        )],
        [70.0, 20.0, 10.0],
    );
    let mut rev = way([1.0, 0.0, 0.0], 12.0, 4);
    rev["reversed"] = json!(true);
    let rev = run(
        vec![linear("features", &["h1"], rev, None, vec![], "lp1")],
        [70.0, 20.0, 10.0],
    );
    assert_close("negative spacing", volume(&neg), v(4.0), 1e-9);
    assert_close("negative = reversed", volume(&neg), volume(&rev), 1e-12);
    assert_eq!(centre(&neg, 0), centre(&rev, 0));
    let b = run(
        vec![linear(
            "features",
            &["h1"],
            way([1.0, 0.0, 0.0], 14.0, 3),
            Some(way([0.0, 1.0, 0.0], 12.0, 3)),
            vec![[1, 1], [2, 2]],
            "lp1",
        )],
        [10.0, 8.0, 10.0],
    );
    assert_close("a diagonal skipped", volume(&b), v(7.0), 1e-9);
    let b = run(
        vec![linear(
            "features",
            &["h1"],
            way([1.0, 0.0, 0.0], 14.0, 4),
            Some(way([0.5, 1.0, 0.0], 10.0, 3)),
            vec![],
            "lp1",
        )],
        [10.0, 8.0, 10.0],
    );
    assert_close("a sheared grid", volume(&b), v(12.0), 1e-9);
}

/// A body in a row of a hundred and a thousand: every copy a body of its
/// own, ids all different, each the seed moved by its place.
#[test]
fn bodies_in_a_row_are_a_body_each_moved_by_their_place() {
    let pin = |n: u32| {
        let mut f = vec![
            sketch("s1", vec![circle(1, [0.0, 0.0], 1.0)], xy()),
            extrude_new("e1", "s1", 2.0),
        ];
        f.push(linear(
            "bodies",
            &["e1"],
            way([1.0, 0.0, 0.0], 3.0, n),
            None,
            vec![],
            "lp1",
        ));
        built(f).bodies()
    };
    for n in [2u32, 10, 100] {
        let b = pin(n);
        assert_eq!(b.len(), n as usize);
        assert_unique_ids(&b);
        let mut ids: Vec<_> = b.iter().map(|x| x.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n as usize, "{n} ids");
        for (k, body) in b.iter().enumerate() {
            let m = body.shape.shape.mass_properties().unwrap();
            assert_close("a pin", m.volume, 2.0 * PI, 1e-9);
            assert!(
                (m.centre[0] - 3.0 * k as f64).abs() < 1e-9,
                "{k}: {:?}",
                m.centre
            );
        }
    }
}

/// More than the limit is refused: 101 x 100 instances, a ring of 10,001.
#[test]
fn more_than_ten_thousand_instances_are_refused_before_anything_is_built() {
    let mut f = plate(80.0, 40.0, 10.0);
    f.push(hole_at(40.0, 20.0, 10.0));
    f.push(linear(
        "features",
        &["h1"],
        way([1.0, 0.0, 0.0], 0.1, 101),
        Some(way([0.0, 1.0, 0.0], 0.1, 100)),
        vec![],
        "lp1",
    ));
    assert!(refused(f).contains("at most 10000 instances"));
    let mut f = plate(80.0, 40.0, 10.0);
    f.push(hole_at(40.0, 20.0, 10.0));
    f.push(circular(
        "features",
        &["h1"],
        10_001,
        z_axis_at(0.0, 0.0),
        json!({}),
        "cp1",
    ));
    assert!(refused(f).contains("at most 10000 instances"));
}

/// A hundred holes (10 x 10 on a 10 pitch) take exactly a hundred bores, and
/// a thousand (40 x 25) behind CAD_BASELINES_DEEP take a thousand within
/// seconds, in a plate and in a ring of bodies.
#[test]
fn a_hundred_holes_and_a_thousand_take_that_many_bores() {
    let big = |nx: u32, ny: u32| {
        let mut f = plate(400.0, 250.0, 6.0);
        f.push(json!({"id": "h1", "type": "hole", "face": [200.0, 125.0, 6.0], "points": [[5.0, 5.0, 6.0]], "size": "M3"}));
        f.push(linear(
            "features",
            &["h1"],
            way([1.0, 0.0, 0.0], 10.0, nx),
            Some(way([0.0, 1.0, 0.0], 10.0, ny)),
            vec![],
            "lp1",
        ));
        built(f).bodies()
    };
    let r = 1.7;
    let b = big(10, 10);
    assert!(valid(&b));
    assert_close(
        "a hundred",
        volume(&b),
        400.0 * 250.0 * 6.0 - 100.0 * PI * r * r * 6.0,
        1e-9,
    );
    if std::env::var_os("CAD_BASELINES_DEEP").is_some() {
        let started = std::time::Instant::now();
        let b = big(40, 25);
        assert_close(
            "a thousand",
            volume(&b),
            400.0 * 250.0 * 6.0 - 1000.0 * PI * r * r * 6.0,
            1e-9,
        );
        assert!(
            started.elapsed().as_secs() < 60,
            "a thousand holes took {:?}",
            started.elapsed()
        );
    }
}

fn boss_state(count: u32, pitch: f64, reopen: bool) -> Value {
    json!({"features": [
        sketch("s1", rect(1, 0.0, 0.0, 100.0, 40.0), xy()),
        extrude("e1", "s1", 10.0),
        sketch("s2", vec![circle(20, [10.0, 20.0], 3.0)], at(10.0)),
        extrude("e2", "s2", 4.0),
        linear("features", &["e2"], way([1.0, 0.0, 0.0], pitch, count), None, vec![], "lp1")
    ], "reopen": reopen})
}

/// A copy is named by its place in the pattern: bosses patterned 5 along, the
/// count cut to 3, back to 5, closed and opened, the pitch changed; the top
/// face of the k-th copy is the same element each time, found where the
/// pitch puts it, and the ones the count takes away are gone and say so.
#[test]
fn a_copys_names_survive_changes_of_the_count_and_the_spacing() {
    let states = [
        (5, 15.0, false),
        (3, 15.0, false),
        (5, 15.0, false),
        (5, 15.0, true),
        (5, 12.0, false),
        (4, 20.0, false),
        (2, 20.0, false),
    ];
    let top = |k: u32| -> Vec<Value> {
        states
            .iter()
            .map(|&(count, pitch, _)| {
                if k < count {
                    json!([10.0 + f64::from(k) * pitch, 20.0, 14.0])
                } else {
                    Value::Null
                }
            })
            .collect()
    };
    let wall = |k: u32| -> Vec<Value> {
        states
            .iter()
            .map(|&(count, pitch, _)| {
                if k < count {
                    json!([10.0 + f64::from(k) * pitch, 23.0, 12.0])
                } else {
                    Value::Null
                }
            })
            .collect()
    };
    let run = naming(json!({
        "name": "bosses patterned across count and pitch",
        "states": states.iter().map(|&(n, p, r)| boss_state(n, p, r)).collect::<Vec<_>>(),
        "refs": [
            {"name": "seed top", "kind": "face", "at": top(0)},
            {"name": "copy 1 top", "kind": "face", "at": top(1)},
            {"name": "copy 2 top", "kind": "face", "at": top(2)},
            {"name": "copy 3 top", "kind": "face", "at": top(3)},
            {"name": "copy 4 top", "kind": "face", "at": top(4)},
            {"name": "copy 2 wall", "kind": "face", "at": wall(2)},
            {"name": "copy 3 wall", "kind": "face", "at": wall(3)},
        ]
    }));
    for name in [
        "seed top",
        "copy 1 top",
        "copy 2 top",
        "copy 3 top",
        "copy 4 top",
        "copy 2 wall",
        "copy 3 wall",
    ] {
        let o = outcomes(&run, name);
        for (k, &(count, ..)) in states.iter().enumerate().skip(1) {
            let n: u32 = name.split(' ').find_map(|w| w.parse().ok()).unwrap_or(0);
            let want = if n < count {
                Outcome::Kept
            } else {
                Outcome::LostRight
            };
            assert_eq!(
                o[k],
                want,
                "{name} in state {k}: {:?}",
                run.refs.iter().find(|r| r.name == name).unwrap().verdicts
            );
        }
    }
}
