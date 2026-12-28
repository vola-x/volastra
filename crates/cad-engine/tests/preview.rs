//! A tool's preview as the app plays it: a transaction, the feature made, then updated at
//! every drag step or typed value, its shapes asked again after each
//! (`shape.tessellate`'s `tool`, `before`, `result` and `removed`, as
//! `app_state::preview_shape` asks them). Each answer is the build just
//! made: the mesh store kept a feature's own shape and a sketch's wires by
//! their object alone, so a drag showed the first build at every step, and a cut's preview had nothing for what it
//! takes away.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::*;
use serde_json::{Value, json};

fn shape(e: &mut Engine, doc: DocId, object: &str, part: &str) -> Value {
    call(
        e,
        "shape.tessellate",
        json!({"doc": doc, "object": object, "part": part,
               "linear_deflection": 0.1, "angular_deflection": 15.0}),
    )
}

/// `[min, max]` of a mesh's bounds.
fn bounds(v: &Value) -> [[f64; 3]; 2] {
    serde_json::from_value(v["bbox"].clone()).unwrap()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn extrude(sketch: &str, operation: &str, length: f64) -> Value {
    decided(
        json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": length}, "options": {"end": "blind", "operation": operation}}),
    )
}

#[test]
fn an_extrudes_preview_follows_every_drag_step() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Preview");
    let sketch = rectangle(&mut e, doc, 0.0, 0.0, 20.0, 10.0);
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Boss-Extrude"}),
    );
    let made = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": extrude(&sketch, "auto", 10.0)}),
    );
    let f = made["feature"].as_str().unwrap().to_owned();
    assert!(near(bounds(&shape(&mut e, doc, &f, "tool"))[1][2], 10.0));
    // the handle dragged up and back down, and a typed value
    for length in [14.0, 22.5, 30.0, 12.0, 10.0, 47.25] {
        let r = call(
            &mut e,
            "feature.update",
            json!({"doc": doc, "feature": f, "call": extrude(&sketch, "auto", length)}),
        );
        assert_eq!(r["recompute"]["ok"], true, "{r}");
        let tool = bounds(&shape(&mut e, doc, &f, "tool"));
        assert!(near(tool[1][2], length), "the tool at {length}: {tool:?}");
        let result = bounds(&shape(&mut e, doc, &f, "result"));
        assert!(
            near(result[1][2], length),
            "the part at {length}: {result:?}"
        );
        // the first feature has nothing before it
        assert!(
            shape(&mut e, doc, &f, "before")["faces"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
    call(&mut e, "doc.transaction_abort", json!({"doc": doc}));
    assert!(
        shape(&mut e, doc, "Part", "result")["faces"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_cuts_preview_shows_what_it_takes_away_at_every_step() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Preview");
    boss(&mut e, doc, 0.0, 0.0, 40.0, 20.0, 30.0);
    // a pocket from the bottom face up into the box
    let sketch = rectangle(&mut e, doc, 10.0, 5.0, 10.0, 8.0);
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Cut-Extrude"}),
    );
    let made = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": extrude(&sketch, "cut", 5.0)}),
    );
    let f = made["feature"].as_str().unwrap().to_owned();
    assert_eq!(made["operation"], "cut", "{made}");
    for depth in [5.0, 12.0, 21.5, 8.0] {
        if depth != 5.0 {
            call(
                &mut e,
                "feature.update",
                json!({"doc": doc, "feature": f, "call": extrude(&sketch, "cut", depth)}),
            );
        }
        let removed = bounds(&shape(&mut e, doc, &f, "removed"));
        let want = [[10.0, 5.0, 0.0], [20.0, 13.0, depth]];
        assert!(
            (0..2).all(|i| (0..3).all(|k| near(removed[i][k], want[i][k]))),
            "what the cut takes at {depth}: {removed:?}"
        );
        // the part before it is the whole box, at every step
        let before = bounds(&shape(&mut e, doc, &f, "before"));
        assert!(near(before[1][2], 30.0), "{before:?}");
    }
    // a cut that reaches past the box takes only the box's material
    call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": f, "call": extrude(&sketch, "cut", 45.0)}),
    );
    let removed = bounds(&shape(&mut e, doc, &f, "removed"));
    assert!(near(removed[1][2], 30.0), "{removed:?}");
    call(&mut e, "doc.transaction_abort", json!({"doc": doc}));
}

#[test]
fn an_extrude_that_adds_takes_nothing_away() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Preview");
    let f = boss(&mut e, doc, 0.0, 0.0, 40.0, 20.0, 30.0);
    assert_eq!(
        refused(
            &mut e,
            "shape.tessellate",
            json!({"doc": doc, "object": f, "part": "removed",
                   "linear_deflection": 0.1, "angular_deflection": 15.0}),
        ),
        "This does not remove anything"
    );
}

#[test]
fn a_sketchs_curves_follow_its_edits() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Preview");
    let sketch = rectangle(&mut e, doc, 0.0, 0.0, 20.0, 10.0);
    let wires = |e: &mut Engine| bounds(&shape(e, doc, &sketch, "result"));
    assert!(near(wires(&mut e)[1][0], 20.0));
    for w in [35.0, 12.5, 20.0] {
        resize(&mut e, doc, &sketch, 0.0, 0.0, w, 10.0);
        let b = wires(&mut e);
        assert!(near(b[1][0], w), "the sketch {w} wide: {b:?}");
    }
}

/// One edit of `sketch`'s extrude `f`: a drag through `lengths`, what an adding
/// tool shows asked at every step, the edit left open.
fn drag(e: &mut Engine, doc: DocId, f: &str, sketch: &str, lengths: &[f64]) {
    call(
        e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Edit"}),
    );
    for length in lengths {
        call(
            e,
            "feature.update",
            json!({"doc": doc, "feature": f, "call": extrude(sketch, "auto", *length)}),
        );
        shape(e, doc, f, "tool");
        shape(e, doc, f, "before");
        shape(e, doc, f, "result");
    }
}

/// A drag makes a mesh a step, each asked for again only at exactly the same
/// value: the step before goes, what was shown before the edit stays for
/// Cancel and Undo, and OK shows its last step's without meshing it again.
#[test]
fn a_preview_lets_go_of_the_steps_it_passed() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Preview");
    let sketch = rectangle(&mut e, doc, 0.0, 0.0, 20.0, 10.0);
    let made = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": extrude(&sketch, "auto", 10.0)}),
    );
    let f = made["feature"].as_str().unwrap().to_owned();
    shape(&mut e, doc, "Part", "result");
    let shown = e.meshes_kept();

    drag(&mut e, doc, &f, &sketch, &[12.0]);
    let one_step = e.meshes_kept();
    call(&mut e, "doc.transaction_abort", json!({"doc": doc}));
    assert_eq!(e.meshes_kept(), shown, "Cancel leaves what showed before");

    drag(&mut e, doc, &f, &sketch, &[14.0, 22.5, 30.0, 12.0, 47.25]);
    assert_eq!(e.meshes_kept(), one_step, "five steps keep one's meshes");
    let meshed = e.meshes_made();
    call(&mut e, "doc.transaction_abort", json!({"doc": doc}));
    shape(&mut e, doc, "Part", "result");
    assert_eq!(e.meshes_made(), meshed, "Cancel meshes nothing");

    drag(&mut e, doc, &f, &sketch, &[14.0, 22.5]);
    let meshed = e.meshes_made();
    call(&mut e, "doc.transaction_commit", json!({"doc": doc}));
    let after = shape(&mut e, doc, "Part", "result");
    assert!(near(bounds(&after)[1][2], 22.5));
    assert_eq!(e.meshes_made(), meshed, "OK meshes nothing");
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let before = shape(&mut e, doc, "Part", "result");
    assert!(near(bounds(&before)[1][2], 10.0));
    assert_eq!(e.meshes_made(), meshed, "nor does Undo");
}

/// A Rebuild names every mesh anew, so what its builds before named goes; a
/// body as a file was read keeps its name, and its mesh.
#[test]
fn a_rebuild_lets_go_of_what_it_replaced() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Rebuild");
    let glider = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/step/glider.step");
    call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.import", "version": 1,
               "options": {"file": glider, "hidden": true, "make": "solid",
                           "sew": false, "update_from_file": false}}}),
    );
    shape(&mut e, doc, "Part", "result");
    let read = e.meshes_kept();
    let sketch = rectangle(&mut e, doc, 0.0, 0.0, 20.0, 10.0);
    let mut boss = extrude(&sketch, "add", 10.0);
    boss["options"]["merge"] = json!(false);
    call(&mut e, "feature.create", json!({"doc": doc, "call": boss}));
    shape(&mut e, doc, "Part", "result");
    let shown = e.meshes_kept();
    assert_eq!(shown, read + 1, "the boss is a body of its own");
    for _ in 0..3 {
        let meshed = e.meshes_made();
        call(&mut e, "doc.recompute", json!({"doc": doc, "force": true}));
        assert_eq!(e.meshes_kept(), read, "what was read stays");
        shape(&mut e, doc, "Part", "result");
        assert_eq!(e.meshes_made(), meshed + 1, "the boss alone meshed again");
        assert_eq!(e.meshes_kept(), shown);
    }
}

/// The app's first engine outlives the documents it holds: a closed one's
/// meshes go, another's stay.
#[test]
fn a_closed_documents_meshes_go() {
    let mut e = Engine::new(0);
    let one = part(&mut e, "One");
    let two = part(&mut e, "Two");
    let mut shown = vec![];
    for (doc, length) in [(one, 10.0), (two, 20.0)] {
        let sketch = rectangle(&mut e, doc, 0.0, 0.0, 20.0, 10.0);
        call(
            &mut e,
            "feature.create",
            json!({"doc": doc, "call": extrude(&sketch, "auto", length)}),
        );
        shape(&mut e, doc, "Part", "result");
        shown.push(e.meshes_kept());
    }
    call(&mut e, "doc.close", json!({"doc": one}));
    assert_eq!(e.meshes_kept(), shown[1] - shown[0]);
    let meshed = e.meshes_made();
    shape(&mut e, two, "Part", "result");
    assert_eq!(e.meshes_made(), meshed, "the other's is as it was");
    call(&mut e, "doc.close", json!({"doc": two}));
    assert_eq!(e.meshes_kept(), 0);
}
