//! The engine's handlers in-process: the slice saved and opened again
//! equal shape by shape and id by id, building nothing; undo and redo
//! through the protocol; files that are not whole refused.

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_features::Built;
use cad_protocol::sketch::{ConstraintKind, GeoId, GeoRef, Geometry, PointPos};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn call(e: &mut Engine, method: &str, params: Value) -> Value {
    match e.handle(method, params.clone()) {
        Ok((v, _)) => v,
        Err(err) => panic!("{method} {params}: {err:?}"),
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cad-engine-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The slice: a rectangle w by h from the origin, extruded, its corner
/// edge at (w, 0) filleted.
fn slice(e: &mut Engine, w: f64) -> DocId {
    let info = call(e, "doc.new", json!({"label": "Slice", "part": true}));
    let doc: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    let made = call(
        e,
        "sketch.create",
        json!({"doc": doc, "support": {"on": "face", "object": "XY_Plane", "element": ""}, "label": "Sketch1"}),
    );
    let sketch = made["sketch"].as_str().unwrap().to_owned();
    let c = [[0.3, 0.1], [w - 0.2, -0.1], [w + 0.4, 9.7], [0.1, 10.2]];
    let mut ops: Vec<Value> = (0..4)
        .map(|i| json!({"op": "add_geometry", "geometry": Geometry::Line {start: c[i], end: c[(i + 1) % 4]}}))
        .collect();
    let p = |i: i32, pos| GeoRef {
        geo: cad_protocol::sketch::pending_geo(i as usize),
        pos,
    };
    let mut rel = |kind: ConstraintKind, a: GeoRef, b: Option<GeoRef>, v: Option<f64>| {
        ops.push(json!({"op": "add_constraint", "kind": kind, "first": a, "second": b, "value": v}))
    };
    for i in 0..4 {
        rel(
            ConstraintKind::Coincident,
            p(i, PointPos::End),
            Some(p((i + 1) % 4, PointPos::Start)),
            None,
        );
    }
    rel(ConstraintKind::Horizontal, p(0, PointPos::None), None, None);
    rel(ConstraintKind::Horizontal, p(2, PointPos::None), None, None);
    rel(ConstraintKind::Vertical, p(1, PointPos::None), None, None);
    rel(ConstraintKind::Vertical, p(3, PointPos::None), None, None);
    rel(
        ConstraintKind::Distance,
        p(0, PointPos::None),
        None,
        Some(w),
    );
    rel(
        ConstraintKind::Distance,
        p(1, PointPos::None),
        None,
        Some(10.0),
    );
    rel(
        ConstraintKind::Coincident,
        p(0, PointPos::Start),
        Some(GeoRef {
            geo: GeoId(-1),
            pos: PointPos::Start,
        }),
        None,
    );
    let applied = call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Rectangle", "ops": ops}),
    );
    assert_eq!(applied["state"]["solve"]["dof"], 0);
    call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": 5.0}, "options": {"end": "blind"}}}),
    );
    let body = e.docs[&doc].bodies_at_bar().unwrap().0[0].clone();
    let edge = (1..=body.shape.edges.len() as u32)
        .find(|&i| {
            let x = &body.shape.topology.edges[i as usize - 1];
            (x.start[0] - w).abs() < 1e-7 && x.start[1].abs() < 1e-7 && (x.end[0] - w).abs() < 1e-7
        })
        .unwrap();
    call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": format!("Edge{edge}")}]}, "params": {"radius": 2.0}, "options": {"type": "fillet"}}}),
    );
    doc
}

/// An object's id and its shapes, each as described and its ids.
type Results = Vec<(u64, Vec<(String, Vec<String>)>)>;

/// Every object's result: each shape's every element as it is (its
/// geometry and what touches it, element by element in OCCT's order) and
/// its id, in order.
fn results(e: &Engine, doc: DocId) -> Results {
    let d = &e.docs[&doc];
    d.results
        .built
        .iter()
        .map(|(id, b)| {
            let shapes = match b.result.as_ref().map(|r| &**r) {
                Ok(Built::Sketch { wires: Some(w), .. }) => vec![w],
                Ok(Built::Sketch { wires: None, .. }) => vec![],
                Ok(Built::Solid { bodies, tool, .. }) => {
                    bodies.iter().map(|b| &b.shape).chain(tool.iter()).collect()
                }
                // a reference plane, axis or point has no shape
                Ok(Built::Datum(_)) => vec![],
                Err(e) => panic!("{id:?} failed: {e}"),
            };
            (
                id.0,
                shapes
                    .into_iter()
                    .map(|n| {
                        (
                            format!("{:?}", n.shape.describe().unwrap()),
                            n.ids()
                                .iter()
                                .map(|(k, i)| format!("{k:?}{}", i.hex()))
                                .collect(),
                        )
                    })
                    .collect(),
            )
        })
        .collect()
}

#[test]
fn a_saved_part_opens_equal_shape_by_shape_and_id_by_id_building_nothing() {
    let dir = scratch("roundtrip");
    let mut e = Engine::new(0);
    let doc = slice(&mut e, 20.0);
    let before = results(&e, doc);
    let tree_before = call(&mut e, "doc.tree", json!({"doc": doc}));
    let file = dir.join("Slice.vola");
    call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": file, "data": {"view": {"camera": null, "objects": []}}}),
    );
    call(&mut e, "doc.close", json!({"doc": doc}));
    let info = call(&mut e, "doc.open", json!({"path": file}));
    let opened: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    assert_eq!(results(&e, opened), before, "shape by shape, id by id");
    let report = {
        let cancel = e.cancel.clone();
        e.docs.get_mut(&opened).unwrap().rebuild(&cancel)
    };
    assert!(
        report.built.is_empty() && report.reused.is_empty(),
        "opening builds nothing: {report:?}"
    );
    let tree_after = call(&mut e, "doc.tree", json!({"doc": opened}));
    assert_eq!(tree_after["part"], tree_before["part"], "the same part");
    assert_eq!(tree_after["undo"], json!([]), "nothing to undo");
    let data = call(&mut e, "doc.data", json!({"doc": opened}));
    assert_eq!(
        data["sections"]["view"],
        json!({"camera": null, "objects": []})
    );
    // saved again: the same model, the same ids and fingerprints, the
    // same shapes element by element (OCCT's bytes for a shape read back
    // out of a compound are not the bytes it was written from)
    let again = dir.join("Again.vola");
    call(&mut e, "doc.save", json!({"doc": opened, "path": again}));
    let a = cad_files::read(&file).unwrap();
    let b = cad_files::read(&again).unwrap();
    assert_eq!(
        a.document.value().unwrap()["model"],
        b.document.value().unwrap()["model"]
    );
    assert_eq!(
        a.features.as_ref().map(|f| &f.1),
        b.features.as_ref().map(|f| &f.1)
    );
    let shape = |bytes: &[u8]| {
        format!(
            "{:?}",
            cad_occt::Shape::from_binary(bytes)
                .unwrap()
                .describe()
                .unwrap()
        )
    };
    assert_eq!(a.results.len(), b.results.len());
    for (x, y) in a.results.iter().zip(&b.results) {
        assert_eq!((&x.name, &x.ids), (&y.name, &y.ids));
        assert_eq!(shape(&x.shape), shape(&y.shape));
    }
    assert_eq!(shape(&a.features.unwrap().0), shape(&b.features.unwrap().0));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_edit_after_opening_keeps_the_fillet_on_its_edge() {
    let dir = scratch("edit");
    let mut e = Engine::new(0);
    let doc = slice(&mut e, 20.0);
    let file = dir.join("Slice.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    call(&mut e, "doc.close", json!({"doc": doc}));
    let info = call(&mut e, "doc.open", json!({"path": file}));
    let doc: DocId = serde_json::from_value(info["id"].clone()).unwrap();
    call(
        &mut e,
        "sketch.apply",
        json!({"doc": doc, "sketch": "Sketch1", "name": "Width",
        "ops": [{"op": "set_datum", "constraint": 8, "value": 35.0}]}),
    );
    let got = call(
        &mut e,
        "feature.get",
        json!({"doc": doc, "feature": "Fillet"}),
    );
    let pts = &got["refs"][0]["points"];
    for p in pts.as_array().unwrap() {
        assert!(
            (p[0].as_f64().unwrap() - 35.0).abs() < 1e-9 && p[1].as_f64().unwrap().abs() < 1e-9,
            "{pts}"
        );
    }
    let tree = call(&mut e, "doc.tree", json!({"doc": doc}));
    for f in tree["part"]["features"].as_array().unwrap() {
        assert_eq!(f["status"]["state"], "ok", "{f}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Undo and redo through the protocol, every step: each state comes back
/// exactly, its results from the cache.
#[test]
fn undo_and_redo_through_the_protocol_restore_every_state() {
    let mut e = Engine::new(0);
    let doc = slice(&mut e, 20.0);
    // three widths, each its own step
    for w in [25.0, 31.0, 22.5] {
        call(
            &mut e,
            "sketch.apply",
            json!({"doc": doc, "sketch": "Sketch1", "name": "Width",
            "ops": [{"op": "set_datum", "constraint": 8, "value": w}]}),
        );
    }
    let mut states = vec![];
    loop {
        states.push((
            call(&mut e, "doc.tree", json!({"doc": doc}))["part"].clone(),
            results(&e, doc),
        ));
        let tree = call(&mut e, "doc.tree", json!({"doc": doc}));
        if tree["undo"].as_array().unwrap().is_empty() {
            break;
        }
        call(&mut e, "doc.undo", json!({"doc": doc}));
    }
    // all the way back: the empty part
    assert_eq!(states.last().unwrap().0["features"], json!([]));
    // and forward again, each state as it was
    for k in (0..states.len() - 1).rev() {
        call(&mut e, "doc.redo", json!({"doc": doc}));
        let now = (
            call(&mut e, "doc.tree", json!({"doc": doc}))["part"].clone(),
            results(&e, doc),
        );
        assert_eq!(now, states[k], "step {k}");
    }
    // an undo after redoing builds nothing: its results are cached
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let cancel = e.cancel.clone();
    let report = e.docs.get_mut(&doc).unwrap().rebuild(&cancel);
    assert!(report.built.is_empty(), "{report:?}");
}

#[test]
fn a_file_cut_short_or_foreign_is_refused_and_nothing_opens() {
    let dir = scratch("damaged");
    let mut e = Engine::new(0);
    let doc = slice(&mut e, 20.0);
    let file = dir.join("Slice.vola");
    call(&mut e, "doc.save", json!({"doc": doc, "path": file}));
    let bytes = std::fs::read(&file).unwrap();
    let open = |e: &mut Engine, p: &Path| e.handle("doc.open", json!({"path": p}));
    for cut in [10, bytes.len() / 2, bytes.len() - 5] {
        let short = dir.join(format!("Short{cut}.vola"));
        std::fs::write(&short, &bytes[..cut]).unwrap();
        let err = open(&mut e, &short).unwrap_err();
        assert!(err.message.contains("could not be read"), "{}", err.message);
    }
    // (words alone would open as an algorithmic part's script)
    let foreign = dir.join("Other.vola");
    std::fs::write(&foreign, b"\x00\x01not a zip at all").unwrap();
    assert!(open(&mut e, &foreign).is_err());
    // the engine's own files only, by what they hold, and only where
    // they are (never by their name)
    assert!(
        open(&mut e, &dir.join("Part.FCStd"))
            .unwrap_err()
            .message
            .contains("could not be read")
    );
    assert!(
        e.handle("doc.save", json!({"doc": doc, "path": dir.join("x.FCStd")}))
            .is_err()
    );
    let docs = call(&mut e, "doc.list", json!({}));
    assert_eq!(
        docs.as_array().unwrap().len(),
        1,
        "nothing half opened: {docs}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_fillet_too_big_is_made_and_fails_saying_why_and_an_undo_takes_it_back() {
    let mut e = Engine::new(0);
    let doc = slice(&mut e, 20.0);
    let made = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": "Fillet",
        "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": "Edge1"}]}, "params": {"radius": 2.0}, "options": {"type": "fillet"}}}),
    );
    assert_eq!(made["recompute"]["ok"], true);
    let tree = call(&mut e, "doc.tree", json!({"doc": doc}));
    let n = tree["undo"].as_array().unwrap().len();
    let big = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": "Fillet",
        "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": "Edge1"}]}, "params": {"radius": 50.0}, "options": {"type": "fillet"}}}),
    );
    assert_eq!(big["recompute"]["ok"], false);
    let failure = &big["recompute"]["failures"][0];
    assert_eq!(failure["object"], "Fillet");
    assert!(
        failure["message"]["en"]
            .as_str()
            .unwrap()
            .contains("50 mm radius does not fit"),
        "{failure}"
    );
    call(&mut e, "doc.undo", json!({"doc": doc}));
    let tree = call(&mut e, "doc.tree", json!({"doc": doc}));
    assert_eq!(tree["undo"].as_array().unwrap().len(), n);
    for f in tree["part"]["features"].as_array().unwrap() {
        assert_eq!(f["status"]["state"], "ok", "{f}");
    }
}

/// The engine's hello lists every tool contract at its version: it builds them
/// all, so the app hides none.
#[test]
fn hello_lists_every_tool_contract_it_builds() {
    let mut e = Engine::default();
    let hello = call(&mut e, "kernel.hello", json!({}));
    let listed: Vec<(String, u32)> = hello["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .map(|t| {
            (
                t["id"].as_str().unwrap().to_owned(),
                t["version"].as_u64().unwrap() as u32,
            )
        })
        .collect();
    for tool in cad_tools::ALL {
        assert!(
            listed.contains(&(tool.id.to_owned(), tool.version)),
            "{} at version {} is not listed",
            tool.id,
            tool.version
        );
    }
    assert_eq!(listed.len(), cad_tools::ALL.len(), "{listed:?}");
}
