//! What a script is answered, through the app on its own engine (the one
//! `target/release` holds, or `CAD_ENGINE_BIN`'s), as the command line
//! drives it: a request handed to the app as the socket hands one, the app
//! ticked until it answers. The mock kernel builds no solids, so what a
//! feature comes to is asked of the engine itself.

use super::*;
use cad_script::message::Which;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// The app on the app's engine, its engine started.
pub(crate) fn engine() -> AppState {
    let mut s = AppState::new(&crate::LaunchOptions::default()).expect("the app starts");
    let deadline = Instant::now() + Duration::from_secs(60);
    while s.engine_starting() && Instant::now() < deadline {
        s.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(5));
    }
    s.settle();
    s
}

/// `action` with `args` of `doc` (a name or a number), as the socket hands
/// it in; its answer once the app gives it.
pub(crate) fn ask(s: &mut AppState, action: &str, args: Value, doc: Option<&str>) -> Answer {
    static ID: AtomicU64 = AtomicU64::new(1);
    let (answer, answered) = crossbeam_channel::unbounded();
    let request = Request {
        id: ID.fetch_add(1, Ordering::Relaxed),
        action: action.to_owned(),
        doc: doc.map(Which::read),
        terminal: None,
        args,
    };
    s.script
        .heard_tx
        .send(socket::Heard { request, answer })
        .expect("the app hears");
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        s.tick(Instant::now());
        if let Ok(a) = answered.try_recv() {
            return a;
        }
        assert!(Instant::now() < deadline, "{action} was not answered");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The same, which must be done: its result.
pub(crate) fn done(s: &mut AppState, action: &str, args: Value, doc: Option<&str>) -> Value {
    let a = ask(s, action, args.clone(), doc);
    assert!(a.ok, "{action} {args}: {:?} {:?}", a.error, a.detail);
    a.result
}

/// A new part's name.
pub(crate) fn new_part(s: &mut AppState) -> String {
    let made = done(s, "doc.new", json!({}), None);
    made["name"].as_str().expect("a name").to_owned()
}

/// Each body's volume, by its name.
pub(crate) fn volumes(s: &mut AppState, doc: &str) -> Vec<(String, f64)> {
    let m = done(s, "part.mass", json!({}), Some(doc));
    m["bodies"]
        .as_array()
        .expect("bodies")
        .iter()
        .map(|b| {
            (
                b["body"].as_str().unwrap_or_default().to_owned(),
                b["volume"].as_f64().unwrap_or(0.0),
            )
        })
        .collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * b.abs().max(1.0)
}

/// A region picked by a point inside it is that region alone: of two circles apart, the one the point is in; of a
/// ring, the inner disc where the point is in it, not the ring round it.
#[test]
fn a_region_picked_by_a_point_is_that_region_alone() {
    let mut s = engine();
    let p = new_part(&mut s);
    let p = Some(p.as_str());
    let disc = std::f64::consts::PI * 100.0 * 5.0;
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "Two", "shapes": [
            {"circle": {"centre": [0, 0], "radius": 10}, "name": "a"},
            {"circle": {"centre": [40, 0], "radius": 10}, "name": "b"}]}),
        p,
    );
    let made = done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "One", "distance": 5,
               "profile": [{"object": "Two", "inside": [40, 0]}]}),
        p,
    );
    assert_eq!(made["made"], json!(["One"]), "one body: {made}");
    let v = volumes(&mut s, p.unwrap());
    assert_eq!(v.len(), 1, "{v:?}");
    assert!(near(v[0].1, disc), "the one circle's: {v:?}");

    done(
        &mut s,
        "sketch.make",
        json!({"on": "Front Plane", "name": "Ring", "shapes": [
            {"circle": {"centre": [0, 50], "radius": 20}, "name": "o"},
            {"circle": {"centre": [0, 50], "radius": 10}, "name": "i"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Disc", "distance": 5, "merge": false,
               "profile": [{"object": "Ring", "inside": [0, 50]}]}),
        p,
    );
    let v = volumes(&mut s, p.unwrap());
    let d = v.iter().find(|(n, _)| n == "Disc").expect("Disc");
    assert!(near(d.1, disc), "the inner disc's, not the ring's: {v:?}");

    let missed = ask(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "None", "distance": 5,
               "profile": [{"object": "Two", "inside": [200, 0]}]}),
        p,
    );
    assert!(!missed.ok, "a point in no region is refused");
    assert!(
        missed
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("No region of Two"),
        "{:?}",
        missed.error
    );
}

/// An extrude of two sketches is refused as the panel refuses it, not
/// built of the first alone.
#[test]
fn an_extrude_of_two_sketches_is_refused_not_built_of_one() {
    let mut s = engine();
    let p = new_part(&mut s);
    let p = Some(p.as_str());
    for (name, x) in [("SA", 0), ("SB", 40)] {
        done(
            &mut s,
            "sketch.make",
            json!({"on": "Top Plane", "name": name, "shapes": [
                {"circle": {"centre": [x, 0], "radius": 5}, "name": "c"}]}),
            p,
        );
    }
    let both = ask(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Both", "distance": 5, "profile": ["SA", "SB"]}),
        p,
    );
    assert!(!both.ok, "refused: {:?}", both.result);
    let why = both.error.unwrap_or_default();
    assert!(why.contains("Select everything from one sketch"), "{why}");
    assert!(volumes(&mut s, p.unwrap()).is_empty(), "nothing was made");
    // one sketch, whole, still extrudes
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "One", "distance": 5, "profile": ["SA"]}),
        p,
    );
    assert_eq!(volumes(&mut s, p.unwrap()).len(), 1);
}

/// A pattern's skip leaves out the copies a script names by number, and
/// what names no copy is refused, not taken and ignored.
#[test]
fn a_patterns_skip_leaves_out_the_copies_named() {
    let mut s = engine();
    let p = new_part(&mut s);
    let p = Some(p.as_str());
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "P", "shapes": [
            {"rectangle": {"centre": [0, 0], "size": [10, 10]}, "name": "r"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Peg", "profile": ["P"], "distance": 5}),
        p,
    );
    let pattern = |skip: Value| {
        json!({"tool": "linear_pattern", "name": "Row", "of": "bodies", "bodies": ["Peg"],
               "direction": "Right Plane", "spacing": 20, "count": 5, "skip": skip})
    };
    done(&mut s, "feature.make", pattern(json!([3])), p);
    assert_eq!(
        volumes(&mut s, p.unwrap()).len(),
        4,
        "five less the third: the original and three copies"
    );
    let skipped = done(&mut s, "feature.get", json!({"feature": "Row"}), p);
    assert_eq!(skipped["skip"], json!([3]), "read back as named: {skipped}");
    done(&mut s, "feature.delete", json!({"features": ["Row"]}), p);
    for (skip, says) in [
        (json!(["Peg:3"]), "is not a copy"),
        (json!([1]), "The original"),
        (json!([7]), "There is no copy 7"),
        (json!([[2, 2]]), "There is no copy [2, 2]"),
    ] {
        let a = ask(&mut s, "feature.make", pattern(skip.clone()), p);
        assert!(!a.ok, "{skip} refused");
        let why = a.error.unwrap_or_default();
        assert!(why.contains(says), "{skip}: {why}");
    }
}

/// A box of bodies takes a pattern, meaning every body it made, followed as
/// its count changes: a Mirror of a row's
/// copies mirrors the copy the row gains. Named, the pattern was refused as
/// a feature that made more than one body.
#[test]
fn a_body_box_takes_every_body_a_pattern_made() {
    let mut s = engine();
    let p = new_part(&mut s);
    let p = Some(p.as_str());
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "P", "shapes": [
            {"rectangle": {"centre": [10, 0], "size": [10, 10]}, "name": "r"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Peg", "profile": ["P"], "distance": 5}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "linear_pattern", "name": "Row", "of": "bodies", "bodies": ["Peg"],
               "direction": "Right Plane", "spacing": 20, "count": 3}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "mirror", "name": "Images", "of": "bodies", "bodies": ["Row"],
               "plane": "Right Plane"}),
        p,
    );
    // the peg, its two copies and their two images
    assert_eq!(volumes(&mut s, p.unwrap()).len(), 5);
    let got = done(&mut s, "feature.get", json!({"feature": "Images"}), p);
    assert_eq!(got["bodies"], json!(["Row"]), "read back as named: {got}");
    done(
        &mut s,
        "feature.change",
        json!({"feature": "Row", "count": 4}),
        p,
    );
    assert_eq!(
        volumes(&mut s, p.unwrap()).len(),
        7,
        "the copy the row gained is mirrored too"
    );
    // a pattern of features is the body it changed, as before
    done(
        &mut s,
        "feature.make",
        json!({"tool": "linear_pattern", "name": "Ribs", "features": ["Peg"],
               "direction": "Front Plane", "spacing": 20, "count": 2}),
        p,
    );
    let ribs = done(
        &mut s,
        "feature.make",
        json!({"tool": "mirror", "name": "Ribbed", "of": "bodies", "bodies": ["Ribs"],
               "plane": "Front Plane"}),
        p,
    );
    assert!(ribs.get("error").is_none(), "{ribs}");
}

/// Part Performance: `part.performance` says each
/// feature of the part with its time in a full rebuild, the slowest first,
/// and each body's triangles as the view draws them; Time Rebuild fills the
/// panel; neither changes the part (no step to undo, nothing unsaved).
#[test]
fn part_performance_times_each_feature_and_counts_each_bodys_triangles() {
    let mut s = engine();
    let name = row_of_pegs(&mut s);
    let p = Some(name.as_str());
    let id = s
        .documents
        .iter()
        .find(|d| d.state.label == name)
        .expect("the part")
        .id;
    let steps = |s: &AppState| {
        let d = s.documents.iter().find(|d| d.id == id).unwrap();
        (d.state.undo.len(), s.part_changed(d))
    };
    let before = steps(&s);
    let r = done(&mut s, "part.performance", json!({}), p);
    let features: Vec<&str> = r["features"]
        .as_array()
        .expect("features")
        .iter()
        .map(|f| f["feature"].as_str().unwrap())
        .collect();
    for f in ["P", "Peg", "Row"] {
        assert!(features.contains(&f), "{f} in {features:?}");
    }
    let times: Vec<f64> = r["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["seconds"].as_f64().unwrap())
        .collect();
    assert!(
        times.windows(2).all(|w| w[0] >= w[1]),
        "slowest first: {times:?}"
    );
    let bodies = r["bodies"].as_array().expect("bodies");
    assert_eq!(bodies.len(), 3, "{bodies:?}");
    // a box of 6 faces, each 2 triangles at the least
    assert!(
        bodies
            .iter()
            .all(|b| b["triangles"].as_u64().unwrap() >= 12),
        "{bodies:?}"
    );
    assert_eq!(
        r["triangles"].as_u64().unwrap(),
        bodies
            .iter()
            .map(|b| b["triangles"].as_u64().unwrap())
            .sum::<u64>()
    );
    assert_eq!(steps(&s), before, "the part as it was");
    s.active_document = s.documents.iter().position(|d| d.id == id);
    let r = s.script_run("evaluate.time_rebuild", Value::Null);
    s.settle();
    assert!(r.is_ok(), "{r:?}");
    let d = s.documents.iter().find(|d| d.id == id).unwrap();
    assert_eq!(
        d.evaluate.panel,
        Some(crate::evaluate::EvalPanel::Performance)
    );
    assert!(!d.evaluate.timing);
    let timed = d.evaluate.performance.as_ref().expect("timed");
    assert!(timed.objects.iter().any(|o| o.label == "Row"));
    // the features alone: the peg and the row, not the sketch
    assert_eq!(crate::evaluate::features_timed(d, timed), 2);
    // each row's click selects what it names, as the panel runs it: a
    // feature or a sketch as its tree row does, a body as its Outliner row
    let objects: Vec<String> = timed.objects.iter().map(|o| o.object.to_string()).collect();
    let bodies: Vec<String> = crate::evaluate::mesh_rows(d)
        .iter()
        .map(|b| b.body.to_string())
        .collect();
    assert_eq!(bodies.len(), 3);
    for name in objects {
        let r = s.script_run("selection.set", json!({ "object": name }));
        s.settle();
        assert!(r.is_ok(), "{name}: {r:?}");
        let d = s.documents.iter().find(|d| d.id == id).unwrap();
        assert!(d.selection.objects().any(|x| x.as_str() == name), "{name}");
    }
    for name in bodies {
        let r = s.script_run("selection.body", json!({ "body": name }));
        s.settle();
        assert!(r.is_ok(), "{name}: {r:?}");
        let d = s.documents.iter().find(|d| d.id == id).unwrap();
        assert!(
            d.body_rows_selected().iter().any(|b| b.as_str() == name),
            "{name}"
        );
    }
    assert_eq!(steps(&s), before, "the part as it was");
}

/// A part of a peg in a row of three, each its own body: the part.
fn row_of_pegs(s: &mut AppState) -> String {
    let p = new_part(s);
    let d = Some(p.as_str());
    done(
        s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "P", "shapes": [
            {"rectangle": {"centre": [10, 0], "size": [10, 10]}, "name": "r"}]}),
        d,
    );
    done(
        s,
        "feature.make",
        json!({"tool": "extrude", "name": "Peg", "profile": ["P"], "distance": 5}),
        d,
    );
    done(
        s,
        "feature.make",
        json!({"tool": "linear_pattern", "name": "Row", "of": "bodies", "bodies": ["Peg"],
               "direction": "Right Plane", "spacing": 20, "count": 3}),
        d,
    );
    p
}

/// Combine and Cut take a pattern's bodies as one entry too, and follow its
/// count: a bar combined with a row of pegs takes the peg
/// the row gains; a plane cuts each of its copies, the one gained too. A
/// Combine's main body is one body: a pattern there is refused, saying so.
#[test]
fn combine_and_cut_take_every_body_a_pattern_made() {
    let mut s = engine();
    let a = row_of_pegs(&mut s);
    let p = Some(a.as_str());
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "B", "shapes": [
            {"rectangle": {"centre": [50, 0], "size": [120, 4]}, "name": "r"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Bar", "profile": ["B"], "distance": 3, "merge": false}),
        p,
    );
    let main = ask(
        &mut s,
        "feature.make",
        json!({"tool": "combine", "main": ["Row"], "bodies": ["Bar"]}),
        p,
    );
    assert!(!main.ok, "a pattern is no main body");
    let why = main.error.unwrap_or_default();
    assert!(why.contains("every body in the pattern"), "{why}");
    done(
        &mut s,
        "feature.make",
        json!({"tool": "combine", "name": "Joined", "main": ["Bar"], "bodies": ["Row"]}),
        p,
    );
    // the peg, and the bar with the two copies
    assert_eq!(volumes(&mut s, &a).len(), 2);
    done(
        &mut s,
        "feature.change",
        json!({"feature": "Row", "count": 4}),
        p,
    );
    assert_eq!(
        volumes(&mut s, &a).len(),
        2,
        "the peg the row gained joined the bar"
    );

    let b = row_of_pegs(&mut s);
    let p = Some(b.as_str());
    done(
        &mut s,
        "feature.make",
        json!({"tool": "cut_bodies", "name": "Halves", "inputs.tool": ["Front Plane"],
               "bodies": ["Row"]}),
        p,
    );
    // the peg whole, each copy in two
    assert_eq!(volumes(&mut s, &b).len(), 5);
    done(
        &mut s,
        "feature.change",
        json!({"feature": "Row", "count": 4}),
        p,
    );
    assert_eq!(
        volumes(&mut s, &b).len(),
        7,
        "the copy the row gained cut too"
    );
}

/// The pattern's row clicked in the tree while a box takes bodies goes in as
/// one entry, every body it made (picked in the tree). It was refused: a
/// feature is not a body.
#[test]
fn a_patterns_row_goes_into_a_body_box_whole() {
    let mut s = engine();
    let p = new_part(&mut s);
    let p = Some(p.as_str());
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "P", "shapes": [
            {"rectangle": {"centre": [10, 0], "size": [10, 10]}, "name": "r"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Peg", "profile": ["P"], "distance": 5}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "linear_pattern", "name": "Row", "of": "bodies", "bodies": ["Peg"],
               "direction": "Right Plane", "spacing": 20, "count": 3}),
        p,
    );
    let name = p.unwrap().to_owned();
    let doc = |s: &AppState| {
        s.documents
            .iter()
            .find(|d| d.state.label == name)
            .expect("the part")
            .id
    };
    let row = {
        let id = doc(&s);
        s.documents
            .iter()
            .find(|d| d.id == id)
            .and_then(|d| d.state.part.as_ref())
            .and_then(|part| part.features.iter().find(|f| f.label == "Row"))
            .map(|f| f.name.clone())
            .expect("the row")
    };
    // the part's tab, its tool run as clicks run it
    let id = doc(&s);
    s.active_document = s.documents.iter().position(|d| d.id == id);
    for (command, args) in [
        ("feature.mirror", Value::Null),
        ("feature.option", json!({"bodies": true})),
        ("selection.set", json!({"object": row.as_str()})),
    ] {
        let r = s.script_run(command, args);
        s.settle();
        assert!(r.is_ok(), "{command}: {r:?}");
    }
    let held: Vec<(cad_tools::Element, String)> = {
        let id = doc(&s);
        let d = s.documents.iter().find(|d| d.id == id).expect("the part");
        let t = d.feature_tool.as_ref().expect("Mirror running");
        let on = t.contract.as_ref().unwrap();
        on.inputs
            .of("bodies")
            .iter()
            .map(|q| (q.element, q.at.object.to_string()))
            .collect()
    };
    assert_eq!(
        held,
        [(cad_tools::Element::Body, row.to_string())],
        "the row, as one body entry"
    );
    // Delete Body reads no pattern: the row is no entry of its box
    for (command, args) in [
        ("feature.cancel", Value::Null),
        ("feature.delete_body", Value::Null),
        ("selection.set", json!({"object": row.as_str()})),
    ] {
        let _ = s.script_run(command, args);
        s.settle();
    }
    {
        let id = doc(&s);
        let d = s.documents.iter().find(|d| d.id == id).expect("the part");
        let t = d.feature_tool.as_ref().expect("Delete Body running");
        let on = t.contract.as_ref().unwrap();
        assert!(
            on.inputs.of("bodies").iter().all(|q| q.at.object != row),
            "Delete Body took the row"
        );
    }
    // made, then opened again: the same entry
    let r = s.script_run("feature.cancel", Value::Null);
    s.settle();
    assert!(r.is_ok(), "{r:?}");
    done(
        &mut s,
        "feature.make",
        json!({"tool": "mirror", "name": "Images", "of": "bodies", "bodies": ["Row"],
               "plane": "Right Plane"}),
        p,
    );
    let images = {
        let id = doc(&s);
        s.documents
            .iter()
            .find(|d| d.id == id)
            .and_then(|d| d.state.part.as_ref())
            .and_then(|part| part.features.iter().find(|f| f.label == "Images"))
            .map(|f| f.name.clone())
            .expect("the mirror")
    };
    let id = doc(&s);
    s.active_document = s.documents.iter().position(|d| d.id == id);
    for (command, args) in [
        ("selection.set", json!({"object": images.as_str()})),
        ("feature.edit", json!({"feature": images.as_str()})),
    ] {
        let r = s.script_run(command, args);
        s.settle();
        assert!(r.is_ok(), "{command}: {r:?}");
    }
    let held: Vec<(cad_tools::Element, String)> = {
        let d = s.documents.iter().find(|d| d.id == id).expect("the part");
        let t = d.feature_tool.as_ref().expect("Mirror open again");
        let on = t.contract.as_ref().unwrap();
        on.inputs
            .of("bodies")
            .iter()
            .map(|q| (q.element, q.at.object.to_string()))
            .collect()
    };
    assert_eq!(
        held,
        [(cad_tools::Element::Body, row.to_string())],
        "opened again"
    );
}

/// A surface has no volume, so no mass unless one is typed: given a
/// material, it is not a body whose material is missing, and the solids'
/// mass is still said.
#[test]
fn a_surface_with_a_material_leaves_the_solids_mass_said() {
    let mut s = engine();
    let p = new_part(&mut s);
    let p = Some(p.as_str());
    for (name, x) in [("C", 0), ("T", 50)] {
        done(
            &mut s,
            "sketch.make",
            json!({"on": "Top Plane", "name": name, "shapes": [
                {"circle": {"centre": [x, 0], "radius": 10}, "name": "c"}]}),
            p,
        );
    }
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Pin", "profile": ["C"], "distance": 10}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Tube", "profile": ["T"], "distance": 10,
               "result": "surface"}),
        p,
    );
    done(
        &mut s,
        "body.material",
        json!({"bodies": ["Pin", "Tube"], "material": "Steel"}),
        p,
    );
    let m = done(&mut s, "part.mass", json!({}), p);
    let pin = std::f64::consts::PI * 100.0 * 10.0;
    let steel = cad_core::mass::mass_of(7850.0, pin);
    let mass = m["mass"].as_f64().unwrap_or_else(|| panic!("a mass: {m}"));
    assert!((mass - steel).abs() < 1e-6 * steel, "the pin's: {m}");
    assert!(m.get("no_material").is_none(), "{m}");
    assert_eq!(m["surfaces_not_weighed"], json!(["Tube"]), "{m}");
}

/// A section's flip says which way it looks, as view.make's does: asked
/// again it stays, and false turns it back. It toggled
/// at each true, and false did nothing.
#[test]
fn a_sections_flip_is_what_it_is_asked() {
    let mut s = engine();
    let part = new_part(&mut s);
    let p = Some(part.as_str());
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "B", "shapes": [
            {"rectangle": {"centre": [0, 0], "size": [60, 40]}, "name": "r"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Block", "profile": ["B"], "distance": 20}),
        p,
    );
    let d = done(
        &mut s,
        "doc.new",
        json!({"kind": "drawing", "of": part, "views": "none", "paper": "A3"}),
        None,
    );
    let d = d["name"].as_str().expect("a drawing").to_owned();
    let d = Some(d.as_str());
    let top = done(
        &mut s,
        "view.make",
        json!({"kind": "top", "at": [120, 220]}),
        d,
    );
    let section = done(
        &mut s,
        "view.make",
        json!({"kind": "section", "from": top["view"], "through": [0, 0], "along": "x",
               "direction": "down"}),
        d,
    );
    let view = section["view"].clone();
    let toward = |s: &mut AppState| {
        let got = done(s, "view.get", json!({"view": view}), d);
        (got["toward"].clone(), got["flip"].clone())
    };
    let (as_placed, flip) = toward(&mut s);
    assert_eq!(flip, json!(false), "made as its place says");
    for want in [true, true, false, false, true] {
        done(
            &mut s,
            "view.change",
            json!({"views": [view], "flip": want}),
            d,
        );
        let (now, flip) = toward(&mut s);
        assert_eq!(flip, json!(want), "flip={want}");
        assert_eq!(
            now == as_placed,
            !want,
            "flip={want}: looks {now}, placed {as_placed}"
        );
    }
}

/// A circle seen edge-on is drawn as a line whose ends are where it turns:
/// its start and end, and its left and right, are those ends, so a dimension
/// between them is the circle's diameter. Its start was its
/// centre, the dimension half of it, and left was refused.
#[test]
fn an_edge_on_circles_ends_are_the_line_it_draws() {
    let mut s = engine();
    let part = new_part(&mut s);
    let p = Some(part.as_str());
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "C", "shapes": [
            {"circle": {"centre": [0, 0], "radius": 20}, "name": "c"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Can", "profile": ["C"], "distance": 30}),
        p,
    );
    let d = done(
        &mut s,
        "doc.new",
        json!({"kind": "drawing", "of": part, "views": "none", "paper": "A3"}),
        None,
    );
    let d = d["name"].as_str().expect("a drawing").to_owned();
    let d = Some(d.as_str());
    let front = done(
        &mut s,
        "view.make",
        json!({"kind": "front", "at": [150, 150]}),
        d,
    );
    let view = front["view"].clone();
    let listed = done(&mut s, "view.elements", json!({"view": view}), d);
    let rims: Vec<&Value> = listed["elements"]
        .as_array()
        .expect("elements")
        .iter()
        .filter(|x| x["edge_on"] == json!(true))
        .collect();
    assert_eq!(rims.len(), 2, "the top and the bottom rim: {listed}");
    let rim = rims[0]["element"].as_str().expect("a name");
    for on in [["start", "end"], ["left", "right"], ["right", "start"]] {
        let made = done(
            &mut s,
            "dimension.make",
            json!({"view": view, "on": [format!("{rim}.{}", on[0]), format!("{rim}.{}", on[1])]}),
            d,
        );
        assert!(
            (made["value"].as_f64().unwrap_or(0.0) - 40.0).abs() < 1e-6,
            "{on:?}: {made}"
        );
    }
    let centre = done(
        &mut s,
        "dimension.make",
        json!({"view": view, "on": [format!("{rim}.centre"), format!("{rim}.left")]}),
        d,
    );
    assert!(
        (centre["value"].as_f64().unwrap_or(0.0) - 20.0).abs() < 1e-6,
        "{centre}"
    );
    let top = ask(
        &mut s,
        "dimension.make",
        json!({"view": view, "on": [format!("{rim}.top"), format!("{rim}.left")]}),
        d,
    );
    assert!(!top.ok, "a rim drawn across has no top");
    // a straight edge is as it was: its ends are its corners
    let side =
        listed["elements"].as_array().unwrap().iter().find(|x| {
            x["form"] == "line" && x.get("edge_on").is_none() && x.get("outline").is_none()
        });
    assert!(
        side.is_none(),
        "a cylinder from the side has no straight edge: {listed}"
    );
}

/// A part of two configurations, Narrow (its default, a block 40 wide) and
/// Wide (80), and an assembly of two configurations, Default and Alt: the
/// part's and the assembly's names.
fn configured(s: &mut AppState) -> (String, String) {
    let part = new_part(s);
    let p = Some(part.as_str());
    done(s, "variable.set", json!({"name": "w", "value": 40}), p);
    done(
        s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "S",
               "shapes": [{"rectangle": [[0, 0], [40, 20]], "name": "r"}],
               "dimensions": [{"distance": "r.bottom", "value": "=w"},
                              {"distance": "r.left", "value": 20}],
               "relations": [{"coincident": ["origin", "r.bottom.start"]}]}),
        p,
    );
    done(
        s,
        "feature.make",
        json!({"tool": "extrude", "name": "B", "profile": ["S"], "distance": 10}),
        p,
    );
    done(
        s,
        "configuration.make",
        json!({"name": "Wide", "values": {"w": 80}}),
        p,
    );
    done(
        s,
        "configuration.show",
        json!({"configuration": "Default"}),
        p,
    );
    // an assembly links its parts by their files
    // a folder each: tests run side by side, each its own Part2
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("cad-ui-y2v5-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let file = dir.join(format!("{part}.vola"));
    let saved = done(
        s,
        "doc.save",
        json!({"path": file.to_string_lossy(), "replace": true}),
        p,
    );
    let part = saved["name"].as_str().unwrap_or(&part).to_owned();
    let asm = done(s, "doc.new", json!({"kind": "assembly"}), None);
    let asm = asm["name"].as_str().expect("a name").to_owned();
    let a = Some(asm.as_str());
    done(s, "component.insert", json!({"part": part}), a);
    done(s, "configuration.make", json!({"name": "Alt"}), a);
    done(
        s,
        "configuration.show",
        json!({"configuration": "Default"}),
        a,
    );
    (part, asm)
}

/// Fast and Normal per component: a disc used three
/// times, two set Fast in one step and drawn with one coarser mesh, the
/// third still Normal's, both kept; Undo takes both back; the disc edited,
/// both meshes are made again; a level changed is nothing its drawings
/// follow.
#[test]
fn a_component_drawn_fast_is_coarser_and_follows_its_part() {
    let mut s = engine();
    let part = new_part(&mut s);
    let p = Some(part.as_str());
    done(&mut s, "variable.set", json!({"name": "r", "value": 30}), p);
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "S",
               "shapes": [{"circle": {"centre": [0, 0], "radius": 30}, "name": "c"}],
               "dimensions": [{"radius": "c", "value": "=r"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Disc", "profile": ["S"], "distance": 5}),
        p,
    );
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("cad-ui-y2v5-43-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let file = dir.join("Disc.vola");
    let saved = done(
        &mut s,
        "doc.save",
        json!({"path": file.to_string_lossy(), "replace": true}),
        p,
    );
    let part = saved["name"].as_str().unwrap_or(&part).to_owned();
    let asm = done(&mut s, "doc.new", json!({"kind": "assembly"}), None);
    let asm = asm["name"].as_str().expect("a name").to_owned();
    let a = Some(asm.as_str());
    for _ in 0..3 {
        done(&mut s, "component.insert", json!({"part": part}), a);
    }
    s.settle();
    let saved = done(
        &mut s,
        "doc.save",
        json!({"path": dir.join("Discs.vola").to_string_lossy(), "replace": true}),
        a,
    );
    let asm = saved["name"].as_str().unwrap_or(&asm).to_owned();
    let a = Some(asm.as_str());
    let names: Vec<String> = uses(&mut s, &asm).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names.len(), 3);
    // each mesh held, by its key: (triangles, generation); and what the
    // assembly's drawings follow of the part
    let held = |s: &AppState| {
        let d = s.documents.iter().find(|d| d.state.label == asm).unwrap();
        let v = d.assembly.as_ref().unwrap();
        let meshes: BTreeMap<String, (usize, u64)> = v
            .meshes
            .iter()
            .map(|(k, m)| {
                (
                    k.clone(),
                    (
                        m.triangle_count(),
                        v.generation.get(k).copied().unwrap_or(0),
                    ),
                )
            })
            .collect();
        let followed: u64 = v.part_generation.values().sum();
        (meshes, followed)
    };
    let (normal, followed) = held(&s);
    assert_eq!(normal.len(), 1, "one mesh for the three: {normal:?}");
    let normal_key = normal.keys().next().unwrap().clone();
    let fast_key = format!("{normal_key}@fast");
    let r = done(
        &mut s,
        "component.mesh",
        json!({"components": [names[0], names[1]], "level": "Fast"}),
        a,
    );
    assert_eq!(r["fast"].as_array().map(Vec::len), Some(2), "{r}");
    s.settle();
    let (fast, after) = held(&s);
    let (n_tris, _) = fast[&normal_key];
    let (f_tris, f_gen) = *fast
        .get(&fast_key)
        .unwrap_or_else(|| panic!("no Fast mesh: {fast:?}"));
    assert!(f_tris < n_tris, "Fast {f_tris} triangles, Normal {n_tris}");
    assert_eq!(
        after, followed,
        "a level changed is nothing a drawing follows"
    );
    // Part Performance says each part at each level with its uses
    s.active_document = s.documents.iter().position(|d| d.state.label == asm);
    let r = s.script_run("evaluate.part_performance", Value::Null);
    s.settle();
    assert!(r.is_ok(), "{r:?}");
    {
        use cad_core::assembly::MeshLevel;
        let d = s.documents.iter().find(|d| d.state.label == asm).unwrap();
        assert_eq!(
            d.evaluate.panel,
            Some(crate::evaluate::EvalPanel::Performance)
        );
        let rows = crate::evaluate::use_rows(d);
        let of = |level| rows.iter().find(|r| r.level == level).expect("a row");
        let (f, n) = (of(MeshLevel::Fast), of(MeshLevel::Normal));
        assert_eq!((f.components.len(), n.components.len()), (2, 1), "{rows:?}");
        assert_eq!((f.each, n.each), (f_tris as u64, n_tris as u64));
        assert_eq!(f.total, 2 * f.each);
    }
    let t = done(&mut s, "doc.tree", json!({}), a);
    let fast_said: Vec<&Value> = t["components"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["mesh"] == "Fast")
        .collect();
    assert_eq!(fast_said.len(), 2);
    // all three Fast, then one Normal again: the Normal mesh held is drawn,
    // not asked again, and nothing its drawings follow moves; a level
    // changed is what shows, as Hide is: kept by a save, nothing to commit
    done(
        &mut s,
        "component.mesh",
        json!({"components": [names[2]], "level": "Fast"}),
        a,
    );
    done(
        &mut s,
        "component.mesh",
        json!({"components": [names[2]], "level": "Normal"}),
        a,
    );
    s.settle();
    let (back, again) = held(&s);
    assert_eq!(
        back[&normal_key], fast[&normal_key],
        "the Normal mesh asked again"
    );
    assert_eq!(again, followed);
    {
        let d = s.documents.iter().find(|d| d.state.label == asm).unwrap();
        assert!(
            crate::app_state::AppState::only_shown_changed(d),
            "a level changed is more than what shows"
        );
    }
    done(&mut s, "edit.undo", json!({}), a);
    done(&mut s, "edit.undo", json!({}), a);
    // one step for the two
    done(&mut s, "edit.undo", json!({}), a);
    let t = done(&mut s, "doc.tree", json!({}), a);
    assert!(
        t["components"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c.get("mesh").is_none())
    );
    done(&mut s, "edit.redo", json!({}), a);
    s.settle();
    // the disc made bigger: both meshes made again
    done(
        &mut s,
        "variable.set",
        json!({"name": "r", "value": 45}),
        Some(part.as_str()),
    );
    s.settle();
    let (edited, _) = held(&s);
    assert!(
        edited[&normal_key].1 > fast[&normal_key].1,
        "Normal's again: {edited:?}"
    );
    assert!(edited[&fast_key].1 > f_gen, "Fast's again: {edited:?}");
}

/// A Fast component is drawn in its part's finish as a Normal one is (its
/// looks were sought by the Fast mesh's key, and none found); its Outliner
/// row carries the mark; and its row of Part Performance, right-clicked,
/// lists Normal and Fast for it, its own ticked, and for every use of its
/// part, which set them.
#[test]
fn a_fast_component_keeps_its_finish_its_mark_and_its_menu() {
    use cad_core::assembly::MeshLevel;
    let mut s = engine();
    let part = new_part(&mut s);
    let p = Some(part.as_str());
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "S",
               "shapes": [{"circle": {"centre": [0, 0], "radius": 20}}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Disc", "profile": ["S"], "distance": 5}),
        p,
    );
    done(
        &mut s,
        "body.finish",
        json!({"bodies": ["Disc"], "finish": "Gloss Paint"}),
        p,
    );
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("cad-ui-y2v5-43-look-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let saved = done(
        &mut s,
        "doc.save",
        json!({"path": dir.join("Disc.vola").to_string_lossy(), "replace": true}),
        p,
    );
    let part = saved["name"].as_str().unwrap_or(&part).to_owned();
    let asm = done(&mut s, "doc.new", json!({"kind": "assembly"}), None);
    let asm = asm["name"].as_str().expect("a name").to_owned();
    let a = Some(asm.as_str());
    for _ in 0..3 {
        done(&mut s, "component.insert", json!({"part": part}), a);
    }
    s.settle();
    let names: Vec<String> = uses(&mut s, &asm).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names.len(), 3);
    done(
        &mut s,
        "component.mesh",
        json!({"components": [names[0]], "level": "Fast"}),
        a,
    );
    s.settle();
    let at = |s: &AppState| s.documents.iter().position(|d| d.state.label == asm);
    // each component's object, as the scene and the tree name it
    let object = |s: &AppState, shown: &str| -> ObjectName {
        let d = &s.documents[at(s).unwrap()];
        let a = d.state.assembly.as_ref().expect("an assembly");
        a.components
            .iter()
            .find(|c| c.display_name() == shown)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| panic!("no {shown}"))
    };
    let (first, second) = (object(&s, &names[0]), object(&s, &names[1]));
    // drawn in its finish, as the Normal ones are
    {
        let d = &s.documents[at(&s).unwrap()];
        let looks = |n: &ObjectName| d.scene.get(n).map(|o| o.group_looks.clone());
        let (fast, normal) = (looks(&first), looks(&second));
        assert!(
            fast.as_ref()
                .is_some_and(|l| !l.is_empty() && l.iter().all(Option::is_some)),
            "the Fast one's looks: {fast:?}"
        );
        assert_eq!(fast, normal, "Fast and Normal drawn alike");
    }
    // its row marked, the others not
    s.active_document = at(&s);
    let marked: Vec<ObjectName> = crate::assembly_panels::rows(&s)
        .into_iter()
        .filter(|r| r.mesh_fast)
        .filter_map(|r| r.object)
        .collect();
    assert_eq!(marked, vec![first.clone()]);
    // its row of Part Performance right-clicked
    let r = s.script_run("evaluate.part_performance", Value::Null);
    s.settle();
    assert!(r.is_ok(), "{r:?}");
    let entries = {
        let d = &s.documents[at(&s).unwrap()];
        let row = crate::evaluate::use_rows(d)
            .into_iter()
            .find(|r| r.level == MeshLevel::Fast)
            .expect("its row");
        crate::menus::performance_use(d, &row)
    };
    let items: Vec<&crate::menus::MenuItem> = entries
        .iter()
        .filter_map(|e| match e {
            crate::menus::MenuEntry::Item(i) => Some(i),
            crate::menus::MenuEntry::Separator => None,
        })
        .collect();
    assert!(
        items[0].label.starts_with("Mesh Quality of ") && items[0].command.is_none(),
        "{items:?}"
    );
    let said: Vec<(String, bool)> = items[1..]
        .iter()
        .map(|i| (i.label.clone(), i.checked))
        .collect();
    assert_eq!(said.len(), 4, "{said:?}");
    assert_eq!(
        (&said[0], &said[1]),
        (&("Normal".to_owned(), false), &("Fast".to_owned(), true))
    );
    assert!(said[2].0.starts_with("Normal for All 3 ") && said[3].0.starts_with("Fast for All 3 "));
    let mesh_of = |s: &mut AppState| -> Vec<bool> {
        let t = done(s, "doc.tree", json!({}), Some(asm.as_str()));
        t["components"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["mesh"] == "Fast")
            .collect()
    };
    // Fast for every use of the part, then Normal for its own again
    let (id, args) = items[4].command.clone().expect("a command");
    s.run(id, args);
    s.settle();
    assert_eq!(mesh_of(&mut s), vec![true, true, true]);
    let (id, args) = items[1].command.clone().expect("a command");
    s.run(id, args);
    s.settle();
    assert_eq!(mesh_of(&mut s), vec![false, true, true]);
}

/// What each component uses, by name, in the assembly as it shows.
fn uses(s: &mut AppState, asm: &str) -> Vec<(String, Value)> {
    let t = done(s, "doc.tree", json!({}), Some(asm));
    t["components"]
        .as_array()
        .expect("components")
        .iter()
        .map(|c| {
            (
                c["component"].as_str().unwrap_or_default().to_owned(),
                c.get("configuration").cloned().unwrap_or(Value::Null),
            )
        })
        .collect()
}

/// A component put in using a configuration of its part uses it in every
/// configuration of the assembly, not only the one showing.
#[test]
fn a_component_put_in_as_a_configuration_is_it_in_every_one() {
    let mut s = engine();
    let (part, asm) = configured(&mut s);
    let a = Some(asm.as_str());
    let made = done(
        &mut s,
        "component.insert",
        json!({"part": part, "configuration": "Wide", "at": [0, 100, 0]}),
        a,
    );
    let c = made["component"].as_str().expect("a component").to_owned();
    let wide = |list: Vec<(String, Value)>| {
        list.into_iter()
            .find(|(n, _)| *n == c)
            .map(|(_, used)| used)
            .unwrap_or(Value::Null)
    };
    assert_eq!(wide(uses(&mut s, &asm)), json!("Wide"), "in Default");
    done(
        &mut s,
        "configuration.show",
        json!({"configuration": "Alt"}),
        a,
    );
    assert_eq!(wide(uses(&mut s, &asm)), json!("Wide"), "in Alt");
}

/// A drawing's view of an assembly shows the configuration of the assembly
/// it is set to, whichever the assembly shows: a
/// component left out of that one has no lines in it. Setting it was
/// refused: a drawing showed an assembly only as the assembly showed.
#[test]
fn an_assemblys_view_shows_the_configuration_it_is_set_to() {
    let mut s = engine();
    let (part, asm) = configured(&mut s);
    let a = Some(asm.as_str());
    let moved = done(
        &mut s,
        "component.insert",
        json!({"part": part, "at": [0, 100, 0]}),
        a,
    );
    let moved = moved["component"].as_str().expect("a component").to_owned();
    done(
        &mut s,
        "configuration.make",
        json!({"name": "Compact", "leave_out": [moved]}),
        a,
    );
    done(
        &mut s,
        "configuration.show",
        json!({"configuration": "Default"}),
        a,
    );
    let d = done(
        &mut s,
        "doc.new",
        json!({"kind": "drawing", "of": asm, "views": "none", "paper": "A3"}),
        None,
    );
    let d = d["name"].as_str().expect("a drawing").to_owned();
    let d = Some(d.as_str());
    let top = done(
        &mut s,
        "view.make",
        json!({"kind": "top", "at": [200, 150]}),
        d,
    );
    let view = top["view"].clone();
    // its lines, named by it
    let lines_of = |s: &mut AppState| {
        let got = done(s, "view.elements", json!({"view": view, "kind": "edge"}), d);
        got["elements"].as_array().map_or(0, |all| {
            all.iter()
                .filter(|e| {
                    e["element"]
                        .as_str()
                        .is_some_and(|n| n.starts_with(&format!("{moved}:")))
                })
                .count()
        })
    };
    assert!(lines_of(&mut s) > 0, "in the assembly's default");
    let changed = done(
        &mut s,
        "view.change",
        json!({"views": [view], "configuration": "Compact"}),
        d,
    );
    assert_eq!(changed["configuration"], json!("Compact"), "{changed}");
    assert_eq!(lines_of(&mut s), 0, "left out of Compact");
    let t = done(&mut s, "doc.tree", json!({}), a);
    let showing: Vec<&Value> = t["configurations"]
        .as_array()
        .expect("configurations")
        .iter()
        .filter(|c| c["showing"] == json!(true))
        .map(|c| &c["name"])
        .collect();
    assert_eq!(
        showing,
        [&json!("Default")],
        "the assembly shows what it showed"
    );
}

/// A view of an assembly as a configuration it does not show follows a part
/// configuration only that one uses, changed and saved:
/// the engine reads it from the part's file again and the view projects
/// again on the save. It kept what it drew first.
#[test]
fn an_assemblys_view_follows_a_part_configuration_saved() {
    let mut s = engine();
    let (part, asm) = configured(&mut s);
    let a = Some(asm.as_str());
    let c = uses(&mut s, &asm)[0].0.clone();
    done(
        &mut s,
        "configuration.make",
        json!({"name": "Wide here"}),
        a,
    );
    done(
        &mut s,
        "component.configuration",
        json!({"components": [c], "configuration": "Wide"}),
        a,
    );
    done(
        &mut s,
        "configuration.show",
        json!({"configuration": "Default"}),
        a,
    );
    let d = done(
        &mut s,
        "doc.new",
        json!({"kind": "drawing", "of": asm, "views": "none", "paper": "A3"}),
        None,
    );
    let d = d["name"].as_str().expect("a drawing").to_owned();
    let d = Some(d.as_str());
    let top = done(
        &mut s,
        "view.make",
        json!({"kind": "top", "at": [200, 150]}),
        d,
    );
    let view = top["view"].clone();
    done(
        &mut s,
        "view.change",
        json!({"views": [view], "configuration": "Wide here"}),
        d,
    );
    let longest = |s: &mut AppState| {
        let got = done(s, "view.elements", json!({"view": view, "form": "line"}), d);
        got["elements"].as_array().map_or(0.0, |all| {
            all.iter()
                .filter_map(|e| e["length"].as_f64())
                .fold(0.0, f64::max)
        })
    };
    assert!(
        (longest(&mut s) - 80.0).abs() < 1e-6,
        "Wide: {}",
        longest(&mut s)
    );
    let p = Some(part.as_str());
    done(
        &mut s,
        "configuration.change",
        json!({"configuration": "Wide", "values": {"w": 100}}),
        p,
    );
    done(&mut s, "doc.save", json!({}), p);
    s.settle();
    assert!(
        (longest(&mut s) - 100.0).abs() < 1e-6,
        "Wide changed and saved: {}",
        longest(&mut s)
    );
}

/// The same with the part changed and saved before the drawing is made: the view set to the assembly's other configuration
/// has the part's engine send what that one uses. It drew what the
/// assembly last held of it.
#[test]
fn an_assemblys_view_shows_a_part_configuration_changed_before_it() {
    let mut s = engine();
    let (part, asm) = configured(&mut s);
    let a = Some(asm.as_str());
    let c = uses(&mut s, &asm)[0].0.clone();
    done(
        &mut s,
        "configuration.make",
        json!({"name": "Wide here"}),
        a,
    );
    done(
        &mut s,
        "component.configuration",
        json!({"components": [c], "configuration": "Wide"}),
        a,
    );
    done(
        &mut s,
        "configuration.show",
        json!({"configuration": "Default"}),
        a,
    );
    let p = Some(part.as_str());
    done(
        &mut s,
        "configuration.change",
        json!({"configuration": "Wide", "values": {"w": 100}}),
        p,
    );
    // no drawing shows the assembly apart: the save leaves it alone
    let meshed = |s: &AppState| -> u64 {
        let a = s.documents.iter().find(|d| d.state.label == asm).unwrap();
        a.assembly
            .as_ref()
            .map_or(0, |v| v.generation.values().sum())
    };
    let was = meshed(&s);
    done(&mut s, "doc.save", json!({}), p);
    s.settle();
    assert_eq!(meshed(&s), was, "the assembly meshed again on a save");
    let d = done(
        &mut s,
        "doc.new",
        json!({"kind": "drawing", "of": asm, "views": "none", "paper": "A3"}),
        None,
    );
    let d = d["name"].as_str().expect("a drawing").to_owned();
    let d = Some(d.as_str());
    let top = done(
        &mut s,
        "view.make",
        json!({"kind": "top", "at": [200, 150]}),
        d,
    );
    let view = top["view"].clone();
    done(
        &mut s,
        "view.change",
        json!({"views": [view], "configuration": "Wide here"}),
        d,
    );
    s.settle();
    let got = done(
        &mut s,
        "view.elements",
        json!({"view": view, "form": "line"}),
        d,
    );
    let longest = got["elements"].as_array().map_or(0.0, |all| {
        all.iter()
            .filter_map(|e| e["length"].as_f64())
            .fold(0.0, f64::max)
    });
    assert!((longest - 100.0).abs() < 1e-6, "Wide as changed: {longest}");
}

/// Deleting a configuration an open assembly uses says which of its
/// components did, and the tree says each now misses it, showing its part's
/// default. Both were silent.
#[test]
fn deleting_a_configuration_an_assembly_uses_says_so() {
    let mut s = engine();
    let (part, asm) = configured(&mut s);
    let a = Some(asm.as_str());
    let made = done(
        &mut s,
        "component.insert",
        json!({"part": part, "configuration": "Wide", "at": [0, 100, 0]}),
        a,
    );
    let c = made["component"].as_str().expect("a component").to_owned();
    let gone = done(
        &mut s,
        "configuration.delete",
        json!({"configuration": "Wide"}),
        Some(part.as_str()),
    );
    let note = gone["note"].as_str().unwrap_or_default();
    assert!(note.contains(&format!("{asm}'s {c}")), "{gone}");
    let t = done(&mut s, "doc.tree", json!({}), a);
    let row = t["components"]
        .as_array()
        .expect("components")
        .iter()
        .find(|x| x["component"] == json!(c))
        .cloned()
        .unwrap_or_default();
    assert_eq!(row["missing_configuration"], json!("Wide"), "{row}");
}

/// Setting the configuration a component uses answers the one it now uses,
/// not the one it used: the assembly hears of it from the
/// part's engine only after, and what it last heard of a configuration
/// deleted and made again said the part's default.
#[test]
fn a_components_new_configuration_is_what_its_answer_says() {
    let mut s = engine();
    let (part, asm) = configured(&mut s);
    let a = Some(asm.as_str());
    let p = Some(part.as_str());
    done(
        &mut s,
        "component.insert",
        json!({"part": part, "configuration": "Wide", "at": [0, 100, 0]}),
        a,
    );
    done(
        &mut s,
        "configuration.delete",
        json!({"configuration": "Wide"}),
        p,
    );
    done(
        &mut s,
        "configuration.make",
        json!({"name": "Wide", "values": {"w": 80}}),
        p,
    );
    done(
        &mut s,
        "configuration.show",
        json!({"configuration": "Default"}),
        p,
    );
    let c = uses(&mut s, &asm)[0].0.clone();
    for (to, says) in [(json!("Wide"), "Wide"), (Value::Null, "Default")] {
        let r = done(
            &mut s,
            "component.configuration",
            json!({"components": [c], "configuration": to}),
            a,
        );
        assert_eq!(r["components"][0]["configuration"], json!(says), "{r}");
        assert_eq!(uses(&mut s, &asm)[0].1, json!(says), "the tree after");
    }
}

/// A sketch, a feature or a plane is not given a name another of them has:
/// two of one name made every later call naming it mean two things. Its own name, given again, is no other's.
#[test]
fn a_name_another_has_is_refused() {
    let mut s = engine();
    let p = new_part(&mut s);
    let p = Some(p.as_str());
    let sketch = |name: &str| {
        json!({"on": "Top Plane", "name": name, "shapes": [
            {"circle": {"centre": [0, 0], "radius": 5}, "name": "c"}]})
    };
    done(&mut s, "sketch.make", sketch("S"), p);
    for (action, args) in [
        ("sketch.make", sketch("S")),
        ("sketch.make", sketch("s")),
        ("sketch.make", sketch("Top Plane")),
        (
            "feature.make",
            json!({"tool": "extrude", "name": "S", "profile": ["S"], "distance": 5}),
        ),
    ] {
        let a = ask(&mut s, action, args.clone(), p);
        assert!(!a.ok, "{action} {args} refused");
        let why = a.error.unwrap_or_default();
        assert!(why.contains("Another in this part is called"), "{why}");
    }
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Pin", "profile": ["S"], "distance": 5}),
        p,
    );
    let a = ask(
        &mut s,
        "feature.rename",
        json!({"feature": "Pin", "name": "S"}),
        p,
    );
    assert!(!a.ok, "a rename to another's name is refused");
    done(
        &mut s,
        "feature.rename",
        json!({"feature": "Pin", "name": "Pin"}),
        p,
    );
    // one S: the sketch, used by Pin
    let t = done(&mut s, "doc.tree", json!({}), p);
    let rows = t["features"].as_array().expect("features");
    assert_eq!(rows.len(), 1, "{t}");
    assert_eq!(rows[0]["name"], json!("Pin"), "{t}");
    assert_eq!(rows[0]["sketches"], json!(["S"]), "{t}");
}

/// What another script asks of no document, or of another, is not held by
/// one opening or making a document: each connection asks one at a time,
/// so those queued are other scripts'. A doc.list waited
/// a minute behind a big part's open.
#[test]
fn another_scripts_doc_list_is_not_held_by_a_new_part() {
    let mut s = engine();
    let part = new_part(&mut s);
    let send = |s: &mut AppState, action: &str, doc: Option<&str>| {
        let (answer, answered) = crossbeam_channel::unbounded();
        s.script
            .heard_tx
            .send(socket::Heard {
                request: Request {
                    id: 1,
                    action: action.to_owned(),
                    doc: doc.map(Which::read),
                    terminal: None,
                    args: json!({}),
                },
                answer,
            })
            .expect("the app hears");
        answered
    };
    let made = send(&mut s, "doc.new", None);
    let listed = send(&mut s, "doc.list", None);
    let tree = send(&mut s, "doc.tree", Some(part.as_str()));
    // the new part is asked of its engine, which answers on a later tick
    s.tick(Instant::now());
    assert!(listed.try_recv().is_ok(), "doc.list answered at once");
    assert!(
        tree.try_recv().is_ok(),
        "another part's tree answered at once"
    );
    let deadline = Instant::now() + Duration::from_secs(60);
    while made.try_recv().is_err() {
        assert!(Instant::now() < deadline, "doc.new was not answered");
        s.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Strips one above another, three curves meeting at each end of the one
/// between them: the whole sketch is refused as regions side by side, with
/// how to pick them, not as open; each region picked builds.
#[test]
fn strips_side_by_side_say_to_pick_their_regions() {
    let mut s = engine();
    let p = new_part(&mut s);
    let p = Some(p.as_str());
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "Strips", "shapes": [
            {"arc": {"start": [0, 20], "through": [50, 30], "end": [100, 20]}, "name": "u"},
            {"arc": {"start": [0, 10], "through": [50, 18], "end": [100, 10]}, "name": "m"},
            {"arc": {"start": [0, 0], "through": [50, 5], "end": [100, 0]}, "name": "w"},
            {"line": [[0, 20], [0, 10]], "name": "a"},
            {"line": [[0, 10], [0, 0]], "name": "b"},
            {"line": [[100, 20], [100, 10]], "name": "c"},
            {"line": [[100, 10], [100, 0]], "name": "e"}]}),
        p,
    );
    let whole = ask(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "X", "profile": ["Strips"], "distance": 5}),
        p,
    );
    assert!(!whole.ok);
    let why = whole.error.unwrap_or_default();
    assert!(why.contains("several regions"), "{why}");
    assert!(why.contains("sketch.get"), "{why}");
    let g = done(&mut s, "sketch.get", json!({"sketch": "Strips"}), p);
    let regions = g["regions"].as_array().expect("regions").clone();
    assert_eq!(regions.len(), 2, "{g}");
    let picks: Vec<Value> = regions
        .iter()
        .map(|r| json!({"object": "Strips", "inside": r["inside"]}))
        .collect();
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Both", "profile": picks, "distance": 5}),
        p,
    );
    // the strips' area, between arcs of chord 100 rising 10 and 5: each
    // arc's segment over its chord, R^2 acos((R - h) / R) - (R - h) sqrt(2Rh - h^2)
    let segment = |h: f64| {
        let r = (2500.0 + h * h) / (2.0 * h);
        r * r * ((r - h) / r).acos() - (r - h) * (2.0 * r * h - h * h).sqrt()
    };
    let area = 2000.0 + segment(10.0) - segment(5.0);
    let v: f64 = volumes(&mut s, p.unwrap()).iter().map(|(_, v)| v).sum();
    assert!((v - 5.0 * area).abs() < 1e-6 * v, "{v} for {area}");
}

/// Lines drawn from one end of a projected edge, through a point, to its
/// other end: each of their ends there is joined to the projected edge's
/// end, not left free nor joined to the origin. The edge
/// is a box's from the origin, so one of its ends is there. Moving the free
/// point keeps the lines on the edge's ends.
#[test]
fn ends_drawn_at_a_projected_edges_ends_are_joined_to_them() {
    let mut s = engine();
    let p = new_part(&mut s);
    let p = Some(p.as_str());
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "Base", "shapes": [{"rectangle": {"centre": [20, 15], "size": [40, 30]}, "name": "r"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Box", "profile": ["Base"], "distance": 10}),
        p,
    );
    let edge = done(
        &mut s,
        "element.list",
        json!({"kind": "edge", "along": "x", "y": 0, "z": 0}),
        p,
    );
    let edge = edge[0]["element"].clone();
    let made = done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "Roof", "project": [{"pick": edge, "name": "e"}],
               "shapes": [{"line": [[0, 0], [20, 15]], "name": "a"}, {"line": [[20, 15], [40, 0]], "name": "b"}]}),
        p,
    );
    // the free point alone is left to place
    assert_eq!(made["defined"]["free"], 2, "{made}");
    let g = done(&mut s, "sketch.get", json!({"sketch": "Roof"}), p);
    let joins = |a: &str, b: &str| {
        g["relations"].as_array().unwrap().iter().any(|r| {
            let c = &r["coincident"];
            (c[0] == a && c[1] == b) || (c[0] == b && c[1] == a)
        })
    };
    assert!(joins("Geo1.start", "Geo0.start"), "{}", g["relations"]);
    assert!(joins("Geo2.end", "Geo0.end"), "{}", g["relations"]);
    assert!(!joins("Geo1.start", "origin"), "{}", g["relations"]);
    // the free point moved: the lines' other ends stay on the edge's ends
    done(
        &mut s,
        "sketch.change",
        json!({"sketch": "Roof", "dimensions": [{"distance_y": ["origin", "Geo1.end"], "value": 25}]}),
        p,
    );
    let g = done(&mut s, "sketch.get", json!({"sketch": "Roof"}), p);
    let line = |n: &str| {
        g["shapes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["name"] == n)
            .map(|x| x["line"].clone())
            .unwrap_or_default()
    };
    let near = |v: &Value, x: f64, y: f64| {
        (v[0].as_f64().unwrap() - x).abs() < 1e-9 && (v[1].as_f64().unwrap() - y).abs() < 1e-9
    };
    let (a, b) = (line("Geo1"), line("Geo2"));
    assert!(near(&a[0], 0.0, 0.0) && near(&b[1], 40.0, 0.0), "{a} {b}");
    assert!((a[1][1].as_f64().unwrap() - 25.0).abs() < 1e-9, "{a}");
}

/// A drawing saved before its part changed opens, and the references the
/// change lost are said with the answer, which is done: they were taken as
/// its refusal though the drawing was open.
#[test]
fn a_drawing_whose_model_changed_opens_saying_what_it_lost() {
    let mut s = engine();
    let part = new_part(&mut s);
    let p = Some(part.as_str());
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "Base", "shapes": [{"rectangle": {"centre": [0, 0], "size": [40, 30]}, "name": "r"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Box", "profile": ["Base"], "distance": 10}),
        p,
    );
    // a can beside it, which stays
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "Round", "shapes": [{"circle": {"centre": [100, 0], "radius": 10}, "name": "c"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Can", "profile": ["Round"], "distance": 10}),
        p,
    );
    let dir = std::env::temp_dir().join(format!("cad-ui-y2v5-22-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |n: &str| dir.join(n).to_string_lossy().into_owned();
    done(
        &mut s,
        "doc.save",
        json!({"path": file("box.vola"), "replace": true}),
        p,
    );
    let p = Some("box");
    let d = done(
        &mut s,
        "doc.new",
        json!({"kind": "drawing", "of": "box", "views": "none", "paper": "A3"}),
        None,
    );
    let d = d["name"].as_str().expect("a drawing").to_owned();
    let dd = Some(d.as_str());
    let front = done(
        &mut s,
        "view.make",
        json!({"kind": "front", "at": [150, 150]}),
        dd,
    );
    let view = front["view"].clone();
    let listed = done(&mut s, "view.elements", json!({"view": view}), dd);
    // the box's left side
    let edge = listed["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["from"] == json!([-20.0, 0.0]) && e["to"] == json!([-20.0, 10.0]))
        .and_then(|e| e["element"].as_str())
        .expect("the box's left side")
        .to_owned();
    done(
        &mut s,
        "dimension.make",
        json!({"view": view, "on": [edge]}),
        dd,
    );
    let saved = done(
        &mut s,
        "doc.save",
        json!({"path": file("box drawing.vola"), "replace": true}),
        dd,
    );
    let name = saved["name"].as_str().unwrap_or("box drawing").to_owned();
    done(&mut s, "doc.close", json!({}), Some(name.as_str()));
    // the part changed: the box gone, and every edge with it
    // the part changed: the box gone, the side with it
    done(
        &mut s,
        "feature.delete",
        json!({"features": ["Extrude"]}),
        p,
    );
    done(&mut s, "doc.save", json!({}), p);
    done(&mut s, "doc.close", json!({}), p);
    let opened = ask(
        &mut s,
        "doc.open",
        json!({"path": file("box drawing.vola")}),
        None,
    );
    assert!(opened.ok, "{:?}", opened.error);
    assert_eq!(opened.result["kind"], "drawing", "{}", opened.result);
    let said = opened.said.unwrap_or_default();
    assert!(said.contains("reference was lost"), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A leaf, a Boundary through three arcs that meet at both its ends, comes
/// to a point at each: Thicken and Offset Surface say so, at any thickness,
/// where they said it was thicker than its tightest curve allows and to
/// thicken it less.
#[test]
fn a_surface_that_comes_to_a_point_is_refused_for_that() {
    let mut s = engine();
    let p = new_part(&mut s);
    let p = Some(p.as_str());
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Front Plane", "name": "A", "shapes": [
            {"arc": {"start": [-50, 0], "through": [0, 15], "end": [50, 0]}, "name": "u"},
            {"arc": {"start": [-50, 0], "through": [0, -15], "end": [50, 0]}, "name": "w"}]}),
        p,
    );
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "C", "shapes": [
            {"arc": {"start": [-50, 0], "through": [0, 30], "end": [50, 0]}, "name": "m"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "boundary", "name": "Leaf", "first": ["A:Geo0", "C:Geo0", "A:Geo1"]}),
        p,
    );
    for t in [2.0, 0.5] {
        let a = ask(
            &mut s,
            "feature.make",
            json!({"tool": "thicken", "name": "T", "bodies": ["Leaf"], "thickness": t}),
            p,
        );
        let why = a.error.unwrap_or_default();
        assert!(!a.ok && why.contains("comes to a point"), "{t}: {why}");
        assert!(!why.contains("thicker"), "{t}: {why}");
    }
    let faces = done(&mut s, "element.list", json!({"kind": "face"}), p);
    let o = ask(
        &mut s,
        "feature.make",
        json!({"tool": "offset_surface", "name": "O", "faces": [faces[0]["element"]], "distance": 2}),
        p,
    );
    let why = o.error.unwrap_or_default();
    assert!(!o.ok && why.contains("comes to a point"), "{why}");
}

/// view.make takes what view.change does and a new view uses: ghosts (those
/// left out drawn faint), its hatch, line style, hidden and locked; it said
/// it does not take ghosts.
#[test]
fn a_view_is_made_with_what_view_change_takes() {
    let mut s = engine();
    let part = new_part(&mut s);
    let p = Some(part.as_str());
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "Base", "shapes": [{"rectangle": {"centre": [0, 0], "size": [40, 30]}, "name": "r"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Box", "profile": ["Base"], "distance": 10}),
        p,
    );
    let d = done(
        &mut s,
        "doc.new",
        json!({"kind": "drawing", "of": part, "views": "none", "paper": "A3"}),
        None,
    );
    let d = d["name"].as_str().expect("a drawing").to_owned();
    let d = Some(d.as_str());
    let made = ask(
        &mut s,
        "view.make",
        json!({"kind": "front", "at": [150, 150], "ghosts": true, "locked": true}),
        d,
    );
    assert!(made.ok, "{:?}", made.error);
    assert_eq!(made.result["ghosts"], true, "{}", made.result);
    assert_eq!(made.result["locked"], true, "{}", made.result);
}

/// An argument a request does not take is refused in a line naming it and
/// what it takes, with no forty lines of help under it;
/// one named nearly right is taken as meant.
#[test]
fn an_argument_not_taken_is_refused_in_a_line() {
    let mut s = engine();
    let p = new_part(&mut s);
    let a = ask(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "curves": []}),
        Some(p.as_str()),
    );
    let why = a.error.unwrap_or_default();
    assert!(
        why.starts_with("It does not take curves: it takes "),
        "{why}"
    );
    assert!(
        why.contains("shapes") && why.contains("help sketch.make"),
        "{why}"
    );
    assert!(
        !why.contains('\n') && a.detail.is_none(),
        "{why} {:?}",
        a.detail
    );
}

/// Knit of two walls that meet at an edge, asked for a solid, is refused
/// saying how many edges are left open and near where, and naming the
/// choice as the tool has it, Result; it named a Create solid there is no
/// such input for.
#[test]
fn a_knit_that_does_not_close_says_where_it_is_open() {
    let mut s = engine();
    let p = new_part(&mut s);
    let p = Some(p.as_str());
    for (name, line) in [("A", [[0, 0], [10, 0]]), ("B", [[10, 0], [10, 10]])] {
        done(
            &mut s,
            "sketch.make",
            json!({"on": "Top Plane", "name": name, "shapes": [{"line": line, "name": "l"}]}),
            p,
        );
        done(
            &mut s,
            "feature.make",
            json!({"tool": "extrude", "name": format!("Wall{name}"), "profile": [name], "distance": 5, "result": "surface"}),
            p,
        );
    }
    let a = ask(
        &mut s,
        "feature.make",
        json!({"tool": "knit", "name": "K", "surfaces": ["WallA", "WallB"], "knit_result": "solid"}),
        p,
    );
    let why = a.error.unwrap_or_default();
    assert!(!a.ok, "{why}");
    assert!(why.contains("6 edges are open"), "{why}");
    assert!(
        why.contains("Result to Surface") && !why.contains("Create solid"),
        "{why}"
    );
}

/// A part's picture is framed round what shows: with one of two bodies far
/// apart hidden, the scene the picture draws is boxed round the other alone.
#[test]
fn a_picture_frames_what_shows() {
    let mut s = engine();
    let p = new_part(&mut s);
    let p = Some(p.as_str());
    for (name, x) in [("Near", 0), ("Far", 300)] {
        done(
            &mut s,
            "sketch.make",
            json!({"on": "Top Plane", "name": format!("S{name}"), "shapes": [{"rectangle": {"centre": [x, 0], "size": [20, 20]}, "name": "r"}]}),
            p,
        );
        done(
            &mut s,
            "feature.make",
            json!({"tool": "extrude", "name": name, "profile": [format!("S{name}")], "distance": 10}),
            p,
        );
    }
    done(
        &mut s,
        "body.show",
        json!({"bodies": ["Far"], "show": false}),
        p,
    );
    let name = p.unwrap().to_owned();
    // the scene as the picture takes it (`script_picture`)
    let d = s
        .documents
        .iter_mut()
        .find(|d| d.state.label == name)
        .expect("the part");
    crate::part_state::sync_scene(d);
    let [lo, hi] = d.scene.picture().bounds().expect("something shows");
    assert!(hi[0] < 100.0, "framed round the hidden body: {lo:?} {hi:?}");
    assert!(
        lo[0] < -9.0 && hi[0] > 9.0,
        "round the one that shows: {lo:?} {hi:?}"
    );
}

/// A pattern's copies of a cut limited to one block keep to that block,
/// wherever they land, as a Mirror's do: the second block, under a copy, is
/// not cut. The pattern's own Bodies box naming the second block cuts it.
#[test]
fn a_pattern_of_a_limited_cut_keeps_to_its_bodies() {
    let mut s = engine();
    let part = new_part(&mut s);
    let p = Some(part.as_str());
    for (name, x) in [("A", -20), ("B", 20)] {
        done(
            &mut s,
            "sketch.make",
            json!({"on": "Top Plane", "name": format!("S{name}"), "shapes": [{"rectangle": {"centre": [x, 0], "size": [20, 20]}, "name": "r"}]}),
            p,
        );
        done(
            &mut s,
            "feature.make",
            json!({"tool": "extrude", "name": name, "profile": [format!("S{name}")], "distance": 10}),
            p,
        );
    }
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "SHole", "shapes": [{"circle": {"centre": [-20, 0], "radius": 3}, "name": "c"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Hole", "profile": ["SHole"], "distance": 20, "operation": "cut", "only": ["A"]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "linear_pattern", "name": "Row", "features": ["Hole"], "direction": "Right Plane", "spacing": 40, "count": 2}),
        p,
    );
    let hole = 4000.0 - 90.0 * std::f64::consts::PI;
    let whole = |v: &[(String, f64)]| {
        let mut x: Vec<f64> = v.iter().map(|(_, v)| *v).collect();
        x.sort_by(f64::total_cmp);
        x
    };
    let v = volumes(&mut s, &part);
    let got = whole(&v);
    assert!(
        got.len() == 2 && near(got[0], hole) && near(got[1], 4000.0),
        "the second block is cut: {v:?}"
    );
    done(
        &mut s,
        "feature.change",
        json!({"feature": "Row", "only": ["B"]}),
        p,
    );
    let v = volumes(&mut s, &part);
    let got = whole(&v);
    assert!(
        got.len() == 2 && near(got[0], hole) && near(got[1], hole),
        "its own box names the second block: {v:?}"
    );
}

/// A pattern's copies of a boss merge into what they touch, as the boss
/// does: a peg through the first of two blocks, patterned so that a copy
/// lands on the second block and another on nothing. The second block takes
/// its copy (4000 and the peg's 5 mm above it); the third is a body of its
/// own. It was a body over the second block, which stayed as it was.
#[test]
fn a_pattern_of_a_boss_merges_into_what_its_copies_touch() {
    let mut s = engine();
    let part = new_part(&mut s);
    let p = Some(part.as_str());
    for (name, x) in [("A", -20), ("B", 20)] {
        done(
            &mut s,
            "sketch.make",
            json!({"on": "Top Plane", "name": format!("S{name}"), "shapes": [{"rectangle": {"centre": [x, 0], "size": [20, 20]}, "name": "r"}]}),
            p,
        );
        done(
            &mut s,
            "feature.make",
            json!({"tool": "extrude", "name": name, "profile": [format!("S{name}")], "distance": 10}),
            p,
        );
    }
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "SPeg", "shapes": [{"circle": {"centre": [-20, 0], "radius": 3}, "name": "c"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Peg", "profile": ["SPeg"], "distance": 15, "operation": "add"}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "linear_pattern", "name": "Row", "features": ["Peg"], "direction": "Right Plane", "spacing": 40, "count": 3}),
        p,
    );
    let peg = 9.0 * std::f64::consts::PI;
    let v = volumes(&mut s, &part);
    let mut got: Vec<f64> = v.iter().map(|(_, v)| *v).collect();
    got.sort_by(f64::total_cmp);
    assert!(
        got.len() == 3
            && near(got[0], 15.0 * peg)
            && near(got[1], 4000.0 + 5.0 * peg)
            && near(got[2], 4000.0 + 5.0 * peg),
        "the second block takes its copy, the third copy apart: {v:?}"
    );
}

/// A hole cuts every body its bores take from, as an extrude's cut does: a
/// block resting on a smaller one, a hole through all on the top block's
/// face drills the block under it too. Its Bodies to cut box naming the top
/// block drills that alone. A blind hole as deep as the top block takes its
/// drill point's cone (118°) from the block under it. It drilled the body it
/// was on alone.
#[test]
fn a_hole_cuts_every_body_its_bores_take_from() {
    let mut s = engine();
    let part = new_part(&mut s);
    let p = Some(part.as_str());
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "SA", "shapes": [{"rectangle": {"centre": [0, 0], "size": [30, 30]}, "name": "r"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "A", "profile": ["SA"], "distance": 10}),
        p,
    );
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "SB", "shapes": [{"rectangle": {"centre": [0, 0], "size": [20, 20]}, "name": "r"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "B", "profile": ["SB"], "distance": -10, "merge": false}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "hole", "name": "H", "positions": [{"find": {"normal": "z", "largest": 1}, "at": [0, 0, 10]}], "end": "through_all"}),
        p,
    );
    let sorted = |s: &mut AppState| {
        let v = volumes(s, &part);
        let mut x: Vec<f64> = v.iter().map(|(_, v)| *v).collect();
        x.sort_by(f64::total_cmp);
        (x, v)
    };
    let (top, under) = (9000.0, 4000.0);
    let (x, v) = sorted(&mut s);
    // an M6 clearance hole's bore takes the same from each 10 mm block
    let bore = top - x[1];
    assert!(
        x.len() == 2 && bore > 200.0 && near(x[0], under - bore),
        "both drilled: {v:?}"
    );
    done(
        &mut s,
        "feature.change",
        json!({"feature": "H", "only": ["A"]}),
        p,
    );
    let (x, v) = sorted(&mut s);
    assert!(
        near(x[0], under) && near(x[1], top - bore),
        "the top block alone: {v:?}"
    );
    done(
        &mut s,
        "feature.change",
        json!({"feature": "H", "only": [], "end": "blind", "depth": 10}),
        p,
    );
    let (x, v) = sorted(&mut s);
    let r2 = bore / (10.0 * std::f64::consts::PI);
    let point = std::f64::consts::PI * r2 * (r2.sqrt() / 59f64.to_radians().tan()) / 3.0;
    assert!(
        near(x[0], under - point) && near(x[1], top - bore),
        "a blind hole's drill point in the block under it: {v:?}"
    );
}

/// A hole clicked on the upper of two stacked bodies is on that body, the
/// one made second: a blind hole there drills it and leaves the block under
/// it whole. Its places are kept in a sketch on the face, and the body was
/// taken as the first one the line through them met, the block made first
/// under it: the blind hole was refused as not reaching it.
#[test]
fn a_hole_on_the_upper_of_two_stacked_bodies_drills_it() {
    let mut s = engine();
    let part = new_part(&mut s);
    let p = Some(part.as_str());
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "SA", "shapes": [{"rectangle": {"centre": [0, 0], "size": [20, 20]}, "name": "r"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "A", "profile": ["SA"], "distance": 10}),
        p,
    );
    done(
        &mut s,
        "sketch.make",
        json!({"on": {"find": {"normal": "z", "largest": 1}}, "name": "SB", "shapes": [{"rectangle": {"centre": [0, 0], "size": [30, 30]}, "name": "r"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "B", "profile": ["SB"], "distance": 10, "merge": false}),
        p,
    );
    let (under, top) = (4000.0, 9000.0);
    done(
        &mut s,
        "feature.make",
        json!({"tool": "hole", "name": "H", "positions": [{"find": {"normal": "z", "largest": 1}, "at": [0, 0, 20]}], "end": "through_all"}),
        p,
    );
    let v = volumes(&mut s, &part);
    assert_eq!(v.len(), 2, "{v:?}");
    // the top block, made second, is H[2]; an M6 clearance bore through
    // each 10 mm block takes the same from both
    let bore = top - v[1].1;
    assert!(
        bore > 200.0 && near(v[0].1, under - bore),
        "both drilled: {v:?}"
    );
    done(
        &mut s,
        "feature.change",
        json!({"feature": "H", "end": "blind", "depth": 5}),
        p,
    );
    let v = volumes(&mut s, &part);
    let r2 = bore / (10.0 * std::f64::consts::PI);
    let point = std::f64::consts::PI * r2 * (r2.sqrt() / 59f64.to_radians().tan()) / 3.0;
    assert!(
        near(v[0].1, under) && near(v[1].1, top - bore / 2.0 - point),
        "half way into the top block, the one under it whole: {v:?}"
    );
}

/// One fillet rounds edges on several bodies, each on its own body: two blocks apart, every vertical edge of both
/// rounded in one feature. A fillet after it on one of them builds on it, so
/// a change to the first reaches it; edited back to one block's edges, it
/// is a fillet of that block alone. It was refused: "A fillet rounds edges
/// of one body".
#[test]
fn a_fillet_rounds_edges_on_several_bodies() {
    let mut s = engine();
    let part = new_part(&mut s);
    let p = Some(part.as_str());
    for (name, centre, size, merge) in [("A", 0, 20, true), ("B", 50, 30, false)] {
        done(
            &mut s,
            "sketch.make",
            json!({"on": "Top Plane", "name": format!("S{name}"), "shapes": [{"rectangle": {"centre": [centre, 0], "size": [size, size]}, "name": "r"}]}),
            p,
        );
        done(
            &mut s,
            "feature.make",
            json!({"tool": "extrude", "name": name, "profile": [format!("S{name}")], "distance": 10, "merge": merge}),
            p,
        );
    }
    // four vertical edges 10 long rounded at r take 4 (r² - πr²/4) 10
    let rounds = |r: f64| 40.0 * r * r * (1.0 - std::f64::consts::FRAC_PI_4);
    done(
        &mut s,
        "feature.make",
        json!({"tool": "fillet", "name": "F", "edges": [{"find": {"kind": "edge", "along": "z"}}], "radius": 2}),
        p,
    );
    let v = volumes(&mut s, &part);
    assert!(
        v.len() == 2 && near(v[0].1, 4000.0 - rounds(2.0)) && near(v[1].1, 9000.0 - rounds(2.0)),
        "both blocks rounded: {v:?}"
    );
    // the top of the wider block rounded after it, on its rounded edges
    done(
        &mut s,
        "feature.make",
        json!({"tool": "fillet", "name": "G", "edges": [{"find": {"normal": "z", "largest": 1}}], "radius": 1}),
        p,
    );
    let g = volumes(&mut s, &part);
    assert!(
        near(g[0].1, v[0].1) && g[1].1 < v[1].1 - 1.0,
        "the wider block's top rounded too: {g:?}"
    );
    done(
        &mut s,
        "feature.change",
        json!({"feature": "F", "radius": 3}),
        p,
    );
    let w = volumes(&mut s, &part);
    assert!(
        near(w[0].1, 4000.0 - rounds(3.0)) && (w[1].1 - g[1].1).abs() > 1.0,
        "the change reaches the fillet after it: {w:?}"
    );
    done(
        &mut s,
        "feature.change",
        json!({"feature": "F", "edges": [{"find": {"kind": "edge", "along": "z", "body": "A"}}]}),
        p,
    );
    let x = volumes(&mut s, &part);
    assert!(
        near(x[0].1, 4000.0 - rounds(3.0)) && x[1].1 > w[1].1 + 1.0,
        "one block's edges alone: {x:?}"
    );
    // a chamfer the same: the bottom edges of both blocks
    done(
        &mut s,
        "feature.make",
        json!({"tool": "fillet", "type": "chamfer", "name": "C", "edges": [{"find": {"kind": "edge", "along": "x", "z": 0}}], "size": 1}),
        p,
    );
    let c = volumes(&mut s, &part);
    assert!(
        c[0].1 < x[0].1 - 1.0 && c[1].1 < x[1].1 - 1.0,
        "both blocks chamfered: {c:?}"
    );
}

/// A move's line through two points takes variables, as its other values
/// do: a block turned half round a line along X at
/// Y = w lands mirrored about it, and moves with w; a scale's line the
/// same. They were refused: "Its from_y cannot follow a variable: type a
/// number".
#[test]
fn a_moves_line_points_follow_variables() {
    let mut s = engine();
    let part = new_part(&mut s);
    let p = Some(part.as_str());
    done(&mut s, "variable.set", json!({"name": "w", "value": 10}), p);
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "SA", "shapes": [{"rectangle": {"centre": [0, 0], "size": [20, 20]}, "name": "r"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "A", "profile": ["SA"], "distance": 10}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "move_bodies", "name": "M", "bodies": ["A"], "how": "rotate", "about": "line",
               "from_x": 0, "from_y": "=w", "from_z": 0, "to_x": 1, "to_y": "=w", "to_z": 0, "angle": 180}),
        p,
    );
    let centre = |s: &mut AppState| {
        let m = done(s, "part.mass", json!({}), p);
        let c = &m["bodies"][0]["centre"];
        [
            c[0].as_f64().unwrap_or(f64::NAN),
            c[1].as_f64().unwrap_or(f64::NAN),
            c[2].as_f64().unwrap_or(f64::NAN),
        ]
    };
    let c = centre(&mut s);
    assert!(
        near(c[0], 0.0) && near(c[1], 20.0) && near(c[2], -5.0),
        "half round the line at Y = 10: {c:?}"
    );
    done(&mut s, "variable.set", json!({"name": "w", "value": 25}), p);
    let c = centre(&mut s);
    assert!(
        near(c[0], 0.0) && near(c[1], 50.0) && near(c[2], -5.0),
        "the line moved with w: {c:?}"
    );
    // a scale along a line from a point at X = w: twice along X, the
    // block's centre twice as far from w
    done(
        &mut s,
        "feature.make",
        json!({"tool": "scale", "name": "K", "bodies": ["M"], "scale_about": "line", "uniform": false,
               "from_x": "=w", "from_y": 0, "from_z": 0, "to_x": "=w+1", "to_y": 0, "to_z": 0,
               "x": 2, "y": 1, "z": 1}),
        p,
    );
    let c = centre(&mut s);
    assert!(near(c[0], -25.0), "twice as far from X = 25: {c:?}");
    done(&mut s, "variable.set", json!({"name": "w", "value": 10}), p);
    let c = centre(&mut s);
    assert!(
        near(c[0], -10.0) && near(c[1], 20.0),
        "the scale's line moved with w: {c:?}"
    );
}

/// A curve's edges are measured and listed, as a body's are: a Projected Curve where a line on the Top Plane
/// meets one on the Front Plane is a straight edge 20 long, listed by
/// element.list with body naming it, measured by its name and its edge's,
/// and its distance to the block below it measured. measure said "Nothing
/// is called Wire:Edge1", element.list "Wire is not a body".
#[test]
fn a_curves_edges_are_measured_and_listed() {
    let mut s = engine();
    let part = new_part(&mut s);
    let p = Some(part.as_str());
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "Block", "shapes": [{"rectangle": {"centre": [0, 0], "size": [20, 20]}, "name": "r"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "B", "profile": ["Block"], "distance": -4}),
        p,
    );
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "SA", "shapes": [{"line": [[-10, 5], [10, 5]], "name": "a"}]}),
        p,
    );
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Front Plane", "name": "SB", "shapes": [{"line": [[-10, 3], [10, 3]], "name": "b"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "projected_curve", "name": "Wire", "sketches": ["SA", "SB"]}),
        p,
    );
    let listed = done(
        &mut s,
        "element.list",
        json!({"body": "Wire", "kind": "edge"}),
        p,
    );
    let edges = listed.as_array().expect("a list");
    assert!(
        edges.len() == 1
            && edges[0]["element"] == "Wire:Edge1"
            && edges[0]["curve"] == "Wire"
            && near(edges[0]["length"].as_f64().unwrap_or(0.0), 20.0),
        "its one edge, 20 long: {listed}"
    );
    let m = done(&mut s, "measure", json!({"a": "Wire:Edge1"}), p);
    assert!(
        near(m["length"].as_f64().unwrap_or(0.0), 20.0),
        "measured by name: {m}"
    );
    // the block's top is at Z = 0, the curve at Z = 3
    let d = done(
        &mut s,
        "measure",
        json!({"a": "Wire:Edge1", "b": {"find": {"normal": "z", "largest": 1}}}),
        p,
    );
    assert!(
        near(d["distance"].as_f64().unwrap_or(0.0), 3.0),
        "3 above the block: {d}"
    );
    let a = ask(&mut s, "measure", json!({"a": "Wire"}), p);
    assert!(
        !a.ok && a.error.as_deref().is_some_and(|e| e.contains("Wire:Edge1")),
        "a curve whole says how to name its edges: {:?}",
        a.error
    );
}

/// A lofted barrel seen from the side: its curved outlines are listed with
/// their extremes, and a dimension between the right one's right and the
/// left one's left is its widest, the middle section's diameter. A curved outline was left out, so nothing could be
/// dimensioned on it.
#[test]
fn a_curved_outlines_extremes_are_listed_and_dimensioned() {
    let mut s = engine();
    let part = new_part(&mut s);
    let p = Some(part.as_str());
    done(&mut s, "variable.set", json!({"name": "r", "value": 25}), p);
    for (name, offset) in [("P30", 30), ("P60", 60)] {
        done(
            &mut s,
            "feature.make",
            json!({"tool": "plane", "name": name, "refs": ["Top Plane"], "offset": offset}),
            p,
        );
    }
    for (name, on, r) in [
        ("S0", "Top Plane", "10"),
        ("S30", "P30", "=r"),
        ("S60", "P60", "10"),
    ] {
        done(
            &mut s,
            "sketch.make",
            json!({"on": on, "name": name,
                   "shapes": [{"circle": {"centre": [0, 0], "radius": 10}, "name": "c"}],
                   "dimensions": [{"radius": "c", "value": r}]}),
            p,
        );
    }
    done(
        &mut s,
        "feature.make",
        json!({"tool": "loft", "name": "Barrel", "profiles": ["S0", "S30", "S60"]}),
        p,
    );
    let d = done(
        &mut s,
        "doc.new",
        json!({"kind": "drawing", "of": part, "views": "none", "paper": "A3"}),
        None,
    );
    let d = d["name"].as_str().expect("a drawing").to_owned();
    let d = Some(d.as_str());
    let front = done(
        &mut s,
        "view.make",
        json!({"kind": "front", "at": [150, 150]}),
        d,
    );
    let view = front["view"].clone();
    let listed = done(
        &mut s,
        "view.elements",
        json!({"view": view, "kind": "outline"}),
        d,
    );
    let curved: Vec<&Value> = listed["elements"]
        .as_array()
        .expect("elements")
        .iter()
        .filter(|x| x["form"] != "line" && x.get("right").is_some())
        .collect();
    assert_eq!(curved.len(), 2, "its left and right outlines: {listed}");
    let x_of = |v: &Value, k: &str| v[k][0].as_f64().unwrap_or(f64::NAN);
    let (left, right) = if x_of(curved[0], "right") > x_of(curved[1], "right") {
        (curved[1], curved[0])
    } else {
        (curved[0], curved[1])
    };
    assert!((x_of(right, "right") - 25.0).abs() < 0.5, "{right}");
    assert!((x_of(left, "left") + 25.0).abs() < 0.5, "{left}");
    let name = |v: &Value| v["element"].as_str().expect("a name").to_owned();
    let made = done(
        &mut s,
        "dimension.make",
        json!({"view": view, "on": [format!("{}.right", name(right)), format!("{}.left", name(left))],
               "kind": "horizontal"}),
        d,
    );
    assert!(
        (made["value"].as_f64().unwrap_or(0.0) - 50.0).abs() < 0.5,
        "the barrel's widest: {made}"
    );
    // the barrel made wider: the dimension follows its outlines as drawn now
    done(&mut s, "variable.set", json!({"name": "r", "value": 30}), p);
    s.settle();
    let now = done(
        &mut s,
        "annotation.get",
        json!({"annotation": made["id"]}),
        d,
    );
    assert!(
        (now["value"].as_f64().unwrap_or(0.0) - 60.0).abs() < 0.5,
        "the barrel's widest once wider: {now}"
    );
    // the outline whole is no point
    let whole = ask(
        &mut s,
        "dimension.make",
        json!({"view": view, "on": [name(right), name(left)]}),
        d,
    );
    assert!(
        !whole.ok && whole.error.as_deref().is_some_and(|e| e.contains(".top, ")),
        "a curved outline whole is refused, naming its extremes: {:?}",
        whole.error
    );
    // from above, its outline is one closed run round the middle section
    let top = done(
        &mut s,
        "view.make",
        json!({"kind": "top", "at": [300, 150]}),
        d,
    );
    let view = top["view"].clone();
    let listed = done(
        &mut s,
        "view.elements",
        json!({"view": view, "kind": "outline"}),
        d,
    );
    let round: Vec<&Value> = listed["elements"]
        .as_array()
        .expect("elements")
        .iter()
        .filter(|x| x.get("right").is_some())
        .collect();
    assert_eq!(round.len(), 1, "one outline round it: {listed}");
    let face = name(round[0]);
    let across = done(
        &mut s,
        "dimension.make",
        json!({"view": view, "on": [format!("{face}.right"), format!("{face}.left")],
               "kind": "horizontal"}),
        d,
    );
    assert!(
        (across["value"].as_f64().unwrap_or(0.0) - 60.0).abs() < 0.5,
        "across it from above: {across}"
    );
    done(&mut s, "variable.set", json!({"name": "r", "value": 25}), p);
    s.settle();
    let now = done(
        &mut s,
        "annotation.get",
        json!({"annotation": across["id"]}),
        d,
    );
    assert!(
        (now["value"].as_f64().unwrap_or(0.0) - 50.0).abs() < 0.5,
        "across it from above once narrower: {now}"
    );
}

/// A Mirror of features has a Bodies to change box, as the patterns have: a hole through block A mirrored onto B and onto C,
/// which stands over B with a gap. Empty, the image cuts both, as before;
/// naming B, C stays whole; naming C, B does. With the hole limited to A,
/// whose image keeps to A, the box naming B cuts B.
#[test]
fn a_mirror_of_features_keeps_to_its_bodies_to_change() {
    let mut s = engine();
    let part = new_part(&mut s);
    let p = Some(part.as_str());
    done(
        &mut s,
        "feature.make",
        json!({"tool": "plane", "name": "P12", "refs": ["Top Plane"], "offset": 12}),
        p,
    );
    for (name, on, x, h) in [
        ("A", "Top Plane", -20, 10),
        ("B", "Top Plane", 20, 10),
        ("C", "P12", 20, 8),
    ] {
        done(
            &mut s,
            "sketch.make",
            json!({"on": on, "name": format!("S{name}"), "shapes": [{"rectangle": {"centre": [x, 0], "size": [20, 20]}, "name": "r"}]}),
            p,
        );
        done(
            &mut s,
            "feature.make",
            json!({"tool": "extrude", "name": name, "profile": [format!("S{name}")], "distance": h}),
            p,
        );
    }
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "SHole", "shapes": [{"circle": {"centre": [-20, 0], "radius": 3}, "name": "c"}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Hole", "profile": ["SHole"], "distance": 20, "operation": "cut"}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "mirror", "name": "Image", "features": ["Hole"], "plane": "Right Plane"}),
        p,
    );
    let pi = std::f64::consts::PI;
    let (b, c) = (4000.0, 3200.0);
    let (bored, c_bored) = (4000.0 - 90.0 * pi, 3200.0 - 72.0 * pi);
    let sorted = |s: &mut AppState| {
        let mut x: Vec<f64> = volumes(s, &part).iter().map(|(_, v)| *v).collect();
        x.sort_by(f64::total_cmp);
        x
    };
    let is = |got: &[f64], want: [f64; 3]| {
        let mut want = want.to_vec();
        want.sort_by(f64::total_cmp);
        got.len() == 3 && got.iter().zip(&want).all(|(g, w)| near(*g, *w))
    };
    let got = sorted(&mut s);
    assert!(
        is(&got, [bored, bored, c_bored]),
        "empty, B and C cut: {got:?}"
    );
    done(
        &mut s,
        "feature.change",
        json!({"feature": "Image", "only": ["B"]}),
        p,
    );
    let got = sorted(&mut s);
    assert!(
        is(&got, [bored, bored, c]),
        "naming B, C stays whole: {got:?}"
    );
    // editing it fills its box
    let read = done(&mut s, "feature.get", json!({"feature": "Image"}), p);
    assert_eq!(read["only"], json!(["B"]), "read back as named: {read}");
    done(
        &mut s,
        "feature.change",
        json!({"feature": "Image", "only": ["C"]}),
        p,
    );
    let got = sorted(&mut s);
    assert!(
        is(&got, [bored, b, c_bored]),
        "naming C, B stays whole: {got:?}"
    );
    done(
        &mut s,
        "feature.change",
        json!({"feature": "Hole", "only": ["A"]}),
        p,
    );
    done(
        &mut s,
        "feature.change",
        json!({"feature": "Image", "only": ["B"]}),
        p,
    );
    let got = sorted(&mut s);
    assert!(
        is(&got, [bored, bored, c]),
        "the hole limited to A, the box naming B cuts B: {got:?}"
    );
}

/// A refusal's details are the app's words, OCCT's left to the log: a fillet too big for its edges said
/// "StdFail_NotDone: BRep_API: command not done" under its sentence.
#[test]
fn a_refusals_details_carry_no_words_of_occts() {
    let mut s = engine();
    let part = new_part(&mut s);
    let p = Some(part.as_str());
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "Plate", "shapes": [{"rectangle": {"centre": [0, 0], "size": [40, 20]}}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "extrude", "name": "Block", "profile": ["Plate"], "distance": 10}),
        p,
    );
    let a = ask(
        &mut s,
        "feature.make",
        json!({"tool": "fillet", "name": "Round", "edges": {"find": {"kind": "edge", "z": 10}}, "radius": 15}),
        p,
    );
    let why = a.error.unwrap_or_default();
    assert!(!a.ok && why.contains("does not fit"), "{why}");
    let detail = a.detail.unwrap_or_default();
    assert!(
        !detail.contains("StdFail")
            && !detail.contains("BRep_API")
            && !detail.contains("Standard_"),
        "{detail}"
    );
}

/// A tube swept along a closed Projected Curve, a circle on one plane and a
/// wave on another, closes on itself: the curve came in two
/// pieces meeting at slight corners, so the sweep could not join its end to its
/// start and was refused as passing through itself. Its volume is the
/// profile's area along the loop's length.
#[test]
fn a_tube_along_a_closed_projected_curve_closes() {
    let mut s = engine();
    let part = new_part(&mut s);
    let p = Some(part.as_str());
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Front Plane", "name": "Ring", "shapes": [{"circle": {"centre": [0, 0], "radius": 100}}]}),
        p,
    );
    let wave: Vec<[f64; 2]> = (0..9)
        .map(|i| {
            [
                -140.0 + 280.0 * f64::from(i) / 8.0,
                20.0 * (f64::from(i) * 1.3).sin(),
            ]
        })
        .collect();
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Top Plane", "name": "Wave", "shapes": [{"spline": {"points": wave}}]}),
        p,
    );
    done(
        &mut s,
        "feature.make",
        json!({"tool": "projected_curve", "name": "Loop", "sketches": ["Ring", "Wave"]}),
        p,
    );
    // one closed edge, its length the loop's
    let edge = done(&mut s, "measure", json!({"a": "Loop:Edge1"}), p);
    let length = edge["length"].as_f64().expect("a length");
    let second = ask(&mut s, "measure", json!({"a": "Loop:Edge2"}), p);
    assert!(!second.ok, "a second piece: {}", second.result);
    done(
        &mut s,
        "feature.make",
        json!({"tool": "plane", "name": "Square", "refs": ["Loop:Edge1"], "plane_method": "normal_to_curve"}),
        p,
    );
    done(
        &mut s,
        "sketch.make",
        json!({"on": "Square", "name": "Section", "shapes": [{"circle": {"centre": [0, 0], "radius": 4}}]}),
        p,
    );
    let a = ask(
        &mut s,
        "feature.make",
        json!({"tool": "sweep", "name": "Tube", "profile": ["Section"], "path": ["Loop"]}),
        p,
    );
    assert!(a.ok, "{:?} {:?}", a.error, a.detail);
    let v = volumes(&mut s, &part);
    let tube = std::f64::consts::PI * 4.0 * 4.0 * length;
    assert!(
        v.len() == 1 && (v[0].1 - tube).abs() < 0.005 * tube,
        "{v:?} against {tube:.0} mm3 along {length:.2} mm"
    );
}
