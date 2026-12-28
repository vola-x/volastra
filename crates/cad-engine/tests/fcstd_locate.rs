//! A component whose FreeCAD file was not found, located once the user has opened
//! that file and saved it as a part.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_occt::Shape;
use common::*;
use serde_json::{Value, json};
use std::io::Write as _;
use std::path::Path;

/// A slab 4 by 4 by 5, the middle of its foot at `at`.
fn slab(at: [f64; 3]) -> String {
    let stop = cad_occt::Cancel::new();
    let foot = Shape::plane_face(at, [0.0, 0.0, 1.0], 2.0).unwrap();
    let solid = cad_occt::prism(&foot, [0.0, 0.0, 5.0], &stop).unwrap();
    solid.shape.to_brep_text().unwrap()
}

/// A FreeCAD file of `entries`.
fn zipped(file: &Path, entries: &[(&str, &str)]) {
    let mut out = zip::ZipWriter::new(std::fs::File::create(file).unwrap());
    for (name, text) in entries {
        out.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(text.as_bytes()).unwrap();
    }
    out.finish().unwrap();
}

fn component(tree: &Value, label: &str) -> Value {
    let all = tree["assembly"]["components"].as_array().unwrap();
    let found = all.iter().find(|c| c["label"] == label);
    found.unwrap_or_else(|| panic!("no {label}")).clone()
}

/// The link was to one body, in that body's own frame; the part is the whole
/// file, both bodies where the file has them. Located, each component is the one
/// body, where the assembly's file has it, and an undo has it missing again.
#[test]
fn a_located_part_is_where_the_file_had_it() {
    let dir = scratch("fcstd-locate");
    let assembly = include_str!("files/fcstd-lost.xml");
    zipped(&dir.join("Crane.FCStd"), &[("Document.xml", assembly)]);
    // not beside the assembly, where it would be found
    let away = dir.join("elsewhere");
    std::fs::create_dir_all(&away).unwrap();
    let lever = away.join("Lever.FCStd");
    zipped(
        &lever,
        &[
            ("Document.xml", include_str!("files/fcstd-lever.xml")),
            ("Body.brp", &slab([3.0, 0.0, 7.0])),
            ("Other.brp", &slab([0.0, 0.0, 1.0])),
        ],
    );

    let mut e = Engine::new(0);
    let opened = call(&mut e, "doc.open", json!({"path": lever}));
    let id: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    let saved = away.join("Lever.vola");
    call(&mut e, "doc.save", json!({"doc": id, "path": saved}));
    call(&mut e, "doc.close", json!({"doc": id}));

    let opened = call(&mut e, "doc.open", json!({"path": dir.join("Crane.FCStd")}));
    let doc: DocId = serde_json::from_value(opened["id"].clone()).unwrap();
    // saved and opened again first: what each was is kept with the file
    let own = dir.join("Crane.volaasm");
    call(&mut e, "doc.save", json!({"doc": doc, "path": own}));
    call(&mut e, "doc.close", json!({"doc": doc}));
    let opened = call(&mut e, "doc.open", json!({"path": own}));
    let doc: DocId = serde_json::from_value(opened["id"].clone()).unwrap();

    let t = tree(&mut e, doc);
    let names: Vec<Value> = ["Alone", "Over", "Grouped"]
        .map(|l| {
            let c = component(&t, l);
            assert_eq!(c["part"]["missing"], true, "{c}");
            c["name"].clone()
        })
        .to_vec();
    call(
        &mut e,
        "assembly.replace",
        json!({"doc": doc, "components": names, "source": {"path": saved}}),
    );
    let t = tree(&mut e, doc);
    let mut bodies = vec![];
    // its own place taken off, left on, and that of the group it is in
    for (label, want) in [
        ("Alone", [-3.0, 0.0, 83.0]),
        ("Over", [0.0, 0.0, 200.0]),
        ("Grouped", [50.0, -40.0, 0.0]),
    ] {
        let c = component(&t, label);
        assert!(c["part"]["missing"].is_null(), "{c}");
        let at = c["placement"]["translation"].as_array().unwrap();
        for (a, b) in at.iter().zip(want) {
            assert!((a.as_f64().unwrap() - b).abs() < 1e-9, "{label}: {at:?}");
        }
        bodies.push(c["body"].as_str().expect("one body").to_owned());
    }
    assert_eq!(bodies[0], bodies[1]);
    assert_ne!(bodies[0], bodies[2]);

    call(&mut e, "doc.undo", json!({"doc": doc}));
    let c = component(&tree(&mut e, doc), "Alone");
    assert_eq!(c["part"]["missing"], true);
    assert_eq!(c["placement"]["translation"], json!([0.0, 0.0, 90.0]));
}
