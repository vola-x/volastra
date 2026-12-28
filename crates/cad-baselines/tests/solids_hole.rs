//! Hole: the volume a hole takes
//! worked out from the ISO tables and a 118 degree drill point, at depths
//! either side of where the point breaks through; counterbores, countersinks
//! and tapped holes; holes on shoulders, drafted, slanted and moved faces; a
//! sketch's places among construction geometry; the names of a counterbore's
//! rim across size changes; what a hole refuses and says.

mod common;

use cad_features::Built;
use cad_topo::Verdict;
use common::*;
use serde_json::{Value, json};
use std::f64::consts::PI;

fn tan31() -> f64 {
    31f64.to_radians().tan()
}

/// What a clearance or tap hole of radius `r` takes from a body `t` thick,
/// blind to `d` (to the drill point's shoulder, the point 118 degrees beyond
/// it) or through when `d >= t`.
fn bore(r: f64, d: f64, t: f64) -> f64 {
    let tip = r * tan31();
    if d >= t {
        PI * r * r * t
    } else if d + tip <= t {
        PI * r * r * (d + tip / 3.0)
    } else {
        // the point breaks through: the cone is cut off by the far face
        PI * r * r * d + PI * r * r * tip / 3.0 * (1.0 - (1.0 - (t - d) / tip).powi(3))
    }
}

fn hole(
    face: [f64; 3],
    points: Vec<[f64; 3]>,
    size: &str,
    kind: &str,
    depth: Option<f64>,
) -> Value {
    let mut h = json!({"id": "h1", "type": "hole", "face": face, "points": points, "size": size, "hole": kind});
    if let Some(d) = depth {
        h["depth"] = json!(d);
    }
    h
}

fn plate(t: f64) -> Vec<Value> {
    vec![
        sketch("s1", rect(1, 0.0, 0.0, 30.0, 20.0), xy()),
        extrude("e1", "s1", t),
    ]
}

fn with(mut f: Vec<Value>, h: Value) -> Vec<Value> {
    f.push(h);
    f
}

/// An M6 clearance hole (6.6 across, ISO 273 medium) blind to every depth up
/// to where the point breaks through the plate (10 thick: at 8.01716) and
/// past it: the removed volume is the bore and the point, the point cut off
/// by the far face, and then a through hole. Within a hair of breaking
/// through (a tenth of a micron of the point out of the far face) the
/// engine's volume is the formula's.
#[test]
fn a_blind_holes_volume_is_its_bore_and_its_drill_point_at_every_depth() {
    let r = 3.3;
    let reach = 10.0 - r * tan31();
    for d in [
        0.5,
        1.0,
        4.0,
        8.0,
        reach - 1e-4,
        reach,
        reach + 1e-4,
        8.5,
        9.0,
        9.999,
        10.0,
        10.001,
        14.0,
    ] {
        let b = built(with(
            plate(10.0),
            hole(
                [15.0, 10.0, 10.0],
                vec![[15.0, 10.0, 10.0]],
                "M6",
                "simple",
                Some(d),
            ),
        ))
        .bodies();
        assert!(valid(&b), "depth {d}");
        assert_close(
            &format!("depth {d}"),
            volume(&b),
            6000.0 - bore(r, d, 10.0),
            1e-9,
        );
    }
}

/// Through all, the ISO 273 clearance diameters for every fit: the standard's
/// figures for fine, medium and coarse, and each hole through a plate 10
/// thick takes pi (d/2)^2 10.
#[test]
fn clearance_holes_take_the_iso_273_diameters_for_each_fit() {
    let table: [(&str, [f64; 3]); 12] = [
        ("M3", [3.2, 3.4, 3.6]),
        ("M4", [4.3, 4.5, 4.8]),
        ("M5", [5.3, 5.5, 5.8]),
        ("M6", [6.4, 6.6, 7.0]),
        ("M8", [8.4, 9.0, 10.0]),
        ("M10", [10.5, 11.0, 12.0]),
        ("M12", [13.0, 13.5, 14.5]),
        ("M16", [17.0, 17.5, 18.5]),
        ("M20", [21.0, 22.0, 24.0]),
        ("M24", [25.0, 26.0, 28.0]),
        ("M30", [31.0, 33.0, 35.0]),
        ("M36", [37.0, 39.0, 42.0]),
    ];
    for (size, diameters) in table {
        for (fit, d) in ["close", "normal", "loose"].iter().zip(diameters) {
            let mut f = vec![
                sketch("s1", rect(1, 0.0, 0.0, 120.0, 120.0), xy()),
                extrude("e1", "s1", 10.0),
            ];
            let mut h = hole(
                [60.0, 60.0, 10.0],
                vec![[60.0, 60.0, 10.0]],
                size,
                "simple",
                None,
            );
            h["fit"] = json!(fit);
            f.push(h);
            let b = built(f).bodies();
            assert_close(
                &format!("{size} {fit}"),
                volume(&b),
                120.0 * 120.0 * 10.0 - PI * (d / 2.0).powi(2) * 10.0,
                1e-9,
            );
        }
    }
}

/// A counterbore (ISO 4762: M6 is 11 across and 6.4 deep over the 6.6
/// hole), a countersink (ISO 10642: M6 is 13.4 across at the surface, a 90
/// degree cone down to the hole) and a tapped hole (drilled at the tap size,
/// M5's 4.2) take the volumes of their parts.
#[test]
fn counterbores_countersinks_and_tapped_holes_take_the_volume_of_their_parts() {
    let t = 10.0;
    // counterbore, through all
    let b = built(with(
        plate(t),
        hole(
            [15.0, 10.0, 10.0],
            vec![[15.0, 10.0, 10.0]],
            "M6",
            "counterbore",
            None,
        ),
    ))
    .bodies();
    assert_close(
        "counterbore through",
        volume(&b),
        6000.0 - PI * (5.5 * 5.5 * 6.4 + 3.3 * 3.3 * (t - 6.4)),
        1e-9,
    );
    // counterbore, blind past its own depth: 8 deep, the point (1.98 more) still in the plate;
    // 9 deep, the point breaks through the far face and is cut off by it
    for d in [8.0, 9.0] {
        let b = built(with(
            plate(t),
            hole(
                [15.0, 10.0, 10.0],
                vec![[15.0, 10.0, 10.0]],
                "M6",
                "counterbore",
                Some(d),
            ),
        ))
        .bodies();
        let below = PI * 3.3 * 3.3 * (d - 6.4) + bore(3.3, d, t) - PI * 3.3 * 3.3 * d;
        assert_close(
            &format!("counterbore blind {d}"),
            volume(&b),
            6000.0 - PI * 5.5 * 5.5 * 6.4 - below,
            1e-9,
        );
    }
    // countersink, through all: the cone 3.4 deep from 13.4 to 6.6, then the bore
    let b = built(with(
        plate(t),
        hole(
            [15.0, 10.0, 10.0],
            vec![[15.0, 10.0, 10.0]],
            "M6",
            "countersink",
            None,
        ),
    ))
    .bodies();
    let cone = PI * 3.4 / 3.0 * (6.7 * 6.7 + 6.7 * 3.3 + 3.3 * 3.3);
    assert_close(
        "countersink through",
        volume(&b),
        6000.0 - cone - PI * 3.3 * 3.3 * (t - 3.4),
        1e-9,
    );
    // tapped M5: the tap drill 4.2, blind
    let b = built(with(
        plate(t),
        hole(
            [15.0, 10.0, 10.0],
            vec![[15.0, 10.0, 10.0]],
            "M5",
            "tapped",
            Some(6.0),
        ),
    ))
    .bodies();
    assert_close("tapped blind", volume(&b), 6000.0 - bore(2.1, 6.0, t), 1e-9);
    // a counterbore as deep as its hole leaves it nothing below, a shallower hole is no hole
    let why = refused(with(
        plate(t),
        hole(
            [15.0, 10.0, 10.0],
            vec![[15.0, 10.0, 10.0]],
            "M6",
            "counterbore",
            Some(6.399),
        ),
    ));
    assert!(why.contains("counterbore is deeper than the hole"), "{why}");
}

/// Holes in a sketch's points and circles' centres, in its order, with
/// construction geometry of every kind mixed in: the construction points and
/// circles are not places, lines and arcs are not places, and the volume is
/// the plate less a bore for each place.
#[test]
fn a_sketchs_places_are_its_points_and_circles_not_its_construction_geometry() {
    let mut curves = vec![];
    for k in 0..5 {
        curves.push(json!({"tag": 1 + k, "point": [3.0 + 5.0 * k as f64, 3.0]}));
    }
    for k in 0..3 {
        curves.push(circle(10 + k, [4.0 + 8.0 * k as f64, 12.0], 1.5));
    }
    curves.push(json!({"tag": 20, "point": [10.0, 17.0], "construction": true}));
    curves.push(json!({"tag": 21, "circle": [[20, 17], 2.0], "construction": true}));
    curves.push(line(22, [0.0, 8.0], [30.0, 8.0]));
    curves.push(json!({"tag": 23, "arc": [[15, 10], 6, 0, 180]}));
    let mut f = plate(10.0);
    f.push(sketch("s2", curves, at(10.0)));
    f.push(json!({"id": "h1", "type": "hole", "sketch": "s2", "size": "M3", "end": null}));
    // (a hole through all has no depth key; the JSON null is none)
    f.last_mut().unwrap().as_object_mut().unwrap().remove("end");
    let part = built(f);
    assert_close(
        "eight places",
        volume(&part.bodies()),
        6000.0 - 8.0 * PI * 1.7 * 1.7 * 10.0,
        1e-9,
    );
    // the same with a depth
    let mut f = plate(10.0);
    f.push(sketch(
        "s2",
        vec![
            json!({"tag": 1, "point": [8.0, 8.0]}),
            json!({"tag": 2, "point": [22.0, 8.0], "construction": true}),
            circle(3, [15.0, 14.0], 5.0),
        ],
        at(10.0),
    ));
    f.push(json!({"id": "h1", "type": "hole", "sketch": "s2", "size": "M3", "depth": 4.0}));
    assert_close(
        "two places",
        volume(&built(f).bodies()),
        6000.0 - 2.0 * bore(1.7, 4.0, 10.0),
        1e-9,
    );
}

/// A hole kept on a face goes with it: the plate made 12 thick, then 7, the
/// through hole follows the top face, a blind one starts from where the top
/// is (4 deep, whatever the plate), and neither is lost.
#[test]
fn a_hole_on_a_face_moves_with_the_face_when_the_plate_is_edited() {
    let state = |len: f64, depth: Option<f64>| {
        vec![
            sketch("s1", rect(1, 0.0, 0.0, 30.0, 20.0), xy()),
            extrude("e1", "s1", len),
            hole(
                [15.0, 10.0, len],
                vec![[15.0, 10.0, len]],
                "M6",
                "simple",
                depth,
            ),
        ]
    };
    let mut part = built(state(10.0, Some(4.0)));
    for len in [12.0, 7.0, 4.5, 10.0] {
        assert!(edit(&mut part, state(len, Some(4.0))).is_none(), "{len}");
        assert_close(
            &format!("blind, plate {len}"),
            volume(&part.bodies()),
            600.0 * len - bore(3.3, 4.0, len),
            1e-9,
        );
    }
    let mut part = built(state(10.0, None));
    for len in [12.0, 7.0, 3.0] {
        assert!(edit(&mut part, state(len, None)).is_none(), "{len}");
        assert_close(
            &format!("through, plate {len}"),
            volume(&part.bodies()),
            600.0 * len - PI * 3.3 * 3.3 * len,
            1e-9,
        );
    }
}

/// Holes on faces that are not a plain top: the shoulder of a turned shaft
/// (an annulus, its normal +y), the top of a block drafted in 8 degrees, and a
/// 45 degree face (the hole drilled square to it, so what it takes does not
/// depend on the slant).
#[test]
fn holes_on_a_shoulder_a_drafted_top_and_a_slanted_face_take_what_a_bore_takes() {
    // a stepped shaft: a disc 20 across 10 high under a 12 across 10 high
    let shaft = vec![
        sketch(
            "s1",
            poly(
                1,
                &[
                    [0.0, 0.0],
                    [20.0, 0.0],
                    [20.0, 10.0],
                    [12.0, 10.0],
                    [12.0, 20.0],
                    [0.0, 20.0],
                ],
            ),
            xy(),
        ),
        json!({"id": "r1", "type": "revolve", "profile": "s1", "op": "add", "axis": {"point": [0, 0, 0], "direction": [0, 1, 0]}, "angle": 360}),
    ];
    let both = hole(
        [16.0, 10.0, 0.0],
        vec![[16.0, 10.0, 0.0], [0.0, 10.0, 16.0]],
        "M3",
        "simple",
        None,
    );
    let b = built(with(shaft, both)).bodies();
    assert_close(
        "shoulder",
        volume(&b),
        PI * (400.0 * 10.0 + 144.0 * 10.0) - 2.0 * PI * 1.7 * 1.7 * 10.0,
        1e-9,
    );
    // a drafted block: 30 x 20 x 10, 8 degrees in
    let k = 8f64.to_radians().tan();
    let block = vec![
        sketch("s1", rect(1, 0.0, 0.0, 30.0, 20.0), xy()),
        json!({"id": "e1", "type": "extrude", "profile": "s1", "op": "add", "end": {"blind": 10}, "draft": {"angle": 8}}),
    ];
    let f = |z: f64| 600.0 * z - 50.0 * k * z * z + 4.0 * k * k * z.powi(3) / 3.0;
    let b = built(with(
        block,
        hole(
            [15.0, 10.0, 10.0],
            vec![[15.0, 10.0, 10.0]],
            "M5",
            "simple",
            Some(6.0),
        ),
    ))
    .bodies();
    assert_close(
        "drafted top",
        volume(&b),
        f(10.0) - bore(2.75, 6.0, 10.0),
        1e-9,
    );
    // a wedge 20 x 20 legs and 10 thick: its slanted face x + y = 20, holes square to it
    let wedge = vec![
        sketch("s1", poly(1, &[[0.0, 0.0], [20.0, 0.0], [0.0, 20.0]]), xy()),
        extrude("e1", "s1", 10.0),
    ];
    let two = hole(
        [10.0, 10.0, 5.0],
        vec![[10.0, 10.0, 5.0], [6.0, 14.0, 5.0]],
        "M3",
        "simple",
        Some(5.0),
    );
    let b = built(with(wedge.clone(), two)).bodies();
    assert_close(
        "slanted face",
        volume(&b),
        2000.0 - 2.0 * bore(1.7, 5.0, 100.0),
        1e-9,
    );
    let cb = hole(
        [10.0, 10.0, 5.0],
        vec![[10.0, 10.0, 5.0]],
        "M4",
        "counterbore",
        Some(8.0),
    );
    let b = built(with(wedge, cb)).bodies();
    let tip = 2.25 * tan31();
    assert_close(
        "counterbore on the slant",
        volume(&b),
        2000.0 - PI * (4.0 * 4.0 * 4.4 + 2.25 * 2.25 * (8.0 - 4.4 + tip / 3.0)),
        1e-9,
    );
}

/// A fillet on the rim of a counterbore follows it across changes of the
/// hole's size (M6, M8, M5, M6 again): the hole's walls and rim are named by
/// the place of the hole, so the fillet keeps the same edge, a Kept verdict
/// each time, and the volume is the plate less the counterbored hole less
/// what the round takes off the rim (2 pi times the moment of the corner
/// the round leaves out, Pappus).
#[test]
fn a_fillet_on_a_counterbores_rim_follows_it_across_size_changes() {
    // (size, counterbore diameter, counterbore depth, hole diameter)
    let sizes = [
        ("M6", 11.0, 6.4, 6.6),
        ("M8", 15.0, 8.6, 9.0),
        ("M5", 10.0, 5.4, 5.5),
        ("M6", 11.0, 6.4, 6.6),
    ];
    let r = 0.5;
    let state = |size: &str| {
        vec![
            sketch("s1", rect(1, 0.0, 0.0, 40.0, 40.0), xy()),
            extrude("e1", "s1", 15.0),
            hole(
                [20.0, 20.0, 15.0],
                vec![[20.0, 20.0, 15.0]],
                size,
                "counterbore",
                None,
            ),
            // the rim is the circle where the counterbore's wall meets the top
            json!({"id": "f1", "type": "fillet", "edges": [[20.0, 20.0 + 5.5, 15.0]], "radius": r}),
        ]
    };
    let mut part = built(state("M6"));
    for (k, (size, cb, depth, hole_d)) in sizes.iter().enumerate() {
        if k > 0 {
            assert!(
                edit(&mut part, state(size)).is_none(),
                "{size}: {:?}",
                part.failure("f1")
            );
        }
        let big = cb / 2.0;
        let small = hole_d / 2.0;
        let bore = PI * (big * big * depth + small * small * (15.0 - depth));
        // the material the round leaves out: the square r x r at the rim less the quarter disc
        let moment =
            (big + r / 2.0) * r * r - (big + r - 4.0 * r / (3.0 * PI)) * (PI * r * r / 4.0);
        let want = 40.0 * 40.0 * 15.0 - bore - 2.0 * PI * moment;
        assert_close(size, volume(&part.bodies()), want, 1e-9);
        // the pick is the rim itself every time
        let Some(Built::Solid { verdicts, .. }) =
            part.results.ok(part.ids["f1"]).map(|b| (**b).clone())
        else {
            panic!("built")
        };
        assert!(
            matches!(verdicts[..], [(_, Verdict::Kept(_))]),
            "{size}: {verdicts:?}"
        );
    }
}

/// What a hole cannot be is refused in a sentence: a size that is no ISO
/// metric size, a depth of nothing, a sketch with no places, a first place off
/// the body, a hole that takes nothing.
#[test]
fn a_hole_that_cannot_be_made_says_why() {
    let why = refused(with(
        plate(10.0),
        hole(
            [15.0, 10.0, 10.0],
            vec![[15.0, 10.0, 10.0]],
            "M7.5",
            "simple",
            None,
        ),
    ));
    assert!(why.contains("not an ISO metric size"), "{why}");
    let why = refused(with(
        plate(10.0),
        hole(
            [15.0, 10.0, 10.0],
            vec![[15.0, 10.0, 10.0]],
            "M6",
            "simple",
            Some(0.0),
        ),
    ));
    assert!(why.contains("needs a depth"), "{why}");
    let mut f = plate(10.0);
    f.push(sketch(
        "s2",
        vec![line(1, [1.0, 1.0], [5.0, 5.0])],
        at(10.0),
    ));
    f.push(json!({"id": "h1", "type": "hole", "sketch": "s2", "size": "M6"}));
    assert!(refused(f).contains("does not have any points"));
    let mut f = plate(10.0);
    f.push(sketch(
        "s2",
        vec![
            json!({"tag": 1, "point": [60.0, 10.0]}),
            json!({"tag": 2, "point": [10.0, 10.0]}),
        ],
        at(10.0),
    ));
    f.push(json!({"id": "h1", "type": "hole", "sketch": "s2", "size": "M6"}));
    assert!(refused(f).contains("No solid body is under the holes"));
    // a sketch 15 above the plate, holes 5 deep: they never reach it
    let mut f = plate(10.0);
    f.push(sketch(
        "s2",
        vec![json!({"tag": 1, "point": [10.0, 10.0]})],
        at(25.0),
    ));
    f.push(json!({"id": "h1", "type": "hole", "sketch": "s2", "size": "M6", "depth": 5.0}));
    assert!(refused(f).contains("do not reach the body"));
}
