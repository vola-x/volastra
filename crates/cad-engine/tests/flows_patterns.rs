//! Linear and Circular Pattern as the app drives them: the direction picked as
//! an axis, an edge, a sketch line or a face and
//! the axis as an axis, a round face or a line, the count and spacing
//! dragged, an instance skipped, the plate edited under the pattern so copies
//! fall off it, a count past the limit, Undo and Redo, a save and an open.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_protocol::sketch::Geometry;
use common::flows::*;
use common::*;
use serde_json::{Value, json};
use std::f64::consts::PI;

const ONE: f64 = 3.3 * 3.3 * PI * 10.0; // an M6 clearance hole through a plate 10 thick

fn pattern_plate(e: &mut Engine, label: &str) -> (DocId, String, String) {
    let doc = part(e, label);
    boss(e, doc, 0.0, 0.0, 80.0, 40.0, 10.0);
    let top = face_at(e, doc, [40.0, 20.0, 10.0]);
    let hole = create(
        e,
        doc,
        json!({"tool": "feature.hole", "version": 1, "inputs": {"positions": [{"object": "Part", "element": top, "at": [10.0, 20.0, 10.0]}]}, "options": {"size": "M6", "end": "through_all"}}),
    );
    (doc, hole, top)
}

fn linear(hole: &str, first: Value, second: Option<Value>, skip: Value) -> Value {
    let mut c = tool_call(
        "feature.linear_pattern",
        json!({"features": [{"object": hole}], "skip": skips(&skip, false)}),
        json!({}),
        json!({"of": "features"}),
    );
    pattern_way(&mut c, &first, ["direction", "spacing", "count"]);
    if let Some(v) = second {
        c["options"]["second"] = json!(true);
        pattern_way(&mut c, &v, ["direction2", "spacing2", "count2"]);
    }
    c
}

fn way(direction: Value, spacing: f64, count: u32) -> Value {
    json!({"direction": direction, "spacing": spacing, "count": count})
}

fn x_axis() -> Value {
    json!({"object": "X_Axis", "element": ""})
}

/// A direction said five ways gives one pattern: the X axis, one of the
/// plate's straight edges, a line in a sketch, and (the plane's normal or a face's)
/// the plate's end face along +x; the removed volume and its box are the same.
#[test]
fn the_direction_picked_as_an_axis_an_edge_a_sketch_line_or_a_face_is_one_pattern() {
    let mut e = Engine::new(0);
    let (doc, hole, _) = pattern_plate(&mut e, "Directions");
    let line = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![Geometry::Line {
            start: [0.0, -5.0],
            end: [4.0, -5.0],
        }],
    );
    let edge = edge_holding(&e, doc, [30.0, 0.0, 0.0]);
    let end = face_at(&e, doc, [80.0, 20.0, 5.0]);
    let picks = [
        ("axis", x_axis()),
        ("edge", json!({"object": "Part", "element": edge})),
        ("sketch line", json!({"object": line, "element": "Geo0"})),
        ("face", json!({"object": "Part", "element": end})),
        ("plane", json!({"object": "YZ_Plane", "element": ""})),
    ];
    begin(&mut e, doc, "Linear Pattern");
    let f = create(
        &mut e,
        doc,
        linear(&hole, way(x_axis(), 15.0, 3), None, json!([])),
    );
    for (what, pick) in picks {
        let r = update(
            &mut e,
            doc,
            &f,
            linear(&hole, way(pick, 15.0, 3), None, json!([])),
        );
        // copies go with the pick's sign: the edge and the line run along +x, the face and the plane's normal too
        assert_eq!(r["recompute"]["ok"], true, "{what}");
        let removed = bounds(&shape(&mut e, doc, &f, "removed"));
        assert!(
            near(removed[0][0], 25.0 - 3.3, 1e-4) && near(removed[1][0], 40.0 + 3.3, 1e-4),
            "{what}: {removed:?}"
        );
        let v = volume(&mut e, doc);
        assert!(near(v, 32000.0 - 3.0 * ONE, 1e-6), "{what}: {v}");
    }
    commit(&mut e, doc);
}

/// A circular pattern's axis picked as a post's round face, its flat top and
/// its rim, the Z axis, the Top Plane, and a line and a circle in a sketch:
/// the holes round the same line; the count, the angle, Equal Spacing and
/// the direction dragged.
#[test]
fn the_axis_of_a_circular_pattern_picked_as_a_round_face_an_axis_or_a_line() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Ring");
    // a flange 60 across and 8 thick with a post of radius 3 on its axis, 10 high
    let flange = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![Geometry::Circle {
            center: [0.0, 0.0],
            radius: 30.0,
        }],
    );
    create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": flange}]}, "params": {"distance": 8.0}, "options": {"end": "blind", "operation": "add"}}),
    );
    let top = face_at(&e, doc, [10.0, 10.0, 8.0]);
    let hole = create(
        &mut e,
        doc,
        json!({"tool": "feature.hole", "version": 1, "inputs": {"positions": [{"object": "Part", "element": top, "at": [20.0, 0.0, 8.0]}]}, "options": {"size": "M5", "end": "through_all"}}),
    );
    // a post of radius 3 standing on the flange's axis, and a vertical line in a sketch on the front plane
    let post_sketch = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![Geometry::Circle {
            center: [0.0, 0.0],
            radius: 3.0,
        }],
    );
    create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": post_sketch}]}, "params": {"distance": 18.0}, "options": {"end": "blind", "operation": "add"}}),
    );
    let post = face_at(&e, doc, [3.0, 0.0, 13.0]);
    let post_top = face_at(&e, doc, [1.0, 1.0, 18.0]);
    // off the seam, a straight edge at (3, 0)
    let rim = edge_holding(&e, doc, [0.0, 3.0, 18.0]);
    let line = sketch_of(
        &mut e,
        doc,
        "XZ",
        vec![Geometry::Line {
            start: [0.0, 0.0],
            end: [0.0, 10.0],
        }],
    );
    let one = PI * 2.75 * 2.75 * 8.0;
    let full = PI * 900.0 * 8.0 + PI * 9.0 * 10.0;
    let spec = |axis: Value, n: u32, extra: Value| {
        let mut s = json!({"tool": "feature.circular_pattern", "version": 1, "inputs": {"features": [{"object": hole}], "axis": [axis]}, "params": {"count": n}, "options": {"of": "features"}});
        // its angle signed the way it goes, its spacing, the copies left out
        let angle = extra["angle"].as_f64().unwrap_or(360.0);
        let reversed = extra["reversed"].as_bool().unwrap_or(false);
        if extra.get("angle").is_some() || reversed {
            s["params"]["angle"] = json!(if reversed { -angle } else { angle });
        }
        if let Some(equal) = extra.get("equal") {
            s["options"]["equal"] = equal.clone();
        }
        if let Some(skip) = extra.get("skip") {
            s["inputs"]["skip"] = skips(skip, true);
        }
        s
    };
    let z = json!({"object": "Z_Axis", "element": ""});
    begin(&mut e, doc, "Circular Pattern");
    let f = create(&mut e, doc, spec(z.clone(), 6, json!({})));
    // the same pattern whichever way the axis is said: the box of what it takes does not change
    let by_axis = bounds(&shape(&mut e, doc, &f, "removed"));
    for (what, pick) in [
        (
            "the post's round face",
            json!({"object": "Part", "element": post}),
        ),
        ("a sketch line", json!({"object": line, "element": "Geo0"})),
        // what it turns about besides: a flat face's normal through its centre, a circle's axis
        // (an edge's, a sketch's), a plane's normal
        (
            "the post's top",
            json!({"object": "Part", "element": post_top}),
        ),
        ("the post's rim", json!({"object": "Part", "element": rim})),
        (
            "the flange's circle",
            json!({"object": flange, "element": "Geo0"}),
        ),
        (
            "the Top Plane",
            json!({"object": "XY_Plane", "element": ""}),
        ),
    ] {
        update(&mut e, doc, &f, spec(pick, 6, json!({})));
        assert!(near(volume(&mut e, doc), full - 6.0 * one, 1e-6), "{what}");
        let b = bounds(&shape(&mut e, doc, &f, "removed"));
        assert!(
            (0..2).all(|i| (0..3).all(|k| near(b[i][k], by_axis[i][k], 1e-6))),
            "{what}: {b:?} for {by_axis:?}"
        );
    }
    update(&mut e, doc, &f, spec(z.clone(), 4, json!({})));
    assert!(near(volume(&mut e, doc), full - 4.0 * one, 1e-6));
    for n in [2u32, 3, 6, 10, 22] {
        update(&mut e, doc, &f, spec(z.clone(), n, json!({})));
        assert!(
            near(volume(&mut e, doc), full - f64::from(n) * one, 1e-6),
            "{n}"
        );
    }
    update(&mut e, doc, &f, spec(z.clone(), 4, json!({"angle": 90.0})));
    assert!(
        near(volume(&mut e, doc), full - 4.0 * one, 1e-6),
        "a quarter turn shared by four"
    );
    update(
        &mut e,
        doc,
        &f,
        spec(
            z.clone(),
            5,
            json!({"angle": 40.0, "equal": false, "reversed": true, "skip": [2]}),
        ),
    );
    assert!(
        near(volume(&mut e, doc), full - 4.0 * one, 1e-6),
        "five 40 apart, one skipped"
    );
    let b = bounds(&shape(&mut e, doc, &f, "removed"));
    assert!(b[0][1] < -15.0, "reversed turns toward -y: {b:?}");
    // past the limit: the failure says so and the part is without the pattern
    let why = failure(&mut e, doc, &f, spec(z.clone(), 10_001, json!({})));
    assert!(why.contains("at most 10000 instances"), "{why}");
    assert!(
        near(volume(&mut e, doc), full - one, 1e-6),
        "the part without the pattern"
    );
    let why = failure(&mut e, doc, &f, spec(z.clone(), 3, json!({"skip": [1, 2]})));
    assert!(why.contains("Every instance is skipped"), "{why}");
    let why = failure(&mut e, doc, &f, spec(z.clone(), 1, json!({})));
    assert!(why.contains("two or more"), "{why}");
    update(&mut e, doc, &f, spec(z, 6, json!({})));
    commit(&mut e, doc);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["params"]["count"], 6.0, "{got}");
    let before = volume(&mut e, doc);
    let (mut again, opened) = saved_and_opened(&mut e, doc, "ring-pattern");
    assert!(near(volume(&mut again, opened), before, 1e-9));
}

/// The plate under a pattern of holes made narrower: copies that fall wholly
/// off it take nothing, one half on it takes its half, the pattern stays well;
/// made wider they all come back. Undo returns each width.
#[test]
fn a_pattern_follows_the_plate_when_copies_fall_off_it() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Narrow");
    let sketch = rectangle(&mut e, doc, 0.0, 0.0, 80.0, 40.0);
    let spec = |len: f64| json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": len}, "options": {"end": "blind", "operation": "add"}});
    create(&mut e, doc, spec(10.0));
    let top = face_at(&e, doc, [40.0, 20.0, 10.0]);
    let hole = create(
        &mut e,
        doc,
        json!({"tool": "feature.hole", "version": 1, "inputs": {"positions": [{"object": "Part", "element": top, "at": [10.0, 20.0, 10.0]}]}, "options": {"size": "M6", "end": "through_all"}}),
    );
    let pattern = create(
        &mut e,
        doc,
        linear(&hole, way(x_axis(), 15.0, 5), None, json!([])),
    );
    assert!(near(volume(&mut e, doc), 32000.0 - 5.0 * ONE, 1e-6));
    // holes at 10, 25, 40, 55, 70; a plate 50 long takes the first three whole, the fourth not at all
    resize(&mut e, doc, &sketch, 0.0, 0.0, 50.0, 40.0);
    assert!(
        near(volume(&mut e, doc), 50.0 * 40.0 * 10.0 - 3.0 * ONE, 1e-6),
        "{}",
        volume(&mut e, doc)
    );
    assert_eq!(status_of(&tree(&mut e, doc), &pattern)["state"], "ok");
    // a plate 56 long: the fourth hole is cut by its end (centre 55, 1 inside)
    resize(&mut e, doc, &sketch, 0.0, 0.0, 56.0, 40.0);
    // the circle of radius 3.3 less the segment a chord 1 from its centre cuts off outside the plate
    let (r, d) = (3.3f64, 1.0f64);
    let inside = PI * r * r - (r * r * (d / r).acos() - d * (r * r - d * d).sqrt());
    assert!(
        near(
            volume(&mut e, doc),
            56.0 * 40.0 * 10.0 - 3.0 * ONE - 10.0 * inside,
            1e-6
        ),
        "{}",
        volume(&mut e, doc)
    );
    resize(&mut e, doc, &sketch, 0.0, 0.0, 80.0, 40.0);
    assert!(near(volume(&mut e, doc), 32000.0 - 5.0 * ONE, 1e-6));
    // Undo steps back through the widths
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(near(
        volume(&mut e, doc),
        56.0 * 40.0 * 10.0 - 3.0 * ONE - 10.0 * inside,
        1e-6
    ));
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(near(
        volume(&mut e, doc),
        50.0 * 40.0 * 10.0 - 3.0 * ONE,
        1e-6
    ));
}

/// The spacing of a row of four M6 holes dragged through where they meet:
/// 5e-5 into each other, 2e-5 apart (within the booleans' fuzzy value,
/// FreeCAD's: ten times the size times 1e-7) and touching. Every hole is
/// cut each time, the plate losing four holes less what they share; at the
/// engine's old fuzzy value, a tenth of FreeCAD's, the copies 5e-5 into
/// each other were cut as the first alone and the pattern said ok.
#[test]
fn a_row_of_holes_dragged_through_where_they_meet_cuts_every_hole() {
    let mut e = Engine::new(0);
    let (doc, hole, _) = pattern_plate(&mut e, "Meeting");
    begin(&mut e, doc, "Linear Pattern");
    let f = create(
        &mut e,
        doc,
        linear(&hole, way(x_axis(), 7.0, 4), None, json!([])),
    );
    assert!(near(volume(&mut e, doc), 32000.0 - 4.0 * ONE, 1e-6));
    let lens = |d: f64| {
        let r: f64 = 3.3;
        if d >= 2.0 * r {
            0.0
        } else {
            2.0 * r * r * (d / (2.0 * r)).acos() - d / 2.0 * (4.0 * r * r - d * d).sqrt()
        }
    };
    for spacing in [6.59995, 6.60002, 6.6, 6.5] {
        update(
            &mut e,
            doc,
            &f,
            linear(&hole, way(x_axis(), spacing, 4), None, json!([])),
        );
        let want = 32000.0 - 4.0 * ONE + 3.0 * 10.0 * lens(spacing);
        let got = volume(&mut e, doc);
        assert!(near(got, want, 1e-3), "{spacing}: {got} against {want}");
    }
    commit(&mut e, doc);
}

/// A pattern of a hole made into a second direction, an instance skipped,
/// saved and opened: the specs read back, the volume the same, every body
/// of a pattern of bodies named apart.
#[test]
fn a_grid_with_a_skip_and_a_row_of_bodies_save_and_open_as_they_were() {
    let mut e = Engine::new(0);
    let (doc, hole, _) = pattern_plate(&mut e, "Grid");
    let f = create(
        &mut e,
        doc,
        linear(
            &hole,
            way(x_axis(), 15.0, 4),
            Some(way(json!({"object": "Y_Axis", "element": ""}), 8.0, 3)),
            json!([[1, 1]]),
        ),
    );
    assert!(near(volume(&mut e, doc), 32000.0 - 11.0 * ONE, 1e-6));
    // a body of its own beside the plate, in a row of five
    let pin = boss(&mut e, doc, 100.0, 0.0, 6.0, 6.0, 4.0);
    let row = create(
        &mut e,
        doc,
        tool_call(
            "feature.linear_pattern",
            json!({"bodies": [{"object": pin}], "direction": [x_axis()]}),
            json!({"spacing": 10.0, "count": 5}),
            json!({"of": "bodies"}),
        ),
    );
    let names: Vec<(String, String)> = bodies(&mut e, doc);
    assert_eq!(names.len(), 6, "{names:?}");
    let mut ids: Vec<&String> = names.iter().map(|(_, id)| id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 6, "a name each");
    let made = (volume_of(&mut e, doc, 0), volume_of(&mut e, doc, 3));
    let specs: Vec<Value> = [&f, &row]
        .iter()
        .map(|x| call(&mut e, "feature.get", json!({"doc": doc, "feature": x}))["call"].clone())
        .collect();
    let (mut again, opened) = saved_and_opened(&mut e, doc, "grid");
    assert_eq!(bodies(&mut again, opened).len(), 6);
    assert!(
        near(volume_of(&mut again, opened, 0), made.0, 1e-9)
            && near(volume_of(&mut again, opened, 3), made.1, 1e-9)
    );
    for (x, want) in [&f, &row].iter().zip(&specs) {
        let got = call(
            &mut again,
            "feature.get",
            json!({"doc": opened, "feature": x}),
        );
        assert_eq!(&got["call"], want, "{x}");
    }
}

/// A Combine given every copy of a pattern, each by itself, when the
/// pattern's count goes down: it adds the copies there still are, and when
/// the count comes back up, those again. One that left a copy out says that
/// copies it takes no longer exist.
#[test]
fn a_combine_of_every_copy_follows_a_pattern_made_shorter() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Hub");
    // a bar 100 long, a block standing on its end, and the block's row of six
    let bar = boss(&mut e, doc, 0.0, 0.0, 100.0, 10.0, 5.0);
    let block = boss(&mut e, doc, 0.0, 0.0, 4.0, 10.0, 8.0);
    let row = |n: u32| {
        tool_call(
            "feature.linear_pattern",
            json!({"bodies": [{"object": block}], "direction": [x_axis()]}),
            json!({"spacing": 10.0, "count": n}),
            json!({"of": "bodies"}),
        )
    };
    let pattern = create(&mut e, doc, row(6));
    let copies: Vec<String> = bodies(&mut e, doc)
        .into_iter()
        .map(|(_, id)| id)
        .filter(|id| id.contains('#'))
        .collect();
    assert_eq!(copies.len(), 5, "{copies:?}");
    let combine = |of: &[String]| {
        tool_call(
            "feature.combine",
            json!({"main": [{"object": bar}], "bodies": wholes(of)}),
            json!({}),
            json!({"combine": "add"}),
        )
    };
    // each copy adds the 3 it stands above the bar
    let with = |n: u32| 100.0 * 10.0 * 5.0 + f64::from(n) * 4.0 * 10.0 * 3.0;
    let all = create(&mut e, doc, combine(&copies));
    assert!(near(volume_of(&mut e, doc, 0), with(5), 1e-6));
    for (count, made) in [(3, 2), (6, 5)] {
        update(&mut e, doc, &pattern, row(count));
        let t = tree(&mut e, doc);
        assert_eq!(status_of(&t, &all)["state"], "ok", "{count}: {t}");
        assert_eq!(bodies(&mut e, doc).len(), 2, "the bar and the block");
        assert!(near(volume_of(&mut e, doc, 0), with(made), 1e-6), "{count}");
    }
    // a copy left out of it: which it should take is no longer plain
    update(&mut e, doc, &all, combine(&copies[1..]));
    let said = failure(&mut e, doc, &pattern, row(3));
    assert!(said.starts_with("3 of the pattern copies"), "{said}");
}
