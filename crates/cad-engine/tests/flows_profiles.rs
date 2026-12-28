//! The profile gaps as the app drives them: an
//! extrude of regions picked one at a time, of a mirror image's face, a drafted extrude dragged to where its hole closes, an
//! end offset dragged to the whole way and past the face, a mirror's plane
//! dragged across a body, a chamfer's angle dragged to the limit.

mod common;

use cad_engine::Engine;
use cad_protocol::sketch::Geometry;
use common::flows::*;
use common::*;
use serde_json::{Value, json};
use std::f64::consts::PI;

fn lens(r: f64, d: f64) -> f64 {
    2.0 * r * r * (d / (2.0 * r)).acos() - d / 2.0 * (4.0 * r * r - d * d).sqrt()
}

fn circle(x: f64, y: f64, r: f64) -> Geometry {
    Geometry::Circle {
        center: [x, y],
        radius: r,
    }
}

fn extrude_spec(profile: Value, op: &str, length: f64) -> Value {
    decided(
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": profile_picks(&profile)}, "params": {"distance": length}, "options": {"end": "blind", "operation": op}}),
    )
}

/// The Extrude tool on three circles' regions, picked one at a time and
/// unpicked: the lens of two, then the middle added, then a petal; each
/// build's volume is the regions' sum worked out, a point on no region fails
/// saying so and the session goes on.
#[test]
fn an_extrude_of_regions_follows_each_region_picked_and_unpicked() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Regions");
    let sketch = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![
            circle(0.0, 0.0, 10.0),
            circle(12.0, 0.0, 10.0),
            circle(6.0, 10.0, 10.0),
        ],
    );
    let spec = |regions: Value| {
        extrude_spec(
            json!({"from": "sketch", "sketch": sketch, "regions": regions}),
            "add",
            5.0,
        )
    };
    let d_ac = 6f64.hypot(10.0);
    let lens_ab = lens(10.0, 12.0);
    begin(&mut e, doc, "Boss-Extrude");
    let f = create(&mut e, doc, spec(json!([[6.0, -6.0]])));
    let v = |e: &mut Engine| volume(e, doc);
    let ab_only = v(&mut e) / 5.0;
    assert!(
        ab_only < lens_ab && ab_only > 0.5 * lens_ab,
        "the lens of a and b less the middle: {ab_only}"
    );
    update(&mut e, doc, &f, spec(json!([[6.0, -6.0], [6.0, 3.0]])));
    assert!(
        near(v(&mut e) / 5.0, lens_ab, 1e-9),
        "the lens and the middle make the lens of a and b"
    );
    update(&mut e, doc, &f, spec(json!([[6.0, 3.0]])));
    let middle = v(&mut e) / 5.0;
    assert!(near(middle + ab_only, lens_ab, 1e-9));
    // the three lenses and the middle: the pairs' union, by inclusion and exclusion
    update(
        &mut e,
        doc,
        &f,
        spec(json!([[6.0, -6.0], [-1.0, 8.0], [13.0, 8.0], [6.0, 3.0]])),
    );
    let pairs = v(&mut e) / 5.0;
    assert!(
        near(pairs, 2.0 * lens(10.0, d_ac) + lens_ab - middle * 2.0, 1e-6),
        "{pairs}"
    );
    // a point on no region
    let why = failure(&mut e, doc, &f, spec(json!([[50.0, 50.0]])));
    assert!(why.contains("no longer closed"), "{why}");
    update(
        &mut e,
        doc,
        &f,
        spec(json!([[-6.0, -2.0], [18.0, -2.0], [6.0, 18.0]])),
    );
    let r = shape(&mut e, doc, &f, "tool");
    assert!(faces(&r) > 12, "three petals: {} faces", faces(&r));
    // all seven regions are one solid, the three circles' union
    update(
        &mut e,
        doc,
        &f,
        spec(json!([
            [-6.0, -2.0],
            [18.0, -2.0],
            [6.0, 18.0],
            [6.0, -6.0],
            [-1.0, 8.0],
            [13.0, 8.0],
            [6.0, 3.0]
        ])),
    );
    let all = v(&mut e) / 5.0;
    let union = 3.0 * PI * 100.0 - lens_ab - 2.0 * lens(10.0, d_ac) + middle;
    assert!(near(all, union, 1e-6), "{all} {union}");
    commit(&mut e, doc);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(
        got["call"]["inputs"]["profile"].as_array().unwrap().len(),
        7,
        "{got}"
    );
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(bodies(&mut e, doc).is_empty());
}

/// The face of a mirror image as the profile: it stands out of the image,
/// not into it, whichever way the image was made: added
/// and dragged longer and shorter, cut back into it, and as a body of its own.
#[test]
fn an_extrude_from_a_mirror_images_face_stands_out_of_the_image() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Image");
    let block = boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    create(
        &mut e,
        doc,
        json!({"tool": "feature.mirror", "version": 1, "inputs": {"bodies": [{"object": block}], "plane": [{"object": "YZ_Plane", "element": ""}]}, "options": {"of": "bodies", "merge": false}}),
    );
    // the plane x = 0 touches the block: merge off keeps the image apart, the image at x -20..0
    let top = face_at(&e, doc, [-10.0, 5.0, 5.0]);
    let profile = json!({"from": "face", "object": "Part", "element": top});
    begin(&mut e, doc, "Boss-Extrude");
    let f = create(&mut e, doc, extrude_spec(profile.clone(), "add", 3.0));
    for len in [3.0, 7.5, 1.0, 4.0] {
        update(&mut e, doc, &f, extrude_spec(profile.clone(), "add", len));
        let t = bounds(&shape(&mut e, doc, &f, "tool"));
        assert!(
            near(t[0][2], 5.0, 1e-9) && near(t[1][2], 5.0 + len, 1e-9),
            "{len}: {t:?}"
        );
        assert!(
            near(t[0][0], -20.0, 1e-9) && near(t[1][0], 0.0, 1e-9),
            "{t:?}"
        );
        assert!(
            near(volume(&mut e, doc), 2000.0 + 200.0 * len, 1e-6),
            "{len}"
        );
    }
    // cut back into the image: what it takes is the slab under the face
    update(&mut e, doc, &f, extrude_spec(profile.clone(), "cut", -2.0));
    let r = bounds(&shape(&mut e, doc, &f, "removed"));
    assert!(
        near(r[0][2], 3.0, 1e-9) && near(r[1][2], 5.0, 1e-9) && near(r[1][0], 0.0, 1e-9),
        "{r:?}"
    );
    assert!(near(volume(&mut e, doc), 2000.0 - 400.0, 1e-6));
    // auto from the face going out adds
    let r = update(&mut e, doc, &f, extrude_spec(profile.clone(), "auto", 2.0));
    assert_eq!(r["operation"], "add", "{r}");
    commit(&mut e, doc);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert!(
        got["call"]["inputs"]["profile"][0]["element"]
            .as_str()
            .is_some_and(|e| e.starts_with("Face")),
        "a face: {got}"
    );
}

/// A drafted extrude's angle dragged about on a ring (outer 10, hole 6, 4
/// long): every step is the frustum worked out, in up to a hair short of
/// where the hole grows as wide as the outline (26.57 degrees) and out to
/// where the hole is a tenth of what it was; the angle that closes the hole
/// fails saying the draft does not fit, nothing is built, and the session
/// goes on from there.
#[test]
fn a_drafted_extrude_dragged_until_its_hole_closes_fails_and_recovers() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Ring");
    let ring = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![circle(0.0, 0.0, 10.0), circle(0.0, 0.0, 6.0)],
    );
    let spec = |a: f64, out: bool| {
        let mut s = extrude_spec(json!({"from": "sketch", "sketch": ring}), "add", 4.0);
        s["options"]["draft"] = json!(true);
        s["params"]["draft"] = json!(a);
        s["options"]["draft_outward"] = json!(out);
        s
    };
    let cone = |r0: f64, r1: f64| PI * 4.0 / 3.0 * (r0 * r0 + r0 * r1 + r1 * r1);
    let want = |a: f64, out: bool| {
        let d = 4.0 * f64::to_radians(a).tan();
        if out {
            cone(10.0, 10.0 + d) - cone(6.0, 6.0 - d)
        } else {
            cone(10.0, 10.0 - d) - cone(6.0, 6.0 + d)
        }
    };
    begin(&mut e, doc, "Boss-Extrude");
    let f = create(&mut e, doc, spec(5.0, false));
    // in to 26 degrees the wall is 0.05 thick at the top; out to 52, the hole 6 less 5.12
    for (a, out) in [
        (5.0, false),
        (20.0, false),
        (25.0, false),
        (26.0, false),
        (8.0, true),
        (30.0, true),
        (52.0, true),
    ] {
        update(&mut e, doc, &f, spec(a, out));
        let got = volume(&mut e, doc);
        assert!(
            near(got, want(a, out), 1e-6),
            "{a} out {out}: {got} against {}",
            want(a, out)
        );
    }
    // 60 degrees out over 4 takes 6.93 off the hole's 6
    let why = failure(&mut e, doc, &f, spec(60.0, true));
    assert!(why.contains("too steep for this profile"), "{why}");
    assert!(bodies(&mut e, doc).is_empty(), "nothing built");
    // in, the hole grows as wide as the outline at 26.57 degrees and past
    // it after: refused in words, never a solid of the ring turned inside
    // out (FreeCAD builds one, valid to its checker)
    for a in [26.565051177077994, 29.74, 35.0] {
        let why = failure(&mut e, doc, &f, spec(a, false));
        assert!(why.contains("as wide as the outline"), "{a}: {why}");
        assert!(bodies(&mut e, doc).is_empty(), "{a}: nothing built");
    }
    update(&mut e, doc, &f, spec(20.0, true));
    assert!(near(volume(&mut e, doc), want(20.0, true), 1e-6));
    commit(&mut e, doc);
}

/// An end offset from a face above, the offset dragged from nothing to a
/// thousandth short of the whole way, past it, the whole way (refused), and
/// the direction of the pick reversed: the tool reaches the face moved, the
/// boss is 6 x 4 times that far.
#[test]
fn an_offset_end_dragged_from_the_face_to_the_whole_way_and_past_it() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Offset");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    // a second block of its own, moved to 20 above the plane the profile is on: its underside is the face to end at
    let upper = boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    create(
        &mut e,
        doc,
        json!({"tool": "feature.move_bodies", "version": 1, "inputs": {"bodies": [{"object": upper}]}, "params": {"dx": 0.0, "dy": 0.0, "dz": 20.0}, "options": {"how": "translate"}}),
    );
    let underside = face_at(&e, doc, [10.0, 5.0, 20.0]);
    // the profile, 6 x 4 on the base plane, is swept up from z = 0 through the first block
    let sketch = rectangle(&mut e, doc, 5.0, 2.0, 6.0, 4.0);
    let spec = |d: f64, past: bool| json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}], "end_face": [{"object": "Part", "element": underside}]}, "params": {"offset": d}, "options": {"end": "offset_from_surface", "offset_past": past, "operation": "add", "merge": false}});
    begin(&mut e, doc, "Boss-Extrude");
    let f = create(&mut e, doc, spec(2.0, false));
    // from z = 0 to the face at 20, moved by d toward the profile (or past the face away from it)
    for (d, past) in [
        (0.0, false),
        (0.001, false),
        (7.5, false),
        (19.998, false),
        (0.001, true),
        (4.0, true),
    ] {
        update(&mut e, doc, &f, spec(d, past));
        let t = bounds(&shape(&mut e, doc, &f, "tool"));
        let end = if past { 20.0 + d } else { 20.0 - d };
        assert!(
            near(t[0][2], 0.0, 1e-9) && near(t[1][2], end, 1e-6),
            "{d} past {past}: {t:?}"
        );
    }
    let why = failure(&mut e, doc, &f, spec(20.0, false));
    assert!(
        why.contains("is behind the profile") || why.contains("nothing would be left"),
        "{why}"
    );
    let why = failure(&mut e, doc, &f, spec(25.0, false));
    assert!(why.len() > 12, "{why}");
    update(&mut e, doc, &f, spec(3.0, false));
    commit(&mut e, doc);
}

/// An end at a bore's wall, the profile inside the bore: a tube 20 and 10
/// across its walls, 30 long, a 4 x 4 profile on the plane through its
/// axis swept toward the wall, the end dragged from the wall itself to 5
/// short of it and 5 past it. Each build reaches the wall moved (its
/// middle at x = 10 less the offset, or more past it), and the boss lies
/// in the bore (the end was refused as not closing
/// the profile off, the wall carried on round the far side of the bore).
#[test]
fn an_offset_end_at_a_bores_wall_round_the_profile_is_dragged_short_and_past() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Bore");
    let tube = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![circle(0.0, 0.0, 20.0), circle(0.0, 0.0, 10.0)],
    );
    create(
        &mut e,
        doc,
        extrude_spec(json!({"from": "sketch", "sketch": tube}), "add", 30.0),
    );
    let wall = face_at(&e, doc, [10.0, 0.0, 15.0]);
    let profile = sketch_of(&mut e, doc, "YZ", rect(-2.0, 13.0, 4.0, 4.0));
    let spec = |end: Value| {
        json!(with_end(
            json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": profile}]}, "options": {"operation": "add", "merge": false}}),
            &end
        ))
    };
    let at_wall = |d: f64, past: bool| json!({"end": "offset_from_surface", "face": {"object": "Part", "element": wall}, "offset": d, "past": past});
    begin(&mut e, doc, "Boss-Extrude");
    let f = create(
        &mut e,
        doc,
        spec(json!({"end": "up_to_surface", "face": {"object": "Part", "element": wall}})),
    );
    // the tool's mesh (0.05 deflection) lies within a hundredth of the wall
    let t = bounds(&shape(&mut e, doc, &f, "tool"));
    assert!(near(t[1][0], 10.0, 0.01), "up to the wall: {t:?}");
    for (d, past) in [(1.0, false), (5.0, false), (1.0, true), (5.0, true)] {
        update(&mut e, doc, &f, spec(at_wall(d, past)));
        let want = if past { 10.0 + d } else { 10.0 - d };
        let t = bounds(&shape(&mut e, doc, &f, "tool"));
        assert!(
            near(t[0][0], 0.0, 1e-9) && near(t[1][0], want, 0.01),
            "{d} past {past}: {t:?}"
        );
    }
    commit(&mut e, doc);
    assert_eq!(bodies(&mut e, doc).len(), 2, "the tube and the boss");
}

/// A chamfer by a distance and an angle with the angle dragged from a
/// hundredth of a degree to 89.9: the volume off is half the legs times the
/// edge at every step; 90 and over fail with a sentence and the session
/// goes on.
#[test]
fn a_chamfers_angle_dragged_to_the_limit_follows_and_the_limit_fails_in_words() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Chamfer");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let edge = edge_holding(&e, doc, [10.0, 0.0, 5.0]);
    let spec = |size: f64, angle: f64| json!({"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"size": size, "angle": angle}, "options": {"type": "chamfer", "chamfer_type": "angle"}});
    begin(&mut e, doc, "Chamfer");
    let f = create(&mut e, doc, spec(1.0, 45.0));
    for (size, angle) in [
        (4.0, 0.01),
        (4.0, 5.0),
        (3.0, 30.0),
        (1.0, 60.0),
        (0.2, 85.0),
        (0.005, 89.9),
        (2.0, 45.0),
    ] {
        update(&mut e, doc, &f, spec(size, angle));
        let want = 1000.0 - 0.5 * size * size * f64::to_radians(angle).tan() * 20.0;
        assert!(near(volume(&mut e, doc), want, 1e-9), "{size} at {angle}");
    }
    for angle in [90.0, 120.0] {
        let r = e.handle(
            "feature.update",
            json!({"doc": doc, "feature": f, "call": spec(1.0, angle)}),
        );
        match r {
            Err(err) => assert!(err.message.contains("90"), "{}", err.message),
            Ok((v, _)) => {
                assert_eq!(v["recompute"]["ok"], false, "{angle} built");
                assert!(
                    text_of(&v["recompute"]["failures"][0]["message"])
                        .unwrap()
                        .len()
                        > 8
                );
            }
        }
    }
    let why = failure(&mut e, doc, &f, spec(4.0, 80.0));
    assert!(why.contains("does not fit"), "{why}");
    update(&mut e, doc, &f, spec(1.5, 30.0));
    commit(&mut e, doc);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["params"]["angle"], 30.0, "{got}");
    assert!(got["call"]["params"].get("second").is_none(), "{got}");
}

/// A mirror of two bodies with its plane dragged across them, picked as the
/// flat faces there are (the base plane, then each side of each body): apart
/// every body has an image of its own; where a side is the plane the image
/// of its body stands against it and merges into it. Four boxes' worth of
/// volume at every step, each body where the plane puts it, a name each.
#[test]
fn a_mirrors_plane_dragged_across_the_bodies_makes_images_merge_or_stay_apart() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Mirror");
    let a = boss(&mut e, doc, 5.0, 0.0, 10.0, 10.0, 5.0);
    let b = boss(&mut e, doc, 30.0, 0.0, 10.0, 10.0, 5.0);
    let side =
        |e: &Engine, x: f64| json!({"object": "Part", "element": face_at(e, doc, [x, 5.0, 2.5])});
    let planes = [
        // the plane, and (centre x, volume) of each body it leaves, by centre
        (
            json!({"object": "YZ_Plane", "element": ""}),
            vec![(-35.0, 500.0), (-10.0, 500.0), (10.0, 500.0), (35.0, 500.0)],
        ),
        (
            side(&e, 5.0),
            vec![(-25.0, 500.0), (5.0, 1000.0), (35.0, 500.0)],
        ),
        (
            side(&e, 15.0),
            vec![(-5.0, 500.0), (15.0, 1000.0), (35.0, 500.0)],
        ),
        (
            side(&e, 30.0),
            vec![(10.0, 500.0), (30.0, 1000.0), (50.0, 500.0)],
        ),
        (
            side(&e, 40.0),
            vec![(10.0, 500.0), (40.0, 1000.0), (70.0, 500.0)],
        ),
        (
            json!({"object": "YZ_Plane", "element": ""}),
            vec![(-35.0, 500.0), (-10.0, 500.0), (10.0, 500.0), (35.0, 500.0)],
        ),
    ];
    let mirror = |plane: &Value, merge: bool| json!({"tool": "feature.mirror", "version": 1, "inputs": {"bodies": [{"object": a}, {"object": b}], "plane": [plane]}, "options": {"of": "bodies", "merge": merge}});
    begin(&mut e, doc, "Mirror");
    let f = create(&mut e, doc, mirror(&planes[0].0, true));
    for (k, (plane, want)) in planes.iter().enumerate() {
        if k > 0 {
            update(&mut e, doc, &f, mirror(plane, true));
        }
        let now = bodies(&mut e, doc);
        let mut ids: Vec<_> = now.iter().map(|(_, id)| id.clone()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), now.len(), "step {k}: a name each: {now:?}");
        let m = call(&mut e, "part.mass_properties", json!({"doc": doc}));
        let mut got: Vec<(f64, f64)> = m["bodies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| {
                (
                    b["centre"][0].as_f64().unwrap(),
                    b["volume"].as_f64().unwrap(),
                )
            })
            .collect();
        got.sort_by(|p, q| p.0.total_cmp(&q.0));
        assert_eq!(got.len(), want.len(), "step {k}: {got:?}");
        for ((c, v), (wc, wv)) in got.iter().zip(want) {
            assert!(
                near(*c, *wc, 1e-6) && near(*v, *wv, 1e-6),
                "step {k}: {got:?} against {want:?}"
            );
        }
        assert!(
            near(volume(&mut e, doc), 2000.0, 1e-6),
            "step {k}: no volume lost or made"
        );
    }
    // merge off keeps every image apart wherever the plane is
    update(&mut e, doc, &f, mirror(&planes[2].0, false));
    assert_eq!(bodies(&mut e, doc).len(), 4);
    commit(&mut e, doc);
    let before = bodies(&mut e, doc);
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(bodies(&mut e, doc).len(), 2);
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert_eq!(bodies(&mut e, doc), before);
}

/// The Cut-Extrude tool on a sketch of two circles that cross, no region
/// picked, its end dragged from flush with both faces of the plate to past
/// it, Mid Plane and Through All: the plate loses the circles' union at
/// every step; Add made of the same sketch is one solid of the union, and
/// undo and redo give each back (the profile was the
/// circles' two overlapping discs, so the cut was refused as not a valid
/// solid or took one circle, and the add was two solids counting the lens
/// twice).
#[test]
fn a_cut_by_a_sketch_of_circles_that_cross_takes_their_union_as_it_is_dragged() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Crossing");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let sketch = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![circle(7.0, 5.0, 3.0), circle(11.0, 5.0, 3.0)],
    );
    let union = 2.0 * PI * 9.0 - lens(3.0, 4.0);
    let spec = |op: &str, end: Value| {
        json!(with_end(
            json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "options": {"operation": op}}),
            &end
        ))
    };
    begin(&mut e, doc, "Cut-Extrude");
    let f = create(
        &mut e,
        doc,
        spec("cut", json!({"end": "blind", "length": 5.0})),
    );
    for end in [
        json!({"end": "blind", "length": 5.0}),
        json!({"end": "blind", "length": 6.5}),
        json!({"end": "mid_plane", "length": 12.0}),
        json!({"end": "through_all"}),
    ] {
        update(&mut e, doc, &f, spec("cut", end.clone()));
        let left = volume(&mut e, doc);
        assert!(
            near(left, 1000.0 - 5.0 * union, 1e-6),
            "{end}: {left} left, the union's cut leaves {}",
            1000.0 - 5.0 * union
        );
    }
    commit(&mut e, doc);
    let cut = volume(&mut e, doc);
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(near(volume(&mut e, doc), 1000.0, 1e-6));
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert!(near(volume(&mut e, doc), cut, 1e-9));
    // the same circles added as a body of their own: one solid, the union
    begin(&mut e, doc, "Boss-Extrude");
    let added = create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": -4.0}, "options": {"end": "blind", "operation": "add", "merge": false}}),
    );
    let made = shape(&mut e, doc, &added, "tool");
    assert_eq!(
        faces(&made),
        4,
        "one solid: two arcs' walls, a top and a bottom"
    );
    assert!(near(volume(&mut e, doc) - cut, 4.0 * union, 1e-6));
    commit(&mut e, doc);
}

/// A plate 60 x 40 x 10 with a hole of M10 bores (11 across) at `xs` along
/// its middle, through all, mirrored about the plane x = 0: the bore's radius
/// and the volume the plate is left with after the mirror.
fn mirrored_bores(xs: &[f64]) -> (f64, f64) {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Bores");
    boss(&mut e, doc, -30.0, 0.0, 60.0, 40.0, 10.0);
    let top = face_at(&e, doc, [0.0, 20.0, 10.0]);
    let hole = |points: Value| json!({"tool": "feature.hole", "version": 1, "inputs": {"positions": places(&json!({"object": "Part", "element": top}), &points)}, "options": {"hole": "simple", "size": "M10", "end": "through_all"}});
    begin(&mut e, doc, "Hole");
    let h = create(&mut e, doc, hole(json!([[0.0, 20.0, 10.0]])));
    // the bore's radius, from what one takes of the plate
    let r = ((24000.0 - volume(&mut e, doc)) / (10.0 * PI)).sqrt();
    let points: Vec<Value> = xs.iter().map(|x| json!([x, 20.0, 10.0])).collect();
    update(&mut e, doc, &h, hole(Value::Array(points)));
    commit(&mut e, doc);
    begin(&mut e, doc, "Mirror");
    create(
        &mut e,
        doc,
        json!({"tool": "feature.mirror", "version": 1, "inputs": {"features": [{"object": h}], "plane": [{"object": "YZ_Plane", "element": ""}]}, "options": {"of": "features"}}),
    );
    let left = volume(&mut e, doc);
    commit(&mut e, doc);
    (r, left)
}

/// Bores 14 apart on one side of the plane, their images across it: the two
/// nearest overlap each other (2 apart) and the other two stand alone, so the
/// plate loses a pair's union and two bores.
#[test]
fn a_mirror_of_a_hole_whose_images_overlap_each_other_takes_their_union() {
    let (r, left) = mirrored_bores(&[-15.0, -1.0]);
    assert!(near(r, 5.5, 1e-9), "{r}");
    let taken = 2.0 * PI * r * r + (2.0 * PI * r * r - lens(r, 2.0));
    assert!(
        near(left, 24000.0 - 10.0 * taken, 1e-6),
        "{left} against {}",
        24000.0 - 10.0 * taken
    );
}

/// Two bores 6 apart (overlapping) with the plane through the second: the
/// image of that bore is the bore itself, and the image of the first overlaps
/// both: three bores in a row, the plate loses their union (the kernel fuses the images' compound before it cuts; the engine hands the
/// boolean the compound whole, and refuses it as not touching the model).
#[test]
fn a_mirror_of_a_hole_whose_images_overlap_its_bores_takes_their_union() {
    let (r, left) = mirrored_bores(&[-6.0, 0.0]);
    // bores at -6, 0 and 6: the lens of each neighbouring pair is counted once
    let union = 3.0 * PI * r * r - 2.0 * lens(r, 6.0);
    assert!(
        near(left, 24000.0 - 10.0 * union, 1e-6),
        "{left} against {}",
        24000.0 - 10.0 * union
    );
}

/// An end offset from a whole body, not one of its faces: the kernel offsets
/// each of the body's faces toward the profile and ends the sweep at the
/// first it meets. A block 20 above the profile's plane
/// and an end 2 short of it stops the boss at 18.
#[test]
fn an_offset_end_from_a_whole_body_stops_short_of_it() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Body offset");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let upper = boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    create(
        &mut e,
        doc,
        json!({"tool": "feature.move_bodies", "version": 1, "inputs": {"bodies": [{"object": upper}]}, "params": {"dx": 0.0, "dy": 0.0, "dz": 20.0}, "options": {"how": "translate"}}),
    );
    let sketch = rectangle(&mut e, doc, 5.0, 2.0, 6.0, 4.0);
    let spec = |d: f64, past: bool| json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}], "end_face": [{"object": upper, "element": ""}]}, "params": {"offset": d}, "options": {"end": "offset_from_surface", "offset_past": past, "operation": "add", "merge": false}});
    begin(&mut e, doc, "Boss-Extrude");
    let f = create(&mut e, doc, spec(2.0, false));
    for (d, past, top) in [(2.0, false, 18.0), (0.5, false, 19.5), (3.0, true, 23.0)] {
        update(&mut e, doc, &f, spec(d, past));
        let t = bounds(&shape(&mut e, doc, &f, "tool"));
        assert!(near(t[1][2], top, 1e-6), "{d} past {past}: {t:?}");
    }
    commit(&mut e, doc);
}

/// A region that is gone is refused on its own row: a profile
/// of several regions is several picks of its box, a loft's regions of one
/// sketch one section wherever they are in it.
#[test]
fn a_region_that_is_gone_is_refused_on_its_own_row() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Gone");
    let two = || vec![circle(-6.0, 0.0, 10.0), circle(6.0, 0.0, 10.0)];
    let low = sketch_of(&mut e, doc, "XY", two());
    let plane = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.plane", "version": 1, "inputs": {"refs": [{"object": "XY_Plane", "element": ""}]}, "params": {"offset": 30.0}, "options": {"plane_method": "offset"}}}),
    );
    let made = call(
        &mut e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "face", "object": plane["feature"], "element": ""}}),
    );
    let high = made["sketch"].as_str().unwrap().to_owned();
    let ops: Vec<Value> = two()
        .into_iter()
        .map(|g| json!({"op": "add_geometry", "geometry": g}))
        .collect();
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": high, "name": "Draw", "ops": ops}),
    );
    let (left, lens, none) = ([-12.0, 0.0], [0.0, 0.0], [50.0, 50.0]);
    let pick = |s: &str, at: [f64; 2]| json!({"object": s, "element": "Region1", "inside": at});
    let loft = |picks: Vec<Value>| {
        json!({"tool": "feature.loft", "version": 1, "inputs": {"profiles": picks},
               "params": {}, "options": {"operation": "add"}})
    };
    let refused = |r: &Value, input: &str| -> Vec<bool> {
        let said = r["verdicts"][input].as_array().unwrap();
        said.iter().map(|v| v["verdict"] == "refused").collect()
    };
    begin(&mut e, doc, "Loft");
    let f = create(
        &mut e,
        doc,
        loft(vec![pick(&low, left), pick(&low, lens), pick(&high, lens)]),
    );
    let mut update_of = |picks: Vec<Value>| {
        let r = call(
            &mut e,
            "feature.update",
            json!({"doc": doc, "feature": f, "call": loft(picks)}),
        );
        assert_eq!(r["recompute"]["ok"], false, "it built");
        let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
        (refused(&r, "profiles"), refused(&got, "profiles"))
    };
    // the second section's, after a section of two regions
    let third = vec![false, false, true];
    assert_eq!(
        update_of(vec![pick(&low, left), pick(&low, lens), pick(&high, none)]),
        (third.clone(), third)
    );
    // one of a section's two
    let second = vec![false, true, false];
    assert_eq!(
        update_of(vec![pick(&low, left), pick(&low, none), pick(&high, lens)]),
        (second.clone(), second)
    );
    // a section's regions apart in the request: its own row, and the feature's
    assert_eq!(
        update_of(vec![pick(&low, left), pick(&high, lens), pick(&low, none)]),
        (vec![false, false, true], vec![false, true, false])
    );
    abort(&mut e, doc);
    // an extrude's
    begin(&mut e, doc, "Boss-Extrude");
    let spec = |regions: Value| {
        extrude_spec(
            json!({"from": "sketch", "sketch": low, "regions": regions}),
            "add",
            5.0,
        )
    };
    let f = create(&mut e, doc, spec(json!([left, lens])));
    let r = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": f, "call": spec(json!([left, none]))}),
    );
    assert_eq!(refused(&r, "profile"), [false, true]);
    abort(&mut e, doc);
}

/// A mirror's preview draws its copies see-through over the part before it:
/// `shape.tessellate`'s `tool` of the Mirror is the images, here the block
/// at x 5..15 reflected to -15..-5.
#[test]
fn a_mirrors_preview_gives_its_images_as_the_tool() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Preview");
    let block = boss(&mut e, doc, 5.0, 0.0, 10.0, 10.0, 5.0);
    begin(&mut e, doc, "Mirror");
    let f = create(
        &mut e,
        doc,
        json!({"tool": "feature.mirror", "version": 1, "inputs": {"bodies": [{"object": block}], "plane": [{"object": "YZ_Plane", "element": ""}]}, "options": {"of": "bodies", "merge": false}}),
    );
    let tool = bounds(&shape(&mut e, doc, &f, "tool"));
    assert!(
        near(tool[0][0], -15.0, 1e-9) && near(tool[1][0], -5.0, 1e-9),
        "the image: {tool:?}"
    );
    commit(&mut e, doc);
}
