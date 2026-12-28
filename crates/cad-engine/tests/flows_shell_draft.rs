//! Shell and Draft as the app drives them: a
//! session that goes past a limit and comes back, picks and neutral planes
//! changed on the way, the part edited before the feature after it is made,
//! Undo and Redo, a save and an open. Every shape asked for after a build is
//! that build's.

mod common;

use cad_engine::Engine;
use cad_protocol::sketch::Geometry;
use common::flows::*;
use common::*;
use serde_json::{Value, json};
use std::f64::consts::PI;

fn shell_spec(faces: &[String], t: f64, outward: bool) -> Value {
    let faces: Vec<Value> = faces
        .iter()
        .map(|f| json!({"object": "Part", "element": f}))
        .collect();
    json!({"tool": "feature.shell", "version": 1, "inputs": {"faces": faces}, "params": {"thickness": t}, "options": {"walls": if outward { "outward" } else { "inward" }}})
}

/// A shell dragged past what the block allows fails with its reason and the
/// part goes on without it; dragged back it builds again, and the session's
/// OK keeps the last value that built. Undo takes the shell off, Redo puts
/// it back, a save and an open keep it.
#[test]
fn a_shell_dragged_past_its_limit_fails_visibly_and_recovers() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Shell");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let top = face_at(&e, doc, [10.0, 5.0, 5.0]);
    let before = bodies(&mut e, doc);
    begin(&mut e, doc, "Shell");
    let f = create(
        &mut e,
        doc,
        shell_spec(std::slice::from_ref(&top), 1.0, false),
    );
    let cavity = |t: f64| (20.0 - 2.0 * t) * (10.0 - 2.0 * t) * (5.0 - t);
    for t in [4.5, 2.0, 4.99] {
        update(
            &mut e,
            doc,
            &f,
            shell_spec(std::slice::from_ref(&top), t, false),
        );
        assert!(
            near(volume(&mut e, doc), 1000.0 - cavity(t), 1e-6),
            "walls {t}"
        );
        let result = shape(&mut e, doc, &f, "result");
        assert!(
            near(bounds(&result)[1][2], 5.0, 1e-9),
            "the top stays where the face was"
        );
        assert!(faces(&result) > 6, "hollow: {} faces", faces(&result));
    }
    // past the limit: the failure says why, the shell's status is its error, and the part
    // goes on as it was before the shell
    for t in [5.5, 12.0] {
        let why = failure(
            &mut e,
            doc,
            &f,
            shell_spec(std::slice::from_ref(&top), t, false),
        );
        assert!(why.contains("do not fit"), "{why}");
        let row = status_of(&tree(&mut e, doc), &f);
        assert_eq!(row["state"], "error", "{row}");
        assert!(
            near(volume(&mut e, doc), 1000.0, 1e-6),
            "the part without the shell"
        );
    }
    update(
        &mut e,
        doc,
        &f,
        shell_spec(std::slice::from_ref(&top), 1.5, false),
    );
    assert!(near(volume(&mut e, doc), 1000.0 - cavity(1.5), 1e-6));
    commit(&mut e, doc);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert_eq!(got["call"]["params"]["thickness"], 1.5, "{got}");
    let after = bodies(&mut e, doc);
    undo_redo(&mut e, doc, &before, &after);
    assert!(near(volume(&mut e, doc), 1000.0 - cavity(1.5), 1e-6));
    let (mut again, opened) = saved_and_opened(&mut e, doc, "shell-limit");
    assert!(near(volume(&mut again, opened), 1000.0 - cavity(1.5), 1e-6));
    let got = call(
        &mut again,
        "feature.get",
        json!({"doc": opened, "feature": f}),
    );
    assert_eq!(got["call"]["params"]["thickness"], 1.5, "{got}");
}

/// A shell of a cylinder with its top open: the walls dragged, outward on
/// and off; the volume pi (R^2 h - (R - t)^2 (h - t)) of a round shell,
/// and the shell's tool and the part before it as the app asks them.
#[test]
fn a_round_shells_preview_follows_its_walls_and_direction() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Cup");
    let disc = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![Geometry::Circle {
            center: [0.0, 0.0],
            radius: 10.0,
        }],
    );
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Boss-Extrude"}),
    );
    create(
        &mut e,
        doc,
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": disc}]}, "params": {"distance": 15.0}, "options": {"end": "blind", "operation": "add"}}),
    );
    commit(&mut e, doc);
    let top = face_at(&e, doc, [0.0, 0.0, 15.0]);
    begin(&mut e, doc, "Shell");
    let f = create(
        &mut e,
        doc,
        shell_spec(std::slice::from_ref(&top), 1.0, false),
    );
    for t in [1.0, 2.5, 0.4, 7.0] {
        update(
            &mut e,
            doc,
            &f,
            shell_spec(std::slice::from_ref(&top), t, false),
        );
        let want = PI * (100.0 * 15.0 - (10.0 - t).powi(2) * (15.0 - t));
        assert!(
            near(volume(&mut e, doc), want, 1e-6 * want),
            "walls {t}: {}",
            volume(&mut e, doc)
        );
        assert!(
            near(bounds(&shape(&mut e, doc, &f, "before"))[1][2], 15.0, 1e-9),
            "the part before it is the cylinder"
        );
    }
    // outward: the cup grows its walls round it and under it, up to the open face
    update(
        &mut e,
        doc,
        &f,
        shell_spec(std::slice::from_ref(&top), 2.0, true),
    );
    let out = bounds(&shape(&mut e, doc, &f, "result"));
    assert!(
        near(out[1][0], 12.0, 1e-4) && near(out[0][2], -2.0, 1e-9) && near(out[1][2], 15.0, 1e-9),
        "{out:?}"
    );
    let want = PI * (144.0 * 17.0 - 100.0 * 15.0);
    assert!(near(volume(&mut e, doc), want, 1e-6 * want));
    commit(&mut e, doc);
}

/// A shell made, then what is before it edited with no session open (the
/// block made taller, then wider): the shell follows the top face it opened,
/// the part rebuilds, Undo takes each edit back.
#[test]
fn a_shell_follows_the_features_before_it_when_they_are_edited() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Follow");
    let sketch = rectangle(&mut e, doc, 0.0, 0.0, 20.0, 10.0);
    let spec = |len: f64| json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": len}, "options": {"end": "blind", "operation": "add"}});
    let extrude = create(&mut e, doc, spec(5.0));
    let top = face_at(&e, doc, [10.0, 5.0, 5.0]);
    let shell = create(&mut e, doc, shell_spec(&[top], 1.0, false));
    let cavity = |w: f64, d: f64, h: f64| (w - 2.0) * (d - 2.0) * (h - 1.0);
    assert!(near(
        volume(&mut e, doc),
        1000.0 - cavity(20.0, 10.0, 5.0),
        1e-6
    ));
    let one = bodies(&mut e, doc);
    // taller
    update(&mut e, doc, &extrude, spec(8.0));
    assert!(near(
        volume(&mut e, doc),
        1600.0 - cavity(20.0, 10.0, 8.0),
        1e-6
    ));
    assert!(near(
        bounds(&shape(&mut e, doc, &shell, "result"))[1][2],
        8.0,
        1e-9
    ));
    // wider: the sketch's lines moved together
    resize(&mut e, doc, &sketch, 0.0, 0.0, 30.0, 12.0);
    assert!(near(
        volume(&mut e, doc),
        30.0 * 12.0 * 8.0 - cavity(30.0, 12.0, 8.0),
        1e-6
    ));
    let status = status_of(&tree(&mut e, doc), &shell);
    assert_eq!(status["state"], "ok", "{status}");
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(near(
        volume(&mut e, doc),
        1600.0 - cavity(20.0, 10.0, 8.0),
        1e-6
    ));
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(bodies(&mut e, doc), one);
    assert!(near(
        volume(&mut e, doc),
        1000.0 - cavity(20.0, 10.0, 5.0),
        1e-6
    ));
    // a shell whose block becomes too thin for its walls fails, naming why, and comes back
    let why = failure(&mut e, doc, &extrude, spec(0.9));
    assert!(why.contains("do not fit"), "{why}");
    assert_eq!(status_of(&tree(&mut e, doc), &shell)["state"], "error");
    update(&mut e, doc, &extrude, spec(5.0));
    assert_eq!(status_of(&tree(&mut e, doc), &shell)["state"], "ok");
}

fn draft_spec(faces: &[String], neutral: Value, angle: f64, reversed: bool) -> Value {
    let faces: Vec<Value> = faces
        .iter()
        .map(|f| json!({"object": "Part", "element": f}))
        .collect();
    json!({"tool": "feature.draft", "version": 1, "inputs": {"neutral": [neutral], "faces": faces}, "params": {"angle": if reversed { -angle } else { angle }}})
}

/// The volume of a 20 x 10 x 5 block whose four sides lean in `a` degrees
/// from a neutral plane at height `z0` (pulled toward +z, leaning in as it
/// rises): the integral of (20 - 2k(z - z0))(10 - 2k(z - z0)) over z.
fn drafted(a: f64, z0: f64) -> f64 {
    let k = a.to_radians().tan();
    let f = |z: f64| {
        let s = z - z0;
        200.0 * z - 30.0 * k * s * s + 4.0 * k * k * s.powi(3) / 3.0
    };
    f(5.0) - f(0.0)
}

/// The Draft tool's session: the angle typed past the limit is refused and
/// the session goes on; the neutral plane changed from a plane to a face of
/// the block and back; the pull reversed; each build's result worked out.
#[test]
fn a_drafts_session_survives_a_refused_angle_and_changes_its_neutral_plane() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Draft");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let sides: Vec<String> = [
        [10.0, 0.0, 2.5],
        [20.0, 5.0, 2.5],
        [10.0, 10.0, 2.5],
        [0.0, 5.0, 2.5],
    ]
    .iter()
    .map(|p| face_at(&e, doc, *p))
    .collect();
    let bottom = json!({"object": "Part", "element": face_at(&e, doc, [10.0, 5.0, 0.0])});
    let plane = json!({"object": "XY_Plane", "element": ""});
    begin(&mut e, doc, "Draft");
    let f = create(&mut e, doc, draft_spec(&sides, plane.clone(), 4.0, false));
    assert!(near(volume(&mut e, doc), drafted(4.0, 0.0), 1e-6));
    for a in [1.0, 10.0, 25.0, 40.0] {
        update(&mut e, doc, &f, draft_spec(&sides, plane.clone(), a, false));
        assert!(
            near(volume(&mut e, doc), drafted(a, 0.0), 1e-6),
            "{a} degrees"
        );
    }
    // 89 degrees and over: the app's limit, the draft fails saying so and the part goes on
    // without it; the next angle that fits builds again
    for a in [89.0, 90.0, -89.5] {
        let why = failure(&mut e, doc, &f, draft_spec(&sides, plane.clone(), a, false));
        assert!(why.contains("89"), "{why}");
        assert!(
            near(volume(&mut e, doc), 1000.0, 1e-6),
            "the part without the draft"
        );
    }
    update(
        &mut e,
        doc,
        &f,
        draft_spec(&sides, plane.clone(), 40.0, false),
    );
    assert!(near(volume(&mut e, doc), drafted(40.0, 0.0), 1e-6));
    // the faces cross past the top: the failure says so
    let why = failure(
        &mut e,
        doc,
        &f,
        draft_spec(&sides, plane.clone(), 60.0, false),
    );
    assert!(why.contains("draft") || why.contains("angle"), "{why}");
    // the neutral plane the block's bottom face: the same as the XY plane there
    update(
        &mut e,
        doc,
        &f,
        draft_spec(&sides, bottom.clone(), 6.0, false),
    );
    assert!(near(volume(&mut e, doc), drafted(6.0, 0.0), 1e-6));
    // reversed leans the other way: out as it rises
    update(
        &mut e,
        doc,
        &f,
        draft_spec(&sides, plane.clone(), 6.0, true),
    );
    assert!(volume(&mut e, doc) > 1000.0, "{}", volume(&mut e, doc));
    let b = bounds(&shape(&mut e, doc, &f, "result"));
    assert!(
        near(b[1][0], 20.0 + 5.0 * 6.0f64.to_radians().tan(), 1e-6),
        "{b:?}"
    );
    commit(&mut e, doc);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": f}));
    assert!(
        got["call"]["params"]["angle"]
            .as_f64()
            .is_some_and(|a| a < 0.0),
        "reversed, its angle's sign: {got}"
    );
    let (mut again, opened) = saved_and_opened(&mut e, doc, "draft-session");
    let v = volume(&mut e, doc);
    assert!(near(volume(&mut again, opened), v, 1e-9));
}

/// A draft made, then the block widened and made taller with no session
/// open: the draft follows its four faces, and the part rebuilds to the
/// closed form each time.
#[test]
fn a_draft_follows_the_block_it_was_made_on_when_that_is_edited() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Follow");
    let sketch = rectangle(&mut e, doc, 0.0, 0.0, 20.0, 10.0);
    let ext = |len: f64| json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": len}, "options": {"end": "blind", "operation": "add"}});
    let extrude = create(&mut e, doc, ext(5.0));
    let sides: Vec<String> = [
        [10.0, 0.0, 2.5],
        [20.0, 5.0, 2.5],
        [10.0, 10.0, 2.5],
        [0.0, 5.0, 2.5],
    ]
    .iter()
    .map(|p| face_at(&e, doc, *p))
    .collect();
    let draft = create(
        &mut e,
        doc,
        draft_spec(
            &sides,
            json!({"object": "XY_Plane", "element": ""}),
            5.0,
            false,
        ),
    );
    assert!(near(volume(&mut e, doc), drafted(5.0, 0.0), 1e-6));
    update(&mut e, doc, &extrude, ext(3.0));
    let k = 5.0f64.to_radians().tan();
    let f = |z: f64| 200.0 * z - 30.0 * k * z * z + 4.0 * k * k * z.powi(3) / 3.0;
    assert!(
        near(volume(&mut e, doc), f(3.0), 1e-6),
        "{}",
        volume(&mut e, doc)
    );
    assert_eq!(status_of(&tree(&mut e, doc), &draft)["state"], "ok");
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(near(volume(&mut e, doc), drafted(5.0, 0.0), 1e-6));
}

/// A shell dragged to where its walls meet, or a hair past, fails saying so:
/// it never builds an invalid solid and says ok.
#[test]
fn a_shell_dragged_to_where_its_walls_meet_fails_instead_of_building_nonsense() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Limit");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let top = face_at(&e, doc, [10.0, 5.0, 5.0]);
    begin(&mut e, doc, "Shell");
    let f = create(
        &mut e,
        doc,
        shell_spec(std::slice::from_ref(&top), 1.0, false),
    );
    for t in [5.0, 5.0001] {
        let r = call(
            &mut e,
            "feature.update",
            json!({"doc": doc, "feature": f, "call": shell_spec(std::slice::from_ref(&top), t, false)}),
        );
        assert_eq!(r["recompute"]["ok"], false, "walls {t} built");
        assert!(near(volume(&mut e, doc), 1000.0, 1e-6), "walls {t}");
    }
}

/// The Draft tool on a cone's side (a triangle turned a whole turn about the
/// y axis, its base on the Front Plane), the neutral plane its base's: the
/// draft is refused in words at every angle and either way, the engine goes
/// on, and the cone is as it was; a draft of a block's side made after it in
/// the same engine builds (OCCT's DraftAngle killed the
/// process, FreeCAD's with it).
#[test]
fn a_draft_of_a_cones_side_about_its_base_is_refused_and_the_engine_goes_on() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Cone");
    let s = sketch_of(
        &mut e,
        doc,
        "XY",
        vec![
            line([0.0, 0.0], [8.0, 0.0]),
            line([8.0, 0.0], [0.0, 12.0]),
            line([0.0, 12.0], [0.0, 0.0]),
        ],
    );
    create(
        &mut e,
        doc,
        json!({"tool": "feature.revolve", "version": 1, "inputs": {"profile": [{"object": s}], "axis": [{"object": "Y_Axis", "element": ""}]}, "params": {"angle": 360.0}, "options": {"operation": "add"}}),
    );
    let cone = PI * 64.0 * 12.0 / 3.0;
    assert!(near(volume(&mut e, doc), cone, 1e-6));
    let side = face_at(&e, doc, [0.0, 6.0, 4.0]);
    let base = json!({"object": "XZ_Plane", "element": ""});
    begin(&mut e, doc, "Draft");
    let made = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": draft_spec(std::slice::from_ref(&side), base.clone(), 5.0, false)}),
    );
    assert_eq!(made["recompute"]["ok"], false, "{made}");
    let why = text_of(&made["recompute"]["failures"][0]["message"]).unwrap();
    assert!(why.contains("comes to a point"), "{why}");
    let f = made["feature"].as_str().unwrap().to_owned();
    for (a, reversed) in [(0.5, false), (5.0, true), (30.0, true)] {
        let why = failure(
            &mut e,
            doc,
            &f,
            draft_spec(std::slice::from_ref(&side), base.clone(), a, reversed),
        );
        assert!(why.contains("comes to a point"), "{a}: {why}");
        assert!(
            near(volume(&mut e, doc), cone, 1e-6),
            "{a}: the cone as it was"
        );
    }
    abort(&mut e, doc);
    // the engine lives: a block beside it drafts
    boss(&mut e, doc, 20.0, 0.0, 20.0, 10.0, 5.0);
    let front = face_at(&e, doc, [30.0, 0.0, 2.5]);
    begin(&mut e, doc, "Draft");
    create(
        &mut e,
        doc,
        draft_spec(
            &[front],
            json!({"object": "XY_Plane", "element": ""}),
            5.0,
            false,
        ),
    );
    commit(&mut e, doc);
    let k = 5.0f64.to_radians().tan();
    assert!(near(
        volume(&mut e, doc),
        cone + 1000.0 - 20.0 * 0.5 * k * 25.0,
        1e-6
    ));
}

/// A draft whose faces meet exactly fails saying so.
#[test]
fn a_draft_dragged_to_where_its_faces_meet_fails_instead_of_building_nonsense() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Limit");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let sides: Vec<String> = [
        [10.0, 0.0, 2.5],
        [20.0, 5.0, 2.5],
        [10.0, 10.0, 2.5],
        [0.0, 5.0, 2.5],
    ]
    .iter()
    .map(|p| face_at(&e, doc, *p))
    .collect();
    let plane = json!({"object": "XY_Plane", "element": ""});
    begin(&mut e, doc, "Draft");
    let f = create(&mut e, doc, draft_spec(&sides, plane.clone(), 10.0, false));
    let r = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": f, "call": draft_spec(&sides, plane, 45.0, false)}),
    );
    assert_eq!(
        r["recompute"]["ok"], false,
        "45 degrees over 5 on a 10 wide block built"
    );
}

/// The draft about the top of another body, as the app asks it: the four sides
/// of a block, the neutral face the top of a second block beside it. The sides lean about z = 3.
#[test]
fn a_draft_about_the_top_of_another_body_is_built() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Neutral");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let other = boss(&mut e, doc, 40.0, 0.0, 30.0, 30.0, 3.0);
    let sides: Vec<String> = [
        [10.0, 0.0, 2.5],
        [20.0, 5.0, 2.5],
        [10.0, 10.0, 2.5],
        [0.0, 5.0, 2.5],
    ]
    .iter()
    .map(|p| face_at(&e, doc, *p))
    .collect();
    let neutral = json!({"object": "Part", "element": face_at(&e, doc, [55.0, 15.0, 3.0])});
    begin(&mut e, doc, "Draft");
    let f = create(&mut e, doc, draft_spec(&sides, neutral, 5.0, false));
    let k = 5.0f64.to_radians().tan();
    // the block's sides leaning about the plane at z0
    let block = |z0: f64| {
        let g = |z: f64| {
            let s = z - z0;
            200.0 * z - 30.0 * k * s * s + 4.0 * k * k * s.powi(3) / 3.0
        };
        g(5.0) - g(0.0)
    };
    let all = volume(&mut e, doc);
    assert!(near(all, block(3.0) + 30.0 * 30.0 * 3.0, 1e-6), "{all}");
    commit(&mut e, doc);
    assert_eq!(status_of(&tree(&mut e, doc), &f)["state"], "ok");
    // the other block made 4 high: the draft follows its top
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": other}));
    let mut spec = got["call"].clone();
    spec["params"]["distance"] = json!(4.0);
    begin(&mut e, doc, "Boss-Extrude");
    update(&mut e, doc, &other, spec);
    commit(&mut e, doc);
    let all = volume(&mut e, doc);
    assert!(near(all, block(4.0) + 30.0 * 30.0 * 4.0, 1e-6), "{all}");
    assert_eq!(status_of(&tree(&mut e, doc), &f)["state"], "ok");
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let all = volume(&mut e, doc);
    assert!(near(all, block(3.0) + 30.0 * 30.0 * 3.0, 1e-6), "{all}");
}
