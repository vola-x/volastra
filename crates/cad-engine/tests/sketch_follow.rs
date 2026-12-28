//! A sketch follows its face: the
//! face moved by a length, a sketch dimension, a variable; made one face of
//! two flush bodies; split by cuts and whole again; cut away and found
//! again; each undone, redone, saved and opened in an engine of its own.
//! And what FreeCAD cannot do (a merged face is lost after an edit
//! there) the engine does.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::sketching::*;
use common::*;
use serde_json::{Value, json};

fn origin_of(e: &mut Engine, doc: DocId, sketch: &str) -> [f64; 3] {
    v3(&placement(e, doc, sketch)["origin"])
}

/// A box 40 x 20 x 10 whose sketch carries the dimensions 8 (the width)
/// and 9 (the height), anchored at the origin: the base sketch and the pad.
fn dimensioned_box(e: &mut Engine, doc: DocId) -> (String, String) {
    let base = name_of(&open_on_plane(e, doc, "XY"));
    let mut ops = outline(&[[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 20.0]]);
    let p = |i: i32, pos: &str| json!({"geo": pending_geo(i as usize), "pos": pos});
    let mut rel = |kind: &str, a: Value, b: Option<Value>, v: Option<f64>| {
        ops.push(json!({"op": "add_constraint", "kind": kind, "first": a, "second": b, "value": v}))
    };
    for i in 0..4 {
        rel(
            "coincident",
            p(i, "end"),
            Some(p((i + 1) % 4, "start")),
            None,
        );
    }
    rel("horizontal", p(0, "none"), None, None);
    rel("horizontal", p(2, "none"), None, None);
    rel("vertical", p(1, "none"), None, None);
    rel("vertical", p(3, "none"), None, None);
    rel("distance", p(0, "none"), None, Some(40.0));
    rel("distance", p(1, "none"), None, Some(20.0));
    rel(
        "coincident",
        p(0, "start"),
        Some(json!({"geo": -1, "pos": "start"})),
        None,
    );
    apply(e, doc, &base, "Rectangle", json!(ops));
    close(e, doc);
    let pad = extrude(e, doc, &base, 10.0);
    (base, pad)
}

/// What the app shows of a sketch's frame and curves, for comparing.
fn frame(e: &mut Engine, doc: DocId, sketch: &str) -> Value {
    let g = call(e, "sketch.get", json!({"doc": doc, "sketch": sketch}));
    json!([
        g["placement"],
        g["state"]["geometry"],
        g["state"]["external"]
    ])
}

/// Saved and opened in an engine of its own: the sketch the same.
fn reopened(e: &mut Engine, doc: DocId, sketch: &str, tag: &str) {
    let dir = scratch(tag);
    let file = dir.join("f.vola");
    call(e, "doc.save", json!({"doc": doc, "path": file}));
    let mut fresh = Engine::new(100);
    let info = call(&mut fresh, "doc.open", json!({"path": file}));
    let again: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    assert_eq!(
        frame(&mut fresh, again, sketch),
        frame(e, doc, sketch),
        "{tag}: opened"
    );
    assert_eq!(
        status(&mut fresh, again, sketch),
        status(e, doc, sketch),
        "{tag}: its card"
    );
}

/// A face on the box's right side, moved by a length of the pad's sibling
/// edit, by a dimension of the sketch, by a variable the dimension is
/// bound to: the sketch on it follows at every step, and the same is
/// true through undo, redo and a save and an open.
#[test]
fn a_face_moved_by_a_dimension_a_variable_or_a_length_is_followed_throughout() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Moved");
    let (base, pad) = dimensioned_box(&mut e, doc);
    let side = face_at(&e, doc, [40.0, 10.0, 5.0], [1.0, 0.0, 0.0]);
    let top = face_at(&e, doc, [20.0, 10.0, 10.0], [0.0, 0.0, 1.0]);
    let on_side = name_of(&open_on_face(&mut e, doc, &side));
    apply(
        &mut e,
        doc,
        &on_side,
        "Draw",
        json!(outline(&[[2.0, 2.0], [6.0, 2.0], [6.0, 5.0], [2.0, 5.0]])),
    );
    close(&mut e, doc);
    let on_top = name_of(&open_on_face(&mut e, doc, &top));
    close(&mut e, doc);
    assert_eq!(origin_of(&mut e, doc, &on_side)[0], 40.0);
    assert_eq!(origin_of(&mut e, doc, &on_top)[2], 10.0);
    // a dimension: the width 40 -> 55
    apply(
        &mut e,
        doc,
        &base,
        "Wider",
        json!([{"op": "set_datum", "constraint": 8, "value": 55.0}]),
    );
    assert!(near(origin_of(&mut e, doc, &on_side)[0], 55.0));
    reopened(&mut e, doc, &on_side, "dimension");
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(near(origin_of(&mut e, doc, &on_side)[0], 40.0), "undone");
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert!(near(origin_of(&mut e, doc, &on_side)[0], 55.0), "redone");
    // a length: the pad 10 -> 17
    set_length(&mut e, doc, &pad, &base, 17.0);
    assert!(near(origin_of(&mut e, doc, &on_top)[2], 17.0));
    assert!(
        near(origin_of(&mut e, doc, &on_side)[0], 55.0),
        "the side stays where the width put it"
    );
    reopened(&mut e, doc, &on_top, "length");
    // a variable: the width bound to w
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "w", "expression": "70"}),
    );
    apply(
        &mut e,
        doc,
        &base,
        "Bind",
        json!([{"op": "set_expression", "constraint": 8, "expression": "=w"}]),
    );
    assert!(near(origin_of(&mut e, doc, &on_side)[0], 70.0));
    call(
        &mut e,
        "variable.set",
        json!({"doc": doc, "name": "w", "expression": "33"}),
    );
    assert!(
        near(origin_of(&mut e, doc, &on_side)[0], 33.0),
        "{:?}",
        origin_of(&mut e, doc, &on_side)
    );
    reopened(&mut e, doc, &on_side, "variable");
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(
        near(origin_of(&mut e, doc, &on_side)[0], 70.0),
        "the variable undone"
    );
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert!(near(origin_of(&mut e, doc, &on_side)[0], 33.0));
    assert_eq!(status(&mut e, doc, &on_side)["state"], "ok");
}

/// Two boxes flush, merged: one top face. A sketch on it follows an edit
/// of the pad (FreeCAD loses a face of a fuse after one: 'subshape not
/// found Fuse.?Face5').
#[test]
fn a_face_made_one_by_a_merge_is_followed_through_an_edit() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Merged");
    let base = rectangle(&mut e, doc, 0.0, 0.0, 40.0, 20.0);
    let pad = extrude(&mut e, doc, &base, 10.0);
    let wing = rectangle(&mut e, doc, 40.0, 0.0, 20.0, 20.0);
    let merged = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": wing}]}, "params": {"distance": 10.0}, "options": {"end": "blind", "operation": "add", "merge": true}}}),
    );
    assert_eq!(merged["recompute"]["ok"], true, "{merged}");
    let left = face_at(&e, doc, [20.0, 10.0, 10.0], [0.0, 0.0, 1.0]);
    let right = face_at(&e, doc, [50.0, 10.0, 10.0], [0.0, 0.0, 1.0]);
    let a = name_of(&open_on_face(&mut e, doc, &left));
    close(&mut e, doc);
    let b = name_of(&open_on_face(&mut e, doc, &right));
    close(&mut e, doc);
    for height in [15.0, 4.0, 10.0] {
        set_length(&mut e, doc, &pad, &base, height);
        let wing_h = height;
        let r = call(
            &mut e,
            "feature.update",
            json!({"doc": doc, "feature": merged["feature"], "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": wing}]}, "params": {"distance": wing_h}, "options": {"end": "blind", "operation": "add", "merge": true}}}),
        );
        assert_eq!(r["recompute"]["ok"], true, "{r}");
        for s in [&a, &b] {
            assert_eq!(
                status(&mut e, doc, s)["state"],
                "ok",
                "height {height}: {}",
                status(&mut e, doc, s)
            );
            assert!(
                near(origin_of(&mut e, doc, s)[2], height),
                "height {height}: {:?}",
                origin_of(&mut e, doc, s)
            );
        }
    }
    reopened(&mut e, doc, &a, "merged");
}

/// A top face split in three by two cuts, then whole again when one cut
/// is deleted: the sketch follows into the pieces, and the cut's undo and
/// delete bring it back to the whole.
#[test]
fn a_face_split_by_cuts_is_followed_and_whole_again() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Split");
    let (base, pad) = dimensioned_box(&mut e, doc);
    let top = face_at(&e, doc, [5.0, 5.0, 10.0], [0.0, 0.0, 1.0]);
    let s = name_of(&open_on_face(&mut e, doc, &top));
    apply(
        &mut e,
        doc,
        &s,
        "Draw",
        json!(outline(&[[1.0, 1.0], [3.0, 1.0], [3.0, 3.0], [1.0, 3.0]])),
    );
    close(&mut e, doc);
    let before = frame(&mut e, doc, &s);
    let mut cuts = vec![];
    for x in [10.0, 25.0] {
        let slot = rectangle(&mut e, doc, x, -5.0, 3.0, 30.0);
        let r = call(
            &mut e,
            "feature.create",
            json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": slot}]}, "params": {"distance": 10.0}, "options": {"end": "through_all", "operation": "cut"}}}),
        );
        assert_eq!(r["recompute"]["ok"], true, "{r}");
        cuts.push(r["feature"].as_str().unwrap().to_owned());
    }
    // cuts after the sketch: nothing happens to it
    assert_eq!(frame(&mut e, doc, &s), before);
    // moved before the pad (so before the sketch's face exists): the pad
    // is first, then the cuts, then the sketch's face: pieces
    for c in &cuts {
        let r = e.handle(
            "feature.move",
            json!({"doc": doc, "feature": c, "after": pad}),
        );
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(
            status(&mut e, doc, &s)["state"],
            "ok",
            "the pieces share the plane"
        );
        assert!(near(origin_of(&mut e, doc, &s)[2], 10.0));
    }
    // the pad made taller: the sketch follows the pieces up
    set_length(&mut e, doc, &pad, &base, 14.0);
    assert!(
        near(origin_of(&mut e, doc, &s)[2], 14.0),
        "{:?}",
        origin_of(&mut e, doc, &s)
    );
    reopened(&mut e, doc, &s, "split");
    // a cut deleted: whole again
    call(
        &mut e,
        "object.delete",
        json!({"doc": doc, "object": cuts[0]}),
    );
    assert_eq!(status(&mut e, doc, &s)["state"], "ok");
    assert!(near(origin_of(&mut e, doc, &s)[2], 14.0));
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(status(&mut e, doc, &s)["state"], "ok");
}

/// A face lost with its body is said in words and stays where it was; the
/// delete undone brings the body back and the sketch finds its face.
#[test]
fn a_face_lost_with_its_body_is_said_and_found_again() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Away");
    let (base, pad) = dimensioned_box(&mut e, doc);
    let top = face_at(&e, doc, [20.0, 10.0, 10.0], [0.0, 0.0, 1.0]);
    let s = name_of(&open_on_face(&mut e, doc, &top));
    close(&mut e, doc);
    // the pad shorter: the top face is another face at z = 6, followed
    set_length(&mut e, doc, &pad, &base, 6.0);
    assert!(near(origin_of(&mut e, doc, &s)[2], 6.0));
    // the pad deleted: the face is gone with its body
    let t = call(&mut e, "object.delete", json!({"doc": doc, "object": pad}));
    let card = &t["objects"][&s]["status"];
    assert_eq!(card["state"], "error", "{card}");
    assert_eq!(english(&card["summary"]), "missing geometry");
    assert!(
        text_of(&card["message"])
            .unwrap()
            .contains("no longer exists"),
        "{card}"
    );
    assert!(
        near(origin_of(&mut e, doc, &s)[2], 6.0),
        "stays where it was"
    );
    reopened(&mut e, doc, &s, "away");
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(status(&mut e, doc, &s)["state"], "ok");
    assert!(near(origin_of(&mut e, doc, &s)[2], 6.0));
    // and redone: lost again, still where it was
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert_eq!(status(&mut e, doc, &s)["state"], "error");
    assert!(near(origin_of(&mut e, doc, &s)[2], 6.0));
}

/// A face that is not flat is refused by name; so is a vertex, an edge,
/// and a face of a body that does not exist.
#[test]
fn a_support_that_is_not_a_flat_face_is_refused_in_words() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Round");
    let disc = name_of(&open_on_plane(&mut e, doc, "XY"));
    apply(
        &mut e,
        doc,
        &disc,
        "Circle",
        json!([{"op": "add_geometry", "geometry": {"type": "circle", "center": [10.0, 5.0], "radius": 4.0}}]),
    );
    close(&mut e, doc);
    extrude(&mut e, doc, &disc, 9.0);
    // the cylinder's side is one face of the part: find it
    let side = {
        let bodies = e.docs[&doc].bodies_at_bar().unwrap();
        let mut found = None;
        let mut n = 0;
        for b in bodies.iter() {
            for (k, f) in b.shape.topology.faces.iter().enumerate() {
                if f.surface != 0 {
                    found = Some(format!("Face{}", n + k + 1));
                }
            }
            n += b.shape.faces.len();
        }
        found.expect("a curved face")
    };
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "New Sketch"}),
    );
    let said = refused(
        &mut e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "face", "object": "Part", "element": side}}),
    );
    assert!(said.contains("flat face"), "{said}");
    abort(&mut e, doc);
    for element in ["Edge1", "Vertex1", "Face99", "Edge99"] {
        call(
            &mut e,
            "doc.transaction_begin",
            json!({"doc": doc, "name": "New Sketch"}),
        );
        let said = refused(
            &mut e,
            "sketch.create",
            json!({"doc": doc, "support": {"on": "face", "object": "Part", "element": element}}),
        );
        assert!(!said.is_empty(), "{element}");
        assert!(
            !said.contains(element)
                || element.starts_with("Edge")
                || element.starts_with("Vertex")
                || said.contains("pick"),
            "{said}"
        );
        abort(&mut e, doc);
    }
    let said = refused(
        &mut e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "face", "object": "Nothing", "element": "Face1"}}),
    );
    assert!(!said.is_empty());
}

/// Edit Sketch Plane of a sketch with a projection to a plane that sees the
/// projected edges end-on: no line of no length is kept as if it were held.
#[test]
fn edit_sketch_plane_leaves_no_zero_length_copy_held_to_a_point() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "EndOn");
    let base = rectangle(&mut e, doc, 0.0, 0.0, 20.0, 10.0);
    extrude(&mut e, doc, &base, 5.0);
    let top = face_at(&e, doc, [10.0, 5.0, 5.0], [0.0, 0.0, 1.0]);
    let s = name_of(&open_on_plane(&mut e, doc, "XY"));
    apply(
        &mut e,
        doc,
        &s,
        "Project",
        json!([{"op": "project", "object": "Part", "element": top}]),
    );
    close(&mut e, doc);
    let r = call(
        &mut e,
        "sketch.set_support",
        json!({"doc": doc, "sketch": s, "support": {"on": "base_plane", "plane": "XZ"}}),
    );
    let state = &r["state"];
    let degenerate = state["geometry"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|g| {
            let g = &g["geometry"];
            g["type"] == "line" && g["start"] == g["end"]
        })
        .count();
    let card = status(&mut e, doc, &s);
    assert!(
        degenerate == 0
            || card["state"] != "ok"
            || state["external_links"]
                .as_array()
                .unwrap()
                .iter()
                .any(|l| l["missing"] == true),
        "{degenerate} copies of no length, held, the sketch ok: {}",
        state["geometry"]
    );
}

/// Features reordered so the face's body comes after the sketch: refused or
/// the sketch lost, but never a crash, and one undo takes it back.
#[test]
fn the_pad_moved_after_the_sketch_on_its_face_is_refused_or_said() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Reorder");
    let (_base, pad) = dimensioned_box(&mut e, doc);
    let top = face_at(&e, doc, [20.0, 10.0, 10.0], [0.0, 0.0, 1.0]);
    let s = name_of(&open_on_face(&mut e, doc, &top));
    let boss = {
        apply(
            &mut e,
            doc,
            &s,
            "Draw",
            json!(outline(&[[5.0, 5.0], [9.0, 5.0], [9.0, 8.0], [5.0, 8.0]])),
        );
        close(&mut e, doc);
        extrude(&mut e, doc, &s, 3.0)
    };
    let before = frame(&mut e, doc, &s);
    let undo_before = tree(&mut e, doc)["undo"].clone();
    let r = e.handle(
        "feature.move",
        json!({"doc": doc, "feature": pad, "after": boss}),
    );
    match r {
        Ok(_) => {
            // moved: the sketch's card says whatever it says, in words
            let card = status(&mut e, doc, &s);
            assert!(
                card["state"] == "ok" || text_of(&card["message"]).is_some(),
                "{card}"
            );
            call(&mut e, "doc.undo", json!({"doc": doc}));
        }
        Err(err) => assert!(!err.message.is_empty()),
    }
    assert_eq!(frame(&mut e, doc, &s), before, "as it was");
    assert_eq!(tree(&mut e, doc)["undo"], undo_before);
    assert_eq!(status(&mut e, doc, &s)["state"], "ok");
}

/// A cut dragged before a sketch whose face it takes away whole: moved all
/// the same (FreeCAD refuses with "does not solve"), the sketch saying its
/// face is gone and staying where it was; one undo puts both back.
#[test]
fn a_cut_dragged_before_a_sketch_that_takes_its_face_away_is_moved_and_said() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Shave");
    let (_base, pad) = dimensioned_box(&mut e, doc);
    let top = face_at(&e, doc, [20.0, 10.0, 10.0], [0.0, 0.0, 1.0]);
    let s = name_of(&open_on_face(&mut e, doc, &top));
    apply(
        &mut e,
        doc,
        &s,
        "Draw",
        json!(outline(&[[5.0, 5.0], [9.0, 5.0], [9.0, 8.0], [5.0, 8.0]])),
    );
    close(&mut e, doc);
    // a slab off the whole top, 4 deep: a sketch on the top face, cut down
    let slab = name_of(&open_on_face(&mut e, doc, &top));
    apply(
        &mut e,
        doc,
        &slab,
        "Slab",
        json!(outline(&[
            [-5.0, -5.0],
            [50.0, -5.0],
            [50.0, 25.0],
            [-5.0, 25.0]
        ])),
    );
    close(&mut e, doc);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": slab}]}, "params": {"distance": -4.0}, "options": {"end": "blind", "operation": "cut"}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let cut = r["feature"].as_str().unwrap().to_owned();
    let before = frame(&mut e, doc, &s);
    let undo_before = tree(&mut e, doc)["undo"].as_array().unwrap().len();
    // the cut dragged before the sketches: it takes the top face the
    // sketch is on away whole, and the move is made all the same
    call(
        &mut e,
        "feature.move",
        json!({"doc": doc, "feature": cut, "after": pad}),
    );
    let card = status(&mut e, doc, &s);
    assert_eq!(card["state"], "error", "{card}");
    assert_eq!(english(&card["summary"]), "missing geometry");
    assert!(
        text_of(&card["message"])
            .unwrap()
            .contains("no longer exists"),
        "{card}"
    );
    assert!(
        near(origin_of(&mut e, doc, &s)[2], 10.0),
        "stays where it was"
    );
    assert_eq!(
        tree(&mut e, doc)["undo"].as_array().unwrap().len(),
        undo_before + 1,
        "one step"
    );
    // one undo puts the cut back where it was and the sketch on its face
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(status(&mut e, doc, &s)["state"], "ok");
    assert_eq!(frame(&mut e, doc, &s), before);
}

/// A lost link keeps the mode it had: a projection stays a projection and
/// an intersection an intersection (FreeCAD's kernel calls them all
/// intersections once the source is gone), after the source is deleted and
/// after a save and an open.
#[test]
fn lost_links_keep_their_modes() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Modes");
    let base = rectangle(&mut e, doc, 0.0, 0.0, 30.0, 20.0);
    let pad = extrude(&mut e, doc, &base, 6.0);
    let top = face_at(&e, doc, [15.0, 10.0, 6.0], [0.0, 0.0, 1.0]);
    let s = name_of(&open_on_plane(&mut e, doc, "XZ"));
    apply(
        &mut e,
        doc,
        &s,
        "Links",
        json!([
        {"op": "project", "object": "Part", "element": top},
        {"op": "intersect", "object": "Part", "element": ""}]),
    );
    close(&mut e, doc);
    let modes = |e: &mut Engine, doc: DocId| -> Vec<(String, bool)> {
        get(e, doc, &s)["external_links"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| (l["mode"].as_str().unwrap().to_owned(), l["missing"] == true))
            .collect()
    };
    let live = modes(&mut e, doc);
    assert!(
        live.iter().any(|(m, _)| m == "projection")
            && live.iter().any(|(m, _)| m == "intersection"),
        "{live:?}"
    );
    assert!(live.iter().all(|(_, missing)| !missing));
    call(&mut e, "object.delete", json!({"doc": doc, "object": pad}));
    let lost = modes(&mut e, doc);
    assert_eq!(lost.len(), live.len());
    assert!(lost.iter().all(|(_, missing)| *missing), "{lost:?}");
    assert_eq!(
        lost.iter().map(|(m, _)| m.clone()).collect::<Vec<_>>(),
        live.iter().map(|(m, _)| m.clone()).collect::<Vec<_>>(),
        "the same modes"
    );
    reopened(&mut e, doc, &s, "modes");
}

/// Every edge the view draws comes under a sketch, at any angle, to project
/// and relate to (a curved edge off the plane could not be picked): a cone's
/// seam, its side, from the plane of its profile; a quarter turn's end arc,
/// tilted to the plane, as the ellipse it is seen as.
#[test]
fn the_underlay_has_every_edge_at_any_angle() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Turned");
    let profile = name_of(&open_on_plane(&mut e, doc, "XZ"));
    apply(
        &mut e,
        doc,
        &profile,
        "Half disc",
        json!([
            {"op": "add_geometry", "geometry": {"type": "arc", "center": [10.0, 0.0], "radius": 5.0,
             "start_angle": 0.0, "end_angle": std::f64::consts::PI}},
            {"op": "add_geometry", "geometry": {"type": "line", "start": [5.0, 0.0], "end": [15.0, 0.0]}},
            {"op": "add_constraint", "kind": "coincident", "first": {"geo": 0, "pos": "start"},
             "second": {"geo": 1, "pos": "end"}},
            {"op": "add_constraint", "kind": "coincident", "first": {"geo": 0, "pos": "end"},
             "second": {"geo": 1, "pos": "start"}}
        ]),
    );
    close(&mut e, doc);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.revolve", "version": 1, "inputs": {"profile": [{"object": profile}], "axis": [{"object": "Z_Axis", "element": ""}]}, "params": {"angle": 45.0}, "options": {"operation": "add", "merge": false}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let sk = name_of(&open_on_plane(&mut e, doc, "YZ"));
    let items = call(&mut e, "sketch.underlay", json!({"doc": doc, "sketch": sk}))["items"].clone();
    let kinds: Vec<&str> = items
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["geometry"]["type"].as_str().unwrap())
        .collect();
    assert!(
        kinds.iter().any(|k| k.contains("ellip")),
        "the end arc, tilted: {kinds:?}"
    );
    abort(&mut e, doc);

    let doc = part(&mut e, "Cone");
    let profile = name_of(&open_on_plane(&mut e, doc, "XZ"));
    apply(
        &mut e,
        doc,
        &profile,
        "Triangle",
        json!(outline(&[[0.0, 0.0], [10.0, 0.0], [0.0, 15.0]])),
    );
    close(&mut e, doc);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.revolve", "version": 1, "inputs": {"profile": [{"object": profile}], "axis": [{"object": "Z_Axis", "element": ""}]}, "params": {"angle": 360.0}, "options": {"operation": "add", "merge": false}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let sk = name_of(&open_on_plane(&mut e, doc, "XZ"));
    let items = call(&mut e, "sketch.underlay", json!({"doc": doc, "sketch": sk}))["items"].clone();
    let side = 10f64.hypot(15.0);
    assert!(
        items.as_array().unwrap().iter().any(|i| {
            let (a, b) = (&i["geometry"]["start"], &i["geometry"]["end"]);
            i["geometry"]["type"] == "line"
                && i["in_plane"] == true
                && ((a[0].as_f64().unwrap() - b[0].as_f64().unwrap())
                    .hypot(a[1].as_f64().unwrap() - b[1].as_f64().unwrap())
                    - side)
                    .abs()
                    < 1e-6
        }),
        "the cone's side, its seam: {items}"
    );
}

/// A cone seen from its base plane lists the circle of its base and no
/// circle of no radius for its apex (FreeCAD lists one, 2e-15).
#[test]
fn the_underlay_of_a_cone_has_no_curve_of_no_size_for_its_apex() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Cone");
    let profile = name_of(&open_on_plane(&mut e, doc, "XZ"));
    apply(
        &mut e,
        doc,
        &profile,
        "Triangle",
        json!(outline(&[[0.0, 0.0], [10.0, 0.0], [0.0, 15.0]])),
    );
    close(&mut e, doc);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.revolve", "version": 1, "inputs": {"profile": [{"object": profile}], "axis": [{"object": "Z_Axis", "element": ""}]}, "params": {"angle": 360.0}, "options": {"operation": "add", "merge": false}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    for plane in ["XY", "XZ", "YZ"] {
        let sk = name_of(&open_on_plane(&mut e, doc, plane));
        let items =
            call(&mut e, "sketch.underlay", json!({"doc": doc, "sketch": sk}))["items"].clone();
        for i in items.as_array().unwrap() {
            let g = &i["geometry"];
            if g["type"] == "circle" {
                assert!(
                    g["radius"].as_f64().unwrap() > 1e-6,
                    "{plane}: a circle of radius {}",
                    g["radius"]
                );
            }
            if g["type"] == "line" {
                let (a, b) = (&g["start"], &g["end"]);
                let len = (a[0].as_f64().unwrap() - b[0].as_f64().unwrap())
                    .hypot(a[1].as_f64().unwrap() - b[1].as_f64().unwrap());
                assert!(len > 1e-6, "{plane}: a line of length {len}");
            }
        }
        abort(&mut e, doc);
    }
}

/// A B-spline edge on part of its curve (a cut through a spline's
/// extrusion leaves pieces of it) is drawn under a sketch as that part,
/// what linking it brings in: drawn whole, a relation to it found the
/// curve where the model has none.
#[test]
fn the_underlay_draws_a_spline_edge_a_cut_shortened_as_its_link_brings_it() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Shortened");
    let profile = name_of(&open_on_plane(&mut e, doc, "XY"));
    apply(
        &mut e,
        doc,
        &profile,
        "Arch",
        json!([
            {"op": "add_geometry", "geometry": {"type": "b_spline",
             "poles": [[0.0, 0.0], [10.0, 20.0], [30.0, 20.0], [40.0, 0.0]],
             "weights": [1.0, 1.0, 1.0, 1.0], "knots": [0.0, 1.0], "multiplicities": [4, 4],
             "degree": 3, "periodic": false}},
            {"op": "add_geometry", "geometry": {"type": "line", "start": [40.0, 0.0], "end": [0.0, 0.0]}},
            {"op": "add_constraint", "kind": "coincident", "first": {"geo": pending_geo(0), "pos": "end"},
             "second": {"geo": pending_geo(1), "pos": "start"}},
            {"op": "add_constraint", "kind": "coincident", "first": {"geo": pending_geo(1), "pos": "end"},
             "second": {"geo": pending_geo(0), "pos": "start"}}
        ]),
    );
    close(&mut e, doc);
    extrude(&mut e, doc, &profile, 10.0);
    let slot = rectangle(&mut e, doc, 15.0, -5.0, 10.0, 40.0);
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": slot}]}, "params": {"distance": 10.0}, "options": {"end": "through_all", "operation": "cut"}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let sk = name_of(&open_on_plane(&mut e, doc, "XY"));
    let items = call(&mut e, "sketch.underlay", json!({"doc": doc, "sketch": sk}))["items"].clone();
    let ends = |g: &Value| {
        let poles = g["poles"].as_array().unwrap();
        let p = |v: &Value| [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()];
        (p(&poles[0]), p(&poles[poles.len() - 1]))
    };
    let mut pieces = 0;
    for item in items.as_array().unwrap() {
        let g = &item["geometry"];
        if g["type"] != "b_spline" || item["in_plane"] != true {
            continue;
        }
        let made = apply(
            &mut e,
            doc,
            &sk,
            "Link",
            json!([{"op": "add_external", "object": item["source"]["object"],
                    "element": item["source"]["element"]}]),
        );
        let linked = made["state"]["external"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()["geometry"]
            .clone();
        let ((a, b), (c, d)) = (ends(g), ends(&linked));
        let off = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]);
        assert!(
            off(a, c) < 1e-7 && off(b, d) < 1e-7,
            "drawn {a:?}..{b:?}, linked {c:?}..{d:?}"
        );
        // a piece: it ends short of the far corner on one side
        assert!(
            a[0].min(b[0]) > 1.0 || a[0].max(b[0]) < 39.0,
            "{a:?}..{b:?}"
        );
        pieces += 1;
    }
    assert!(pieces >= 2, "the arch's pieces under the sketch: {items}");
    abort(&mut e, doc);
}
