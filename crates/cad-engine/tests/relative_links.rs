//! What a saved file keeps of the files it links: each relative to the file's own folder, never an
//! absolute path, so a file names no folder of the computer it was saved on,
//! and a folder moved or copied whole opens with every link found inside it.

mod common;

use cad_engine::Engine;
use common::*;
use serde_json::{Value, json};
use std::io::Read;
use std::path::Path;

/// In the name of the folder everything is saved in, so any path of it a
/// file kept, whole or in part, is found by its bytes.
const MARKER: &str = "where-it-was-saved-7f3c";

/// Every place in a package (its entries' names and bytes, the zip's
/// comment, what its packs hold, and the same inside every package it keeps a
/// copy of) that holds `needle`.
fn holding(bytes: &[u8], at: &str, needle: &[u8], out: &mut Vec<String>) {
    let has = |b: &[u8]| b.windows(needle.len()).any(|w| w == needle);
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a package");
    if has(z.comment()) {
        out.push(format!("{at}: its comment"));
    }
    for (name, data) in cad_files::every_entry(bytes).expect("a package") {
        if has(&data) && !data.starts_with(b"PK") {
            out.push(format!("{at}/{name}"));
        }
    }
    for k in 0..z.len() {
        let mut entry = z.by_index(k).unwrap();
        let name = entry.name().expect("an entry's name").into_owned();
        let mut data = vec![];
        entry.read_to_end(&mut data).unwrap();
        if has(name.as_bytes()) {
            out.push(format!("{at}: the name {name}"));
        }
        if data.starts_with(b"PK") {
            holding(&data, &format!("{at}/{name}"), needle, out);
        } else if has(&data) {
            out.push(format!("{at}/{name}"));
        }
    }
}

fn assembly(e: &mut Engine, label: &str) -> cad_core::ids::DocId {
    let v = call(e, "doc.new", json!({"label": label, "assembly": true}));
    serde_json::from_value(v["id"].clone()).unwrap()
}

fn doc_of(v: &Value) -> cad_core::ids::DocId {
    serde_json::from_value(v["id"].clone()).unwrap()
}

/// A part in a folder below, an assembly using it, a part in a folder
/// beside it that imports it, and an app's section holding a path: saved,
/// not one of the files holds the folder they were saved in, by any path to
/// it; the folder moved, each opens from its new place with what it links
/// found there, and the old place gone, so nothing could be read from it.
#[test]
fn a_saved_file_names_no_folder_and_a_folder_moved_whole_finds_its_own() {
    let root = scratch("relative-links");
    let dir = root.join(MARKER);
    std::fs::create_dir_all(dir.join("parts")).unwrap();
    std::fs::create_dir_all(dir.join("derived")).unwrap();
    let plate_file = dir.join("parts").join("Plate.vola");
    let frame_file = dir.join("Frame.vola");
    let copy_file = dir.join("derived/Copy.vola");

    let mut e = Engine::new(0);
    let plate = part(&mut e, "Plate");
    boss(&mut e, plate, 0.0, 0.0, 40.0, 20.0, 5.0);
    call(
        &mut e,
        "doc.save",
        json!({"doc": plate, "path": plate_file}),
    );

    let frame = assembly(&mut e, "Frame");
    let inserted = call(
        &mut e,
        "assembly.insert",
        json!({"doc": frame, "source": {"path": plate_file}}),
    );
    let component = inserted["made"].as_str().unwrap().to_owned();
    // what the app keeps beside the model goes the same way: a drawing's
    // models, and its BOM's rows keyed by their parts (a body of one too)
    let key = plate_file.display().to_string();
    let mut cells = serde_json::Map::new();
    cells.insert(key.clone(), json!({"part_number": "P-1"}));
    cells.insert(format!("{key}#2"), json!({"part_number": "P-1-2"}));
    call(
        &mut e,
        "doc.save",
        json!({"doc": frame, "path": frame_file,
               "data": {"notes": {"models": [{"label": "Plate", "path": plate_file}],
                                  "cells": cells, "expanded": [key]}}}),
    );

    let copy = part(&mut e, "Copy");
    call(
        &mut e,
        "feature.create",
        json!({"doc": copy,
               "call": {"tool": "feature.import", "version": 1, "options": {"file": plate_file}}}),
    );
    // and a plane of the plate's, copied in: its file lists where that is from
    call(
        &mut e,
        "interface.use",
        json!({"doc": copy, "items": [{
            "source": {"path": plate_file, "label": "Plate"},
            "item": {"id": 7, "label": "Seat", "kind": "plane", "key": "seat",
                     "frame": [[0, 0, 5], [1, 0, 0], [0, 1, 0], [0, 0, 1]]}}]}),
    );
    call(&mut e, "doc.save", json!({"doc": copy, "path": copy_file}));

    // nothing of where they were saved, in any of them
    for file in [&plate_file, &frame_file, &copy_file] {
        let mut found = vec![];
        let bytes = std::fs::read(file).unwrap();
        holding(
            &bytes,
            &file.display().to_string(),
            MARKER.as_bytes(),
            &mut found,
        );
        assert!(
            found.is_empty(),
            "a saved file holds where it was saved: {found:?}"
        );
    }
    // each kept relative to the file holding it
    let saved = cad_files::read(&frame_file).unwrap();
    let document = saved.document.value().unwrap().to_string();
    assert!(
        document.contains(r#""path_rel":"parts/Plate.vola""#),
        "{document}"
    );
    assert_eq!(
        saved.app["notes"]["models"][0]["path_rel"],
        "parts/Plate.vola"
    );
    assert_eq!(
        saved.app["notes"]["cells"]["./parts/Plate.vola#2"]["part_number"],
        "P-1-2"
    );
    assert_eq!(saved.app["notes"]["expanded"][0], "./parts/Plate.vola");
    let saved = cad_files::read(&copy_file).unwrap();
    let document = saved.document.value().unwrap().to_string();
    assert!(
        document.contains(r#""path_rel":"../parts/Plate.vola""#),
        "{document}"
    );
    drop(e);

    let uses = |file: &Path| {
        let read = cad_files::read_results(file, &|_| true).unwrap();
        read.interface["uses"][0]["source"].clone()
    };
    assert_eq!(uses(&copy_file)["path"], json!(plate_file));
    // copied out by itself to another folder, it still says where the plate is
    let out = root.join("out/deeper/Copy.vola");
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    cad_files::copy_to(&copy_file, &out).unwrap();
    assert_eq!(uses(&out)["path"], json!(plate_file));

    // the folder moved whole: everything found in its new place
    let moved = root.join("moved");
    std::fs::rename(&dir, &moved).unwrap();
    assert!(!dir.exists());
    let moved_plate = moved.join("parts").join("Plate.vola");
    let mut e = Engine::new(0);
    let frame = doc_of(&call(
        &mut e,
        "doc.open",
        json!({"path": moved.join("Frame.vola")}),
    ));
    let t = tree(&mut e, frame);
    let used = t["assembly"]["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == component.as_str())
        .unwrap_or_else(|| panic!("no component {component} in {t}"))
        .clone();
    assert_eq!(used["part"].get("missing"), None, "{used}");
    assert_eq!(
        Path::new(used["part"]["path"].as_str().unwrap()),
        moved_plate
    );
    assert_eq!(
        uses(&moved.join("derived/Copy.vola"))["path"],
        json!(moved_plate)
    );
    // and opens as it was saved: where its files are is no input to what
    // it built, so nothing is out of date for having moved
    let opened = call(
        &mut e,
        "doc.open",
        json!({"path": moved.join("derived/Copy.vola"), "rebuild_later": true}),
    );
    assert_eq!(opened.get("rebuild"), None, "{opened}");
    let copy = doc_of(&opened);
    let got = call(
        &mut e,
        "feature.get",
        json!({"doc": copy, "feature": "Import"}),
    );
    let file = got["call"]["options"]["file"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert_eq!(Path::new(&file), moved_plate, "{got}");
    let _ = std::fs::remove_dir_all(&root);
}
