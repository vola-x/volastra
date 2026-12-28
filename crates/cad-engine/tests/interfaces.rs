//! What a part may use of other parts' interfaces: nothing of a part that
//! already uses it, directly or through others.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// A part with a plane `offset` off `on`, offered to other parts.
fn offering(e: &mut Engine, doc: DocId, on: &str) -> String {
    let made = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": plane_off(on)}),
    );
    let plane = made["feature"].as_str().expect("a plane").to_owned();
    call(
        e,
        "interface.offer",
        json!({"doc": doc, "objects": [plane], "on": true}),
    );
    plane
}

fn plane_off(on: &str) -> Value {
    json!({"tool": "feature.plane", "version": 1,
           "inputs": {"refs": [{"object": on, "element": ""}]},
           "params": {"offset": 10.0}, "options": {"plane_method": "offset"}})
}

/// The first item the part saved at `file` offers, as `interface.use` takes it.
fn item(file: &Path, object: Option<&str>) -> Value {
    let read = cad_files::read_results(file, &|_| true).unwrap();
    let label = file.file_stem().unwrap().to_string_lossy();
    let mut item = json!({"source": {"path": file, "label": label},
                          "item": read.interface["items"][0]});
    if let Some(object) = object {
        item["object"] = json!(object);
    }
    item
}

fn save(e: &mut Engine, doc: DocId, file: &Path) {
    call(e, "doc.save", json!({"doc": doc, "path": file}));
}

/// `doc` with a copy of what the part at `file` offers: the copy's name.
fn using(e: &mut Engine, doc: DocId, file: &Path) -> String {
    let used = call(
        e,
        "interface.use",
        json!({"doc": doc, "items": [item(file, None)]}),
    );
    used["objects"][0].as_str().unwrap().to_owned()
}

fn uses(e: &mut Engine, doc: DocId) -> usize {
    let t = tree(e, doc);
    t["part"]["interface"]["uses"]
        .as_array()
        .map_or(0, Vec::len)
}

/// Hull offers a plane; Deck uses it and offers one built on it; Mast uses
/// Deck's and offers one built on that. All saved.
struct Boat {
    root: PathBuf,
    hull: PathBuf,
    deck: PathBuf,
    mast: PathBuf,
    /// Deck's copy of Hull's plane.
    copy: String,
}

fn boat(name: &str) -> Boat {
    let root = scratch(name);
    std::fs::create_dir_all(&root).unwrap();
    let at = |n: &str| root.join(n).with_extension("volapart");
    let (hull, deck, mast) = (at("Hull"), at("Deck"), at("Mast"));
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Hull");
    offering(&mut e, doc, "XY_Plane");
    save(&mut e, doc, &hull);
    let doc = part(&mut e, "Deck");
    let copy = using(&mut e, doc, &hull);
    offering(&mut e, doc, &copy);
    save(&mut e, doc, &deck);
    let doc = part(&mut e, "Mast");
    let deck_copy = using(&mut e, doc, &deck);
    offering(&mut e, doc, &deck_copy);
    save(&mut e, doc, &mast);
    Boat {
        root,
        hull,
        deck,
        mast,
        copy,
    }
}

fn open(e: &mut Engine, file: &Path) -> DocId {
    let v = call(e, "doc.open", json!({"path": file}));
    serde_json::from_value(v["id"].clone()).unwrap()
}

#[test]
fn a_part_uses_nothing_of_a_part_that_uses_it() {
    let b = boat("interface-loops");
    // nothing but Hull open: what the others use is read from their files
    let mut e = Engine::new(0);
    let hull = open(&mut e, &b.hull);
    let said = refused(
        &mut e,
        "interface.use",
        json!({"doc": hull, "items": [item(&b.deck, None)]}),
    );
    assert!(said.contains("while Deck uses this part."), "{said}");
    let said = refused(
        &mut e,
        "interface.use",
        json!({"doc": hull, "items": [item(&b.mast, None)]}),
    );
    assert!(
        said.contains("while Mast uses this part through Deck."),
        "{said}"
    );
    assert_eq!(uses(&mut e, hull), 0);
    // the way they already go is not in question: Mast may use Hull too, and
    // Deck's copy is updated
    let mast = open(&mut e, &b.mast);
    using(&mut e, mast, &b.hull);
    assert_eq!(uses(&mut e, mast), 2);
    let deck = open(&mut e, &b.deck);
    call(
        &mut e,
        "interface.use",
        json!({"doc": deck, "items": [item(&b.hull, Some(&b.copy))]}),
    );
    let _ = std::fs::remove_dir_all(&b.root);
}

#[test]
fn what_is_open_counts_before_what_was_saved() {
    let b = boat("interface-loops-open");
    let mut e = Engine::new(0);
    let hull = open(&mut e, &b.hull);
    let ask = |parts: Value| json!({"doc": hull, "items": [item(&b.deck, None)], "parts": parts});
    // Deck open in another engine, its link broken and not saved
    let free = json!([{"part": {"path": b.deck, "label": "Deck"}}]);
    call(&mut e, "interface.use", ask(free));
    call(&mut e, "doc.undo", json!({"doc": hull}));
    assert_eq!(uses(&mut e, hull), 0);
    // and the other way: a file that says nothing, its part using Hull since
    let keel = b.root.join("Keel.volapart");
    let doc = part(&mut e, "Keel");
    offering(&mut e, doc, "XY_Plane");
    save(&mut e, doc, &keel);
    let parts = json!([{"part": {"path": keel, "label": "Keel"},
                        "from": [{"path": b.hull, "label": "Hull"}]}]);
    let said = refused(
        &mut e,
        "interface.use",
        json!({"doc": hull, "items": [item(&keel, None)], "parts": parts}),
    );
    assert!(said.contains("while Keel uses this part."), "{said}");
    // open in this engine: as it is now, not as its file has it
    using(&mut e, doc, &b.hull);
    let said = refused(
        &mut e,
        "interface.use",
        json!({"doc": hull, "items": [item(&keel, None)]}),
    );
    assert!(said.contains("while Keel uses this part."), "{said}");
    let _ = std::fs::remove_dir_all(&b.root);
}

/// A loop already in the files (an Undo, two people's work brought together):
/// both open as they were saved, neither copy is updated, and a link broken in
/// one frees the other.
#[test]
fn a_loop_in_saved_files_opens_and_is_updated_once_a_link_is_broken() {
    let b = boat("interface-loops-kept");
    let mut e = Engine::new(0);
    let hull = open(&mut e, &b.hull);
    let free = json!([{"part": {"path": b.deck, "label": "Deck"}}]);
    let made = call(
        &mut e,
        "interface.use",
        json!({"doc": hull, "items": [item(&b.deck, None)], "parts": free}),
    );
    let hulls = made["objects"][0].as_str().unwrap().to_owned();
    save(&mut e, hull, &b.hull);
    drop(e);

    let mut e = Engine::new(0);
    let hull = open(&mut e, &b.hull);
    let deck = open(&mut e, &b.deck);
    assert_eq!((uses(&mut e, hull), uses(&mut e, deck)), (1, 1));
    for (doc, from, copy, other) in [
        (hull, &b.deck, &hulls, "Deck"),
        (deck, &b.hull, &b.copy, "Hull"),
    ] {
        let said = refused(
            &mut e,
            "interface.use",
            json!({"doc": doc, "items": [item(from, Some(copy))]}),
        );
        assert!(
            said.contains(&format!("this part and {other} use each other.")),
            "{said}"
        );
    }
    call(
        &mut e,
        "interface.break",
        json!({"doc": hull, "objects": [hulls]}),
    );
    call(
        &mut e,
        "interface.use",
        json!({"doc": deck, "items": [item(&b.hull, Some(&b.copy))]}),
    );
    let _ = std::fs::remove_dir_all(&b.root);
}
