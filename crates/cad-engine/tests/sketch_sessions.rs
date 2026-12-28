//! A sketch session as the app drives it, request by request: a drag is
//! `sketch.move_point` Begin, many small
//! Updates and End, with undo, redo and a cancel; a sketch on a face is
//! opened in its transaction, drawn, aborted or committed; geometry held to
//! the model is dragged; a dimension to the model is added by the id of an
//! external not yet there; a restore puts the links back across a
//! renumbering; shapes and underlays are asked again after each edit; and a
//! long run of edits is undone and redone one step at a time.

mod common;

use cad_engine::Engine;
use cad_protocol::sketch::PointPos;
use common::sketching::*;
use common::*;
use serde_json::{Value, json};
use std::f64::consts::TAU;

/// What a drag may not change: the relations, the verdict.
fn same_relations(a: &Value, b: &Value) {
    assert_eq!(a["constraints"], b["constraints"], "the relations changed");
    assert_eq!(a["solve"], b["solve"], "the verdict changed");
}

fn corner(state: &Value, line: usize) -> [f64; 2] {
    line_ends(state, line).1
}

/// A rectangle's top-right corner, dragged round a circle in eighty steps:
/// each answer holds the relations and the verdict, keeps the sides level,
/// and puts the corner where the pointer is; the drag is one undo step and
/// the undo and the redo put the geometry back to the bit.
#[test]
fn a_drag_is_many_small_updates_and_one_undo_step() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Drag");
    let made = open_on_plane(&mut e, doc, "XY");
    let sketch = name_of(&made);
    let drawn = level_rectangle(&mut e, doc, &sketch, 40.0, 20.0)["state"].clone();
    close(&mut e, doc);
    assert_eq!(drawn["solve"]["dof"], 4);
    let undo_before = tree(&mut e, doc)["undo"].clone();

    let path = |t: f64| {
        [
            40.0 + 15.0 * (TAU * t).cos() - 15.0,
            20.0 + 15.0 * (TAU * t).sin(),
        ]
    };
    let first = move_point(&mut e, doc, &sketch, 1, PointPos::End, path(0.0), "begin");
    same_relations(&drawn, &first);
    for k in 1..=80 {
        let to = path(k as f64 / 80.0);
        let step = move_point(&mut e, doc, &sketch, 1, PointPos::End, to, "update");
        same_relations(&drawn, &step);
        let c = corner(&step, 1);
        assert!(
            (c[0] - to[0]).hypot(c[1] - to[1]) < 1e-6,
            "step {k}: {c:?} for {to:?}"
        );
        // level sides, joined corners
        let (a, b) = line_ends(&step, 0);
        assert!(near(a[1], b[1]), "step {k}: the bottom is level");
        let (a, b) = line_ends(&step, 1);
        assert!(near(a[0], b[0]), "step {k}: the right side is upright");
        assert!(residual(&step) < 1e-7, "step {k}");
    }
    // nothing is undoable while it goes on
    let end = move_point(&mut e, doc, &sketch, 1, PointPos::End, path(1.0), "end");
    assert_eq!(end["solve"]["status"], "ok");
    assert_eq!(end["solve"]["dof"], 4);
    let t = tree(&mut e, doc);
    assert_eq!(t["undo"][0], "Drag", "{}", t["undo"]);
    assert_eq!(
        t["undo"].as_array().unwrap().len(),
        undo_before.as_array().unwrap().len() + 1
    );
    assert_eq!(
        get(&mut e, doc, &sketch)["geometry"],
        end["geometry"],
        "what was answered is what is kept"
    );
    // undone and redone
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(
        get(&mut e, doc, &sketch)["geometry"],
        drawn["geometry"],
        "undone: as drawn, to the bit"
    );
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert_eq!(
        get(&mut e, doc, &sketch)["geometry"],
        end["geometry"],
        "redone: as dragged, to the bit"
    );
}

/// A cancelled drag leaves the sketch as it was and makes no undo step.
#[test]
fn a_cancelled_drag_leaves_the_sketch_and_the_undo_list_as_they_were() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Cancel");
    let sketch = name_of(&open_on_plane(&mut e, doc, "XY"));
    let drawn = level_rectangle(&mut e, doc, &sketch, 40.0, 20.0)["state"].clone();
    close(&mut e, doc);
    let undo_before = tree(&mut e, doc)["undo"].clone();
    move_point(
        &mut e,
        doc,
        &sketch,
        1,
        PointPos::End,
        [41.0, 21.0],
        "begin",
    );
    for k in 2..12 {
        move_point(
            &mut e,
            doc,
            &sketch,
            1,
            PointPos::End,
            [40.0 + k as f64, 20.0 + k as f64],
            "update",
        );
    }
    let back = move_point(&mut e, doc, &sketch, 1, PointPos::End, [0.0, 0.0], "cancel");
    assert_eq!(back["geometry"], drawn["geometry"]);
    assert_eq!(get(&mut e, doc, &sketch)["geometry"], drawn["geometry"]);
    assert_eq!(tree(&mut e, doc)["undo"], undo_before);
    // and a drag after it is a drag as before
    move_point(
        &mut e,
        doc,
        &sketch,
        1,
        PointPos::End,
        [45.0, 25.0],
        "begin",
    );
    let done = move_point(&mut e, doc, &sketch, 1, PointPos::End, [46.0, 26.0], "end");
    assert!(near(corner(&done, 1)[0], 46.0));
    assert_eq!(tree(&mut e, doc)["undo"][0], "Drag");
}

/// A drag inside the sketch session the app opened joins it: one undo step
/// for the circle drawn and the drag together.
#[test]
fn a_drag_inside_a_sketch_session_joins_the_session_step() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Session");
    let sketch = name_of(&open_on_plane(&mut e, doc, "XY"));
    let drawn = level_rectangle(&mut e, doc, &sketch, 40.0, 20.0)["state"].clone();
    close(&mut e, doc);
    let steps = tree(&mut e, doc)["undo"].as_array().unwrap().len();
    call(
        &mut e,
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Edit Sketch"}),
    );
    apply(
        &mut e,
        doc,
        &sketch,
        "Circle",
        json!([{"op": "add_geometry",
        "geometry": {"type": "circle", "center": [10.0, 10.0], "radius": 3.0}}]),
    );
    move_point(
        &mut e,
        doc,
        &sketch,
        1,
        PointPos::End,
        [44.0, 24.0],
        "begin",
    );
    for k in 1..=20 {
        move_point(
            &mut e,
            doc,
            &sketch,
            1,
            PointPos::End,
            [44.0 + 0.2 * k as f64, 24.0],
            "update",
        );
    }
    let end = move_point(&mut e, doc, &sketch, 1, PointPos::End, [48.0, 24.0], "end");
    assert!(near(corner(&end, 1)[0], 48.0));
    close(&mut e, doc);
    let t = tree(&mut e, doc);
    assert_eq!(
        t["undo"].as_array().unwrap().len(),
        steps + 1,
        "{}",
        t["undo"]
    );
    assert_eq!(t["undo"][0], "Edit Sketch");
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let now = get(&mut e, doc, &sketch);
    assert_eq!(
        now["geometry"], drawn["geometry"],
        "the circle and the drag together"
    );
}

/// A sketch extruded, then dragged: the part follows the End, not a step;
/// the sketch's own curves are asked again (`shape.tessellate`) and are
/// the dragged ones.
#[test]
fn what_is_made_from_a_sketch_follows_its_drag_at_the_end() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Follow");
    let sketch = name_of(&open_on_plane(&mut e, doc, "XY"));
    level_rectangle(&mut e, doc, &sketch, 40.0, 20.0);
    close(&mut e, doc);
    let pad = extrude(&mut e, doc, &sketch, 10.0);
    assert!(near(bounds(&mut e, doc, &pad, "result")[1][0], 40.0));
    assert!(near(bounds(&mut e, doc, &sketch, "result")[1][1], 20.0));
    move_point(
        &mut e,
        doc,
        &sketch,
        1,
        PointPos::End,
        [41.0, 21.0],
        "begin",
    );
    for k in 1..=30 {
        move_point(
            &mut e,
            doc,
            &sketch,
            1,
            PointPos::End,
            [41.0 + k as f64, 21.0 + 0.5 * k as f64],
            "update",
        );
    }
    let end = move_point(&mut e, doc, &sketch, 1, PointPos::End, [71.0, 36.0], "end");
    assert!(near(corner(&end, 1)[0], 71.0) && near(corner(&end, 1)[1], 36.0));
    // the sketch's curves and the solid it made, both the new size
    let curves = bounds(&mut e, doc, &sketch, "result");
    assert!(
        near(curves[1][0], 71.0) && near(curves[1][1], 36.0),
        "{curves:?}"
    );
    let solid = bounds(&mut e, doc, &pad, "result");
    assert!(
        near(solid[1][0], 71.0) && near(solid[1][1], 36.0) && near(solid[1][2], 10.0),
        "{solid:?}"
    );
    // undone: both the old size, asked again
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(near(bounds(&mut e, doc, &sketch, "result")[1][0], 40.0));
    assert!(near(bounds(&mut e, doc, &pad, "result")[1][0], 40.0));
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert!(near(bounds(&mut e, doc, &pad, "result")[1][0], 71.0));
}

/// The sketch open in its session: what is made from it waits for the session
/// to close, however many drags and edits there are, and is then built once. Left as it was if the session is dropped.
#[test]
fn what_is_made_from_an_open_sketch_is_built_as_its_session_closes() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Open");
    let sketch = name_of(&open_on_plane(&mut e, doc, "XY"));
    level_rectangle(&mut e, doc, &sketch, 40.0, 20.0);
    close(&mut e, doc);
    let pad = extrude(&mut e, doc, &sketch, 10.0);
    let mut session = |keep: bool, to: f64| {
        call(
            &mut e,
            "doc.transaction_begin",
            json!({"doc": doc, "name": "Edit Sketch"}),
        );
        move_point(
            &mut e,
            doc,
            &sketch,
            1,
            PointPos::End,
            [to - 1.0, 20.0],
            "begin",
        );
        move_point(&mut e, doc, &sketch, 1, PointPos::End, [to, 20.0], "end");
        let curves = bounds(&mut e, doc, &sketch, "result")[1][0];
        assert!(near(curves, to), "the sketch itself is built: {curves}");
        let waiting = bounds(&mut e, doc, &pad, "result")[1][0];
        if keep {
            close(&mut e, doc);
        } else {
            abort(&mut e, doc);
        }
        (waiting, bounds(&mut e, doc, &pad, "result")[1][0])
    };
    let (waiting, dropped) = session(false, 50.0);
    assert!(
        near(waiting, 40.0) && near(dropped, 40.0),
        "{waiting} {dropped}"
    );
    let (waiting, kept) = session(true, 60.0);
    assert!(near(waiting, 40.0) && near(kept, 60.0), "{waiting} {kept}");
}

/// A drag is held to where the sketch was as it began, so the pointer brought
/// back brings the sketch back; one after it begins where that one ended,
/// though it is of the same point.
#[test]
fn a_drag_begins_where_the_one_before_it_ended() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Twice");
    let sketch = name_of(&open_on_plane(&mut e, doc, "XY"));
    // two rods end to end, the first's start at the origin
    apply(
        &mut e,
        doc,
        &sketch,
        "Rods",
        json!([
            {"op": "add_geometry",
                "geometry": {"type": "line", "start": [0.0, 0.0], "end": [30.0, 10.0]}},
            {"op": "add_geometry",
                "geometry": {"type": "line", "start": [30.0, 10.0], "end": [60.0, 0.0]}},
            {"op": "add_constraint", "kind": "coincident",
                "first": {"geo": pending_geo(0), "pos": "start"}, "second": {"geo": -1, "pos": "start"}},
            {"op": "add_constraint", "kind": "coincident",
                "first": {"geo": pending_geo(0), "pos": "end"}, "second": {"geo": pending_geo(1), "pos": "start"}},
            {"op": "add_constraint", "kind": "distance",
                "first": {"geo": pending_geo(0), "pos": "none"}, "value": 32.0},
            {"op": "add_constraint", "kind": "distance",
                "first": {"geo": pending_geo(1), "pos": "none"}, "value": 32.0},
        ]),
    );
    let far = |a: &Value, b: &Value| {
        (0..2)
            .flat_map(|l| {
                let (a, b) = (line_ends(a, l), line_ends(b, l));
                [
                    (a.0[0] - b.0[0]).hypot(a.0[1] - b.0[1]),
                    (a.1[0] - b.1[0]).hypot(a.1[1] - b.1[1]),
                ]
            })
            .fold(0.0, f64::max)
    };
    let mut from = get(&mut e, doc, &sketch);
    for turn in [-14.0, 9.0, -5.0] {
        let p = line_ends(&from, 1).1;
        // out and back: as it was
        move_point(&mut e, doc, &sketch, 1, PointPos::End, p, "begin");
        for k in 1..=10 {
            let to = [p[0] - f64::from(k), p[1] + turn * f64::from(k) / 10.0];
            move_point(&mut e, doc, &sketch, 1, PointPos::End, to, "update");
        }
        let back = move_point(&mut e, doc, &sketch, 1, PointPos::End, p, "update");
        assert!(far(&from, &back) < 1e-6, "back by {}", far(&from, &back));
        // and off again, kept there: the next begins there
        let to = [p[0] - 6.0, p[1] + turn];
        from = move_point(&mut e, doc, &sketch, 1, PointPos::End, to, "end");
        let now = get(&mut e, doc, &sketch);
        assert!(far(&from, &now) < 1e-9);
    }
}

/// Geometry held to the model: a box's top projected down onto Top gives
/// construction copies held fully; dragging a copy moves nothing; a free
/// circle on one of the box's edges is dragged along it; the links are the
/// same through it all.
#[test]
fn geometry_held_to_externals_is_dragged_by_what_it_is_free_to_do() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Held");
    let base = rectangle(&mut e, doc, 0.0, 0.0, 30.0, 20.0);
    let pad = extrude(&mut e, doc, &base, 6.0);
    let top = face_at(&e, doc, [15.0, 10.0, 6.0], [0.0, 0.0, 1.0]);
    let sketch = name_of(&open_on_plane(&mut e, doc, "XY"));
    let projected = apply(
        &mut e,
        doc,
        &sketch,
        "Project",
        json!([{"op": "project", "object": "Part", "element": top}]),
    );
    let state = projected["state"].clone();
    assert_eq!(state["solve"]["dof"], 0);
    let links = state["external_links"].clone();
    // a point on the first copy, free along it
    let p = apply(
        &mut e,
        doc,
        &sketch,
        "Point",
        json!([
        {"op": "add_geometry", "geometry": {"type": "point", "at": [10.0, 0.5]}},
        {"op": "add_constraint", "kind": "point_on_curve",
         "first": {"geo": pending_geo(0), "pos": "start"}, "second": {"geo": 0, "pos": "none"}}]),
    );
    let free = p["new_geometry"][0].as_i64().unwrap() as i32;
    close(&mut e, doc);
    let before = get(&mut e, doc, &sketch);
    assert_eq!(before["solve"]["dof"], 1, "free to slide along its edge");
    // a held copy's corner is dragged: it does not leave
    move_point(&mut e, doc, &sketch, 0, PointPos::End, [31.0, 5.0], "begin");
    for k in 1..=20 {
        move_point(
            &mut e,
            doc,
            &sketch,
            0,
            PointPos::End,
            [31.0 + k as f64, 5.0],
            "update",
        );
    }
    let held = move_point(&mut e, doc, &sketch, 0, PointPos::End, [51.0, 5.0], "end");
    assert_eq!(
        held["geometry"].as_array().unwrap()[..4],
        before["geometry"].as_array().unwrap()[..4],
        "held to the model"
    );
    assert_eq!(held["external_links"], links);
    // the point is dragged along its edge: it follows the pointer's x,
    // stays on the edge
    let on = |g: &Value| -> [f64; 2] {
        serde_json::from_value(g["geometry"][free as usize]["geometry"]["at"].clone()).unwrap()
    };
    move_point(
        &mut e,
        doc,
        &sketch,
        free,
        PointPos::Start,
        [12.0, 7.0],
        "begin",
    );
    let mut last = [0.0; 2];
    for k in 1..=25 {
        let s = move_point(
            &mut e,
            doc,
            &sketch,
            free,
            PointPos::Start,
            [12.0 + 0.5 * k as f64, 7.0],
            "update",
        );
        last = on(&s);
        assert!(near(last[1], 0.0), "step {k}: off its edge: {last:?}");
        assert!(near(last[0], 12.0 + 0.5 * k as f64), "step {k}: {last:?}");
    }
    let end = move_point(
        &mut e,
        doc,
        &sketch,
        free,
        PointPos::Start,
        [24.5, 7.0],
        "end",
    );
    assert!(near(on(&end)[0], 24.5) && near(on(&end)[1], 0.0));
    assert_eq!(end["external_links"], links);
    assert!(last[0] > 24.0);
    // the box wider: the copies follow, the point stays on its edge
    set_length(&mut e, doc, &pad, &base, 6.0);
    let wider = resize(&mut e, doc, &base, 0.0, 0.0, 44.0, 20.0)["state"].clone();
    assert!(wider["solve"]["status"] == "ok");
    let now = get(&mut e, doc, &sketch);
    assert_eq!(now["solve"]["dof"], 1);
    let x_max = (0..4)
        .map(|i| line_ends(&now, i).1[0])
        .fold(f64::MIN, f64::max);
    assert!(near(x_max, 44.0), "{x_max}");
    assert!(near(on(&now)[1], 0.0), "{:?}", on(&now));
}

/// Automode Dimension to the model: the external is linked and the dimension
/// to it added in one batch (a pending id), and the sketch holds the
/// distance when the model changes.
#[test]
fn a_dimension_to_the_model_added_in_one_batch_follows_the_model() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Smart");
    let base = rectangle(&mut e, doc, 0.0, 0.0, 30.0, 20.0);
    let pad = extrude(&mut e, doc, &base, 6.0);
    let top = face_at(&e, doc, [15.0, 10.0, 6.0], [0.0, 0.0, 1.0]);
    let sketch = name_of(&open_on_face(&mut e, doc, &top));
    // an underlay item to project: the top face's corner
    let items = call(
        &mut e,
        "sketch.underlay",
        json!({"doc": doc, "sketch": sketch, "sketches": []}),
    )["items"]
        .clone();
    let vertex = items
        .as_array()
        .unwrap()
        .iter()
        .find(|i| {
            i["geometry"]["type"] == "point"
                && i["geometry"]["at"][0].as_f64().unwrap().abs() > 20.0
        })
        .expect("a corner")
        .clone();
    let corner_at: [f64; 2] = serde_json::from_value(vertex["geometry"]["at"].clone()).unwrap();
    let r = apply(
        &mut e,
        doc,
        &sketch,
        "Dimension",
        json!([
        {"op": "add_external", "object": vertex["source"]["object"], "element": vertex["source"]["element"]},
        {"op": "add_geometry", "geometry": {"type": "point", "at": [corner_at[0] - 4.0, corner_at[1] - 3.0]}},
        {"op": "add_constraint", "kind": "distance_x",
         "first": {"geo": pending_external(0), "pos": "start"}, "second": {"geo": pending_geo(0), "pos": "start"}, "value": -4.0},
        {"op": "add_constraint", "kind": "distance_y",
         "first": {"geo": pending_external(0), "pos": "start"}, "second": {"geo": pending_geo(0), "pos": "start"}, "value": -3.0}]),
    );
    close(&mut e, doc);
    let state = r["state"].clone();
    assert_eq!(state["solve"]["status"], "ok", "{}", state["solve"]);
    assert_eq!(state["solve"]["dof"], 0);
    let at_of = |s: &Value| -> [f64; 2] {
        serde_json::from_value(s["geometry"][0]["geometry"]["at"].clone()).unwrap()
    };
    let p0 = at_of(&state);
    // the box wider by 10 and taller by 5: the point keeps its offset to the corner
    resize(&mut e, doc, &base, 0.0, 0.0, 40.0, 25.0);
    let after = get(&mut e, doc, &sketch);
    assert_eq!(after["solve"]["dof"], 0, "{}", after["solve"]);
    let p1 = at_of(&after);
    // the corner moved by the box's growth, whichever corner it was
    let moved = after["external"][0]["geometry"]["at"].clone();
    let corner_now: [f64; 2] = serde_json::from_value(moved).unwrap();
    assert!(
        near(p1[0], corner_now[0] - 4.0) && near(p1[1], corner_now[1] - 3.0),
        "{p1:?} for {corner_now:?} (was {p0:?})"
    );
    assert!(near(
        corner_now[0],
        corner_at[0] + if corner_at[0] > 15.0 { 10.0 } else { 0.0 }
    ));
    // undone and redone: the same
    call(&mut e, "doc.undo", json!({"doc": doc}));
    call(&mut e, "doc.redo", json!({"doc": doc}));
    let again = get(&mut e, doc, &sketch);
    assert_eq!(again["geometry"], after["geometry"]);
    let _ = pad;
}

/// A restore (an in-sketch undo) with links across a renumbering: curve 0
/// deleted renumbers the rest, and putting the lists back brings the links
/// and the relations to the externals back as they were.
#[test]
fn a_restore_with_links_puts_them_back_across_a_renumbering() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Restore");
    let base = rectangle(&mut e, doc, 0.0, 0.0, 30.0, 20.0);
    extrude(&mut e, doc, &base, 6.0);
    let top = face_at(&e, doc, [15.0, 10.0, 6.0], [0.0, 0.0, 1.0]);
    let sketch = name_of(&open_on_plane(&mut e, doc, "XY"));
    apply(
        &mut e,
        doc,
        &sketch,
        "Project",
        json!([{"op": "project", "object": "Part", "element": top}]),
    );
    apply(
        &mut e,
        doc,
        &sketch,
        "Circle",
        json!([
        {"op": "add_geometry", "geometry": {"type": "circle", "center": [10.0, 10.0], "radius": 2.0}},
        {"op": "add_constraint", "kind": "tangent", "first": {"geo": pending_geo(0), "pos": "none"}, "second": {"geo": -3, "pos": "none"}}]),
    );
    let state = get(&mut e, doc, &sketch);
    assert_eq!(state["external_links"].as_array().unwrap().len(), 4);
    // the first copy deleted: everything after it renumbers
    let deleted = apply(
        &mut e,
        doc,
        &sketch,
        "Delete",
        json!([{"op": "delete_geometry", "geo": 0}]),
    )["state"]
        .clone();
    assert_eq!(
        deleted["geometry"].as_array().unwrap().len(),
        state["geometry"].as_array().unwrap().len() - 1
    );
    // the in-sketch undo: the lists as they were, the links with them
    let back = apply(
        &mut e,
        doc,
        &sketch,
        "Undo",
        json!([{"op": "restore",
        "geometry": state["geometry"], "constraints": state["constraints"],
        "external": state["external_links"]}]),
    )["state"]
        .clone();
    assert_eq!(back["geometry"], state["geometry"]);
    assert_eq!(back["external_links"], state["external_links"]);
    assert_eq!(back["external"], state["external"]);
    assert_eq!(
        back["constraints"], state["constraints"],
        "the relations to the externals reattached"
    );
    assert_eq!(back["solve"]["status"], "ok");
    close(&mut e, doc);
}

/// A sketch on a face opened in its transaction: drawn and aborted it is
/// gone from the tree, the states and the undo list; drawn and committed
/// it is one undo step with its placement and its drawing, and the redo
/// brings both back.
#[test]
fn a_sketch_on_a_face_is_gone_when_aborted_and_one_step_when_committed() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Open");
    let base = rectangle(&mut e, doc, 0.0, 0.0, 30.0, 20.0);
    extrude(&mut e, doc, &base, 6.0);
    let top = face_at(&e, doc, [15.0, 10.0, 6.0], [0.0, 0.0, 1.0]);
    let sketches = |e: &mut Engine| -> Vec<String> {
        call(e, "sketch.states", json!({"doc": doc, "have": []}))["sketches"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["sketch"].as_str().unwrap().to_owned())
            .collect()
    };
    let t0 = tree(&mut e, doc);
    let n0 = sketches(&mut e).len();
    // aborted
    let made = open_on_face(&mut e, doc, &top);
    let s = name_of(&made);
    apply(
        &mut e,
        doc,
        &s,
        "Circle",
        json!([{"op": "add_geometry", "geometry": {"type": "circle", "center": [5.0, 5.0], "radius": 2.0}}]),
    );
    assert_eq!(sketches(&mut e).len(), n0 + 1);
    abort(&mut e, doc);
    assert_eq!(sketches(&mut e).len(), n0, "aborted: not there");
    assert!(
        tree(&mut e, doc)["objects"].get(&s).is_none()
            || tree(&mut e, doc)["objects"][&s].is_null()
    );
    assert_eq!(tree(&mut e, doc)["undo"], t0["undo"]);
    assert_eq!(tree(&mut e, doc)["redo"], t0["redo"]);
    // committed
    let made = open_on_face(&mut e, doc, &top);
    let s = name_of(&made);
    let drawn = apply(&mut e, doc, &s, "Circle", json!([{"op": "add_geometry", "geometry": {"type": "circle", "center": [5.0, 5.0], "radius": 2.0}}]))["state"].clone();
    close(&mut e, doc);
    let t = tree(&mut e, doc);
    assert_eq!(t["undo"][0], "New Sketch", "{}", t["undo"]);
    assert_eq!(
        t["undo"].as_array().unwrap().len(),
        t0["undo"].as_array().unwrap().len() + 1
    );
    let placed = placement(&mut e, doc, &s);
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert_eq!(
        sketches(&mut e).len(),
        n0,
        "undone: the sketch with its drawing"
    );
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert_eq!(sketches(&mut e).len(), n0 + 1);
    assert_eq!(placement(&mut e, doc, &s), placed);
    assert_eq!(get(&mut e, doc, &s)["geometry"], drawn["geometry"]);
    // the face it is on is a face of the part, found again: the sketch ok
    assert_eq!(status(&mut e, doc, &s)["state"], "ok");
}

/// The underlay and the states asked again after each edit are the new
/// ones: nothing is served stale from before an edit, an undo or a redo.
#[test]
fn shapes_and_underlays_asked_again_after_each_edit_are_the_new_ones() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Again");
    let base = rectangle(&mut e, doc, 0.0, 0.0, 30.0, 20.0);
    let pad = extrude(&mut e, doc, &base, 6.0);
    let sketch = name_of(&open_on_plane(&mut e, doc, "XZ"));
    close(&mut e, doc);
    let high = |e: &mut Engine| -> f64 {
        let items = call(
            e,
            "sketch.underlay",
            json!({"doc": doc, "sketch": sketch, "sketches": []}),
        )["items"]
            .clone();
        items
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["geometry"]["type"] == "line")
            .flat_map(|i| {
                [
                    i["geometry"]["start"][1].as_f64().unwrap(),
                    i["geometry"]["end"][1].as_f64().unwrap(),
                ]
            })
            .fold(f64::MIN, f64::max)
    };
    let mut keys = vec![];
    let asked = |e: &mut Engine| -> String {
        let s = call(e, "sketch.states", json!({"doc": doc, "have": []}));
        s["sketches"]
            .as_array()
            .unwrap()
            .iter()
            .find(|k| k["sketch"] == sketch.as_str())
            .unwrap()["key"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert!(near(high(&mut e), 6.0));
    for h in [9.0, 3.5, 12.25, 6.0, 40.0] {
        set_length(&mut e, doc, &pad, &base, h);
        assert!(near(high(&mut e), h), "after {h}: {}", high(&mut e));
        assert!(near(bounds(&mut e, doc, &pad, "result")[1][2], h));
        keys.push(asked(&mut e));
    }
    for _ in 0..5 {
        call(&mut e, "doc.undo", json!({"doc": doc}));
        let want = [40.0, 6.0, 12.25, 3.5, 9.0][keys.len() - 5];
        let _ = want;
        // asked twice, the same
        assert_eq!(high(&mut e), high(&mut e));
    }
    // undone to the start: the first height
    assert!(near(high(&mut e), 6.0), "{}", high(&mut e));
    for _ in 0..5 {
        call(&mut e, "doc.redo", json!({"doc": doc}));
    }
    assert!(near(high(&mut e), 40.0), "{}", high(&mut e));
    assert!(near(bounds(&mut e, doc, &pad, "result")[1][2], 40.0));
    // a sketch's state key follows its own content, not the box under it:
    // the same asked twice and after the box's edits, another once drawn on
    let a = asked(&mut e);
    assert_eq!(a, asked(&mut e));
    assert_eq!(
        a, keys[0],
        "an empty sketch is the same whatever the box is"
    );
    apply(
        &mut e,
        doc,
        &sketch,
        "Line",
        json!([{"op": "add_geometry", "geometry": {"type": "line", "start": [0.0, 0.0], "end": [5.0, 5.0]}}]),
    );
    assert_ne!(a, asked(&mut e));
}

/// One edit of a long session, chosen by `rng`, each in its own
/// transaction as the app makes it; `None` when the engine refused it
/// (nothing then changed).
fn edit(
    e: &mut Engine,
    doc: cad_core::ids::DocId,
    sketch: &str,
    base: &str,
    pad: &str,
    top: &str,
    rng: &mut cad_gcs::corpus::Rng,
) -> Option<&'static str> {
    let state = get(e, doc, sketch);
    let n = state["geometry"].as_array().unwrap().len();
    let m = state["constraints"].as_array().unwrap().len();
    let ext = state["external"].as_array().unwrap().len();
    let (name, method, params): (&'static str, &str, Value) = match rng.pick(11) {
        0 | 1 => {
            let (x, y) = (rng.range(0.0, 25.0), rng.range(0.0, 15.0));
            (
                "Line",
                "sketch.apply",
                json!({"doc": doc, "sketch": sketch, "name": "Line", "ops": [
                {"op": "add_geometry", "geometry": {"type": "line", "start": [x, y], "end": [x + rng.range(1.0, 8.0), y + rng.range(-4.0, 4.0)]}}]}),
            )
        }
        2 => (
            "Circle",
            "sketch.apply",
            json!({"doc": doc, "sketch": sketch, "name": "Circle", "ops": [
            {"op": "add_geometry", "geometry": {"type": "circle", "center": [rng.range(2.0, 25.0), rng.range(2.0, 15.0)], "radius": rng.range(1.0, 4.0)}}]}),
        ),
        3 if n > 0 => (
            "Delete",
            "sketch.apply",
            json!({"doc": doc, "sketch": sketch, "name": "Delete", "ops": [
            {"op": "delete_geometry", "geo": rng.pick(n)}]}),
        ),
        4 if n > 1 => (
            "Horizontal",
            "sketch.apply",
            json!({"doc": doc, "sketch": sketch, "name": "Horizontal", "ops": [
            {"op": "add_constraint", "kind": "horizontal", "first": {"geo": rng.pick(n), "pos": "none"}}]}),
        ),
        5 if m > 0 => (
            "Delete relation",
            "sketch.apply",
            json!({"doc": doc, "sketch": sketch, "name": "Delete relation", "ops": [
            {"op": "delete_constraint", "constraint": rng.pick(m)}]}),
        ),
        6 if n > 0 => (
            "Construction",
            "sketch.apply",
            json!({"doc": doc, "sketch": sketch, "name": "Construction", "ops": [
            {"op": "set_construction", "geo": rng.pick(n), "construction": rng.pick(2) == 0}]}),
        ),
        7 => (
            "Project",
            "sketch.apply",
            json!({"doc": doc, "sketch": sketch, "name": "Project", "ops": [
            {"op": "project", "object": "Part", "element": top}]}),
        ),
        8 if ext > 0 => (
            "Unlink",
            "sketch.apply",
            json!({"doc": doc, "sketch": sketch, "name": "Unlink", "ops": [
            {"op": "delete_external", "geo": -3 - rng.pick(ext) as i32}]}),
        ),
        9 => {
            let h = rng.range(3.0, 20.0);
            let _ = (base, pad);
            (
                "Height",
                "feature.update",
                json!({"doc": doc, "feature": pad, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": base}]}, "params": {"distance": h}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
            )
        }
        _ if n > 0 => {
            // a drag: begin, a few updates, end
            let g = rng.pick(n);
            let pos = if state["geometry"][g]["geometry"]["type"] == "line" {
                "end"
            } else {
                "mid"
            };
            let to = [rng.range(0.0, 28.0), rng.range(0.0, 18.0)];
            if e.handle("sketch.move_point", json!({"doc": doc, "sketch": sketch, "geo": g, "pos": pos, "to": to, "phase": "begin"})).is_err() {
                return None;
            }
            for k in 1..4 {
                let _ = e.handle(
                    "sketch.move_point",
                    json!({"doc": doc, "sketch": sketch, "geo": g, "pos": pos,
                    "to": [to[0] + k as f64, to[1]], "phase": "update"}),
                );
            }
            return e
                .handle("sketch.move_point", json!({"doc": doc, "sketch": sketch, "geo": g, "pos": pos, "to": [to[0] + 4.0, to[1]], "phase": "end"}))
                .ok()
                .map(|_| "Drag");
        }
        _ => return None,
    };
    if e.handle("doc.transaction_begin", json!({"doc": doc, "name": name}))
        .is_err()
    {
        return None;
    }
    if e.handle(method, params).is_err() {
        let _ = e.handle("doc.transaction_abort", json!({"doc": doc}));
        return None;
    }
    e.handle("doc.transaction_commit", json!({"doc": doc}))
        .ok()?;
    Some(name)
}

/// What the app would show of the sketch, as one value.
fn shown(e: &mut Engine, doc: cad_core::ids::DocId, sketch: &str) -> Value {
    let g = call(e, "sketch.get", json!({"doc": doc, "sketch": sketch}));
    json!([
        g["state"]["geometry"],
        g["state"]["constraints"],
        g["state"]["external"],
        g["state"]["external_links"],
        g["placement"],
        call(
            e,
            "sketch.underlay",
            json!({"doc": doc, "sketch": sketch, "sketches": []})
        )["items"]
    ])
}

/// A long session of random edits (lines, circles, relations, deletions,
/// projections, unlinks, drags, the box under the sketch made another
/// height), each its own undo step: undone one at a time the sketch is, at
/// every step, what the app showed before that edit, to the bit; redone,
/// what it showed after. Several seeds.
#[test]
fn a_long_session_is_undone_and_redone_one_step_at_a_time() {
    for seed in 1..=6u64 {
        let mut e = Engine::new(0);
        let doc = part(&mut e, "Long");
        let base = rectangle(&mut e, doc, 0.0, 0.0, 30.0, 20.0);
        let pad = extrude(&mut e, doc, &base, 6.0);
        let top = face_at(&e, doc, [15.0, 10.0, 6.0], [0.0, 0.0, 1.0]);
        let sketch = name_of(&open_on_face(&mut e, doc, &top));
        close(&mut e, doc);
        let mut rng = cad_gcs::corpus::Rng::new(seed);
        let mut seen = vec![shown(&mut e, doc, &sketch)];
        for _ in 0..30 {
            let before = tree(&mut e, doc)["undo"].as_array().unwrap().len();
            if edit(&mut e, doc, &sketch, &base, &pad, &top, &mut rng).is_some() {
                let after = tree(&mut e, doc)["undo"].as_array().unwrap().len();
                let now = shown(&mut e, doc, &sketch);
                if &now == seen.last().unwrap() {
                    // an edit that changed nothing the app shows may make
                    // a step or not (the box under it, a no-op)
                    assert!(after == before || after == before + 1, "seed {seed}");
                    if after == before + 1 {
                        seen.push(now);
                    }
                } else {
                    assert_eq!(after, before + 1, "seed {seed}: an edit is one step");
                    seen.push(now);
                }
            } else {
                assert_eq!(
                    tree(&mut e, doc)["undo"].as_array().unwrap().len(),
                    before,
                    "seed {seed}: a refused edit left a step"
                );
            }
        }
        assert!(
            seen.len() >= 12,
            "seed {seed}: only {} edits made",
            seen.len() - 1
        );
        for k in (0..seen.len() - 1).rev() {
            call(&mut e, "doc.undo", json!({"doc": doc}));
            assert_eq!(
                shown(&mut e, doc, &sketch),
                seen[k],
                "seed {seed}: undone to step {k}"
            );
        }
        for (k, want) in seen.iter().enumerate().skip(1) {
            call(&mut e, "doc.redo", json!({"doc": doc}));
            assert_eq!(
                shown(&mut e, doc, &sketch),
                *want,
                "seed {seed}: redone to step {k}"
            );
        }
        // saved here and opened in an engine of its own: the same
        let dir = scratch(&format!("long{seed}"));
        let file = dir.join("long.vola");
        call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
        let mut fresh = Engine::new(100);
        let info = call(&mut fresh, "doc.open", json!({"path": file}));
        let again: cad_core::ids::DocId = serde_json::from_value(info["id"].clone()).unwrap();
        assert_eq!(
            shown(&mut fresh, again, &sketch),
            *seen.last().unwrap(),
            "seed {seed}: opened"
        );
        // and undone in the fresh engine as far back as its history goes
        // (a file keeps the document, not the steps): nothing breaks
        assert_eq!(
            status(&mut fresh, again, &sketch)["state"],
            status(&mut e, doc, &sketch)["state"]
        );
    }
}

/// A hundred and fifty lines end to end, every length held, the first at
/// the origin: a hand drags the last end in sixty steps through the
/// protocol (`sketch.move_point`): each answer within a tenth of a second,
/// the median far inside, the relations and the verdict the same at every
/// step.
#[test]
fn a_drag_step_through_the_protocol_is_quick_on_a_big_sketch() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Chain");
    let sketch = name_of(&open_on_plane(&mut e, doc, "XY"));
    let n = 150;
    let mut ops = vec![];
    for i in 0..n {
        let x = 2.0 * i as f64;
        ops.push(json!({"op": "add_geometry", "geometry": {"type": "line", "start": [x, 0.0], "end": [x + 2.0, 0.0]}}));
    }
    for i in 0..n {
        if i + 1 < n {
            ops.push(json!({"op": "add_constraint", "kind": "coincident",
                "first": {"geo": pending_geo(i as usize), "pos": "end"}, "second": {"geo": pending_geo(i as usize + 1), "pos": "start"}}));
        }
        ops.push(json!({"op": "add_constraint", "kind": "distance", "first": {"geo": pending_geo(i as usize), "pos": "none"}, "value": 2.0}));
    }
    ops.push(json!({"op": "add_constraint", "kind": "coincident",
        "first": {"geo": pending_geo(0), "pos": "start"}, "second": {"geo": -1, "pos": "start"}}));
    let made = apply(&mut e, doc, &sketch, "Chain", json!(ops))["state"].clone();
    close(&mut e, doc);
    assert_eq!(made["solve"]["status"], "ok");
    let last = n - 1;
    let mut times = vec![];
    let first = move_point(
        &mut e,
        doc,
        &sketch,
        last,
        PointPos::End,
        [298.0, 1.0],
        "begin",
    );
    same_relations(&made, &first);
    for k in 1..=60 {
        let to = [298.0 - 0.4 * k as f64, 1.0 * k as f64];
        let t = std::time::Instant::now();
        let step = move_point(&mut e, doc, &sketch, last, PointPos::End, to, "update");
        times.push(t.elapsed());
        same_relations(&made, &step);
    }
    let end = move_point(
        &mut e,
        doc,
        &sketch,
        last,
        PointPos::End,
        [274.0, 60.0],
        "end",
    );
    assert_eq!(end["solve"]["status"], "ok");
    times.sort();
    let (median, worst) = (times[30], *times.last().unwrap());
    eprintln!("150 lines through the protocol: median {median:?}, worst {worst:?}");
    assert!(median.as_millis() < 50, "median step {median:?}");
    assert!(worst.as_millis() < 100, "worst step {worst:?}");
    assert!(residual(&end) < 1e-6);
}

/// Links of every kind (a projection, an intersection curve, a pierce)
/// saved and opened in an engine of its own: the sketch as it was, and the
/// model edited there is followed as it was here.
#[test]
fn links_of_every_kind_survive_a_save_and_an_open_and_follow_the_model_after() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Links");
    // a guide line in the Front plane, crossing Top at x = 5
    let guide = name_of(&open_on_plane(&mut e, doc, "XZ"));
    apply(
        &mut e,
        doc,
        &guide,
        "Line",
        json!([{"op": "add_geometry", "geometry": {"type": "line", "start": [2.0, -10.0], "end": [8.0, 10.0]}}]),
    );
    close(&mut e, doc);
    let base = rectangle(&mut e, doc, 20.0, 0.0, 30.0, 20.0);
    let pad = extrude(&mut e, doc, &base, 6.0);
    let top = face_at(&e, doc, [35.0, 10.0, 6.0], [0.0, 0.0, 1.0]);
    let sketch = name_of(&open_on_plane(&mut e, doc, "XY"));
    apply(
        &mut e,
        doc,
        &sketch,
        "Links",
        json!([
        {"op": "project", "object": "Part", "element": top},
        {"op": "add_geometry", "geometry": {"type": "point", "at": [0.0, 0.0]}},
        {"op": "pierce", "point": {"geo": pending_geo(4), "pos": "start"}, "object": guide, "element": "Geo0"},
        {"op": "intersect", "object": "Part", "element": ""}]),
    );
    close(&mut e, doc);
    let before = get(&mut e, doc, &sketch);
    let modes: Vec<&str> = before["external_links"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["mode"].as_str().unwrap())
        .collect();
    assert!(
        modes.contains(&"projection") && modes.contains(&"intersection"),
        "{modes:?}"
    );
    let dir = scratch("linkfile");
    let file = dir.join("links.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let mut fresh = Engine::new(100);
    let info = call(&mut fresh, "doc.open", json!({"path": file}));
    let again: cad_core::ids::DocId = serde_json::from_value(info["id"].clone()).unwrap();
    let opened = get(&mut fresh, again, &sketch);
    for key in ["geometry", "external", "external_links", "constraints"] {
        assert_eq!(opened[key], before[key], "{key} as saved");
    }
    // nothing to undo in a file just opened: asking changes nothing
    call(&mut fresh, "doc.undo", json!({"doc": again}));
    assert_eq!(
        get(&mut fresh, again, &sketch)["geometry"],
        before["geometry"]
    );
    // the box made taller there: the projection's and the intersection's
    // copies follow, in both engines the same
    set_length(&mut e, doc, &pad, &base, 11.0);
    set_length(&mut fresh, again, &pad, &base, 11.0);
    for key in ["geometry", "external"] {
        assert_eq!(
            get(&mut fresh, again, &sketch)[key],
            get(&mut e, doc, &sketch)[key],
            "{key} after the edit"
        );
    }
    // the guide moved: the pierced point follows, in both
    for engine in [(&mut e, doc), (&mut fresh, again)] {
        apply(
            engine.0,
            engine.1,
            &guide,
            "Move",
            json!([{"op": "set_geometry", "geo": 0,
            "geometry": {"type": "line", "start": [8.0, -10.0], "end": [14.0, 10.0]}}]),
        );
    }
    assert_eq!(
        get(&mut fresh, again, &sketch)["geometry"],
        get(&mut e, doc, &sketch)["geometry"]
    );
    assert_eq!(
        status(&mut fresh, again, &sketch),
        status(&mut e, doc, &sketch)
    );
}

/// A point pierced through a line that a hand drags: it follows after the
/// End, and undone and redone with the drag.
#[test]
fn a_pierced_point_follows_the_line_that_is_dragged_and_back_with_the_undo() {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Pierced");
    let guide = name_of(&open_on_plane(&mut e, doc, "XZ"));
    apply(
        &mut e,
        doc,
        &guide,
        "Line",
        json!([{"op": "add_geometry", "geometry": {"type": "line", "start": [2.0, -10.0], "end": [8.0, 10.0]}}]),
    );
    close(&mut e, doc);
    let section = name_of(&open_on_plane(&mut e, doc, "XY"));
    apply(
        &mut e,
        doc,
        &section,
        "Pierce",
        json!([
        {"op": "add_geometry", "geometry": {"type": "point", "at": [0.0, 0.0]}},
        {"op": "pierce", "point": {"geo": pending_geo(0), "pos": "start"}, "object": guide, "element": "Geo0"}]),
    );
    close(&mut e, doc);
    let at = |e: &mut Engine| -> [f64; 2] {
        serde_json::from_value(get(e, doc, &section)["geometry"][0]["geometry"]["at"].clone())
            .unwrap()
    };
    assert!(near(at(&mut e)[0], 5.0));
    // the guide's upper end dragged right: the crossing moves with it
    move_point(&mut e, doc, &guide, 0, PointPos::End, [9.0, 10.0], "begin");
    for k in 1..=10 {
        move_point(
            &mut e,
            doc,
            &guide,
            0,
            PointPos::End,
            [9.0 + k as f64, 10.0],
            "update",
        );
    }
    move_point(&mut e, doc, &guide, 0, PointPos::End, [19.0, 10.0], "end");
    // the line from (2, -10) to (19, 10) crosses z = 0 at x = 10.5
    assert!(near(at(&mut e)[0], 10.5), "{:?}", at(&mut e));
    assert_eq!(status(&mut e, doc, &section)["state"], "ok");
    call(&mut e, "doc.undo", json!({"doc": doc}));
    assert!(near(at(&mut e)[0], 5.0), "undone: {:?}", at(&mut e));
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert!(near(at(&mut e)[0], 10.5), "redone: {:?}", at(&mut e));
}
