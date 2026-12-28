//! A `.vola` damaged where the zip cannot tell: every part of it written
//! wrong again with its checksums made right, so the damage reaches the
//! engine's own reading. Each is refused by name or, where a reader may
//! mend it, opened whole; none opens half, leaves a document or a
//! journal behind, or stops the engine.

mod common;

use cad_engine::Engine;
use cad_files::{CadFile, Json};
use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// A saved part of three bodies and a fillet, read back as a file.
fn good(dir: &Path) -> (CadFile, Vec<(u64, String)>) {
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Brackets");
    boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    boss(&mut e, doc, 30.0, 0.0, 10.0, 10.0, 8.0);
    fillet(&mut e, doc, 20.0, 0.0, 2.0);
    let path = dir.join("Good.vola");
    call(
        &mut e,
        "doc.save",
        json!({"doc": doc, "path": path, "data": {"view": {"a": 1}}}),
    );
    (cad_files::read(&path).unwrap(), volumes(&e, doc))
}

fn index(f: &CadFile) -> Vec<Value> {
    f.features
        .as_ref()
        .unwrap()
        .1
        .value()
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

fn with_index(f: &mut CadFile, v: Vec<Value>) {
    f.features.as_mut().unwrap().1 = Json::of(&v);
}

fn with_document(f: &mut CadFile, edit: impl Fn(&mut Value)) {
    let mut v = f.document.value().unwrap();
    edit(&mut v);
    f.document = Json::of(&v);
}

/// What opening `f` (written with checksums that are right) does.
fn opened(dir: &Path, name: &str, f: &CadFile) -> (Engine, Result<cad_core::ids::DocId, String>) {
    let path = dir.join(format!("{name}.vola"));
    cad_files::write(&path, f).unwrap();
    let mut e = Engine::new(0);
    let result = e
        .handle("doc.open", json!({"path": path}))
        .map(|(v, _)| serde_json::from_value(v["id"].clone()).unwrap())
        .map_err(|err| err.message);
    (e, result)
}

/// Each of these written wrong is refused saying what, with nothing left
/// open; the engine opens the good file next.
#[test]
fn a_file_damaged_where_the_zip_cannot_tell_is_refused_by_name_and_opens_nothing() {
    let dir = scratch("semantic");
    let (good_file, _) = good(&dir);
    type Damage = Box<dyn Fn(&mut CadFile)>;
    let cases: Vec<(&str, Damage, &str)> = vec![
        (
            "the part is not JSON",
            Box::new(|f| f.document = Json(b"{\"label\": ".to_vec())),
            "its part is damaged",
        ),
        (
            "the part is a list",
            Box::new(|f| f.document = Json(b"[1, 2]".to_vec())),
            "its part is damaged",
        ),
        (
            "the part is empty",
            Box::new(|f| f.document = Json(b"{}".to_vec())),
            "it does not contain a part",
        ),
        (
            "the part has no model",
            Box::new(|f| f.document = Json::of(&json!({"label": "x"}))),
            "it does not contain a part",
        ),
        (
            "the timeline names an object it lacks",
            Box::new(|f| with_document(f, |v| v["model"]["order"] = json!([1, 2, 99]))),
            "which does not exist",
        ),
        (
            "an object filed under another's id",
            Box::new(|f| with_document(f, |v| v["model"]["objects"]["2"]["id"] = json!(5))),
            "filed under",
        ),
        (
            "two objects of one name",
            Box::new(|f| {
                with_document(f, |v| {
                    let name = v["model"]["objects"]["1"]["name"].clone();
                    v["model"]["objects"]["2"]["name"] = name;
                })
            }),
            "two objects are named",
        ),
        (
            "a bar under what is not in the timeline",
            Box::new(|f| with_document(f, |v| v["model"]["tip"] = json!(88))),
            "bar",
        ),
        (
            "a kind of feature there is not",
            Box::new(|f| {
                with_document(f, |v| {
                    v["model"]["objects"]["1"]["data"]["kind"] = json!("teapot")
                })
            }),
            "teapot",
        ),
        (
            "the index is not JSON",
            Box::new(|f| f.features.as_mut().unwrap().1 = Json(b"[{".to_vec())),
            "its index is damaged",
        ),
        (
            "the shapes are not shapes",
            Box::new(|f| f.features.as_mut().unwrap().0 = vec![7; 200]),
            "its shapes are damaged",
        ),
        (
            "the shapes are nothing",
            Box::new(|f| f.features.as_mut().unwrap().0 = vec![]),
            "its shapes are damaged",
        ),
        (
            "an entry names a shape that is not there",
            Box::new(|f| {
                let mut v = index(f);
                let k = v
                    .iter()
                    .position(|e| e["child"].as_u64().is_some_and(|c| c != u32::MAX as u64))
                    .unwrap();
                v[k]["child"] = json!(9999);
                with_index(f, v);
            }),
            "a shape is missing",
        ),
        (
            "a fingerprint that is no number",
            Box::new(|f| {
                let mut v = index(f);
                v[0]["fingerprint"] = json!("zzzz");
                with_index(f, v);
            }),
            "its index is damaged",
        ),
        (
            "a fingerprint of too many digits",
            Box::new(|f| {
                let mut v = index(f);
                v[0]["fingerprint"] = json!("f".repeat(40));
                with_index(f, v);
            }),
            "its index is damaged",
        ),
        (
            "a role there is not",
            Box::new(|f| {
                let mut v = index(f);
                let k = v.iter().position(|e| e["role"] == "body").unwrap();
                v[k]["role"] = json!("sphere");
                with_index(f, v);
            }),
            "its index is damaged",
        ),
        (
            "an entry for an object the part lacks",
            Box::new(|f| {
                let mut v = index(f);
                v[0]["object"] = json!(4000);
                with_index(f, v);
            }),
            "an object that is missing",
        ),
        (
            "a body has no feature",
            Box::new(|f| {
                let mut v = index(f);
                let k = v.iter().position(|e| e["role"] == "body").unwrap();
                v[k].as_object_mut().unwrap().remove("changed_by");
                with_index(f, v);
            }),
            "a body has no feature",
        ),
        (
            "ids that do not fit their shape",
            Box::new(|f| {
                let mut v = index(f);
                let k = v.iter().position(|e| e["role"] == "body").unwrap();
                v[k]["ids"]["faces"].as_array_mut().unwrap().pop();
                with_index(f, v);
            }),
            "its ids do not match",
        ),
        (
            "an entry that borrows from one that has no ids",
            Box::new(|f| {
                let mut v = index(f);
                let k = v.iter().position(|e| e["role"] == "body").unwrap();
                v[k]["ids"] = Value::Null;
                v[k]["same_as"] = json!(k);
                with_index(f, v);
            }),
            "its index is damaged",
        ),
    ];
    for (what, damage, says) in cases {
        let mut f = good_file.clone();
        damage(&mut f);
        let (mut e, result) = opened(&dir, "damaged", &f);
        let why = result.expect_err(what);
        assert!(why.contains(says), "{what}: {why}");
        assert!(
            why.starts_with("damaged.vola could not be read"),
            "{what}: {why}"
        );
        assert_eq!(
            call(&mut e, "doc.list", json!({})),
            json!([]),
            "{what}: nothing half open"
        );
        // the engine goes on: the good file opens
        let path = dir.join("Good2.vola");
        cad_files::write(&path, &good_file).unwrap();
        let again = call(&mut e, "doc.open", json!({"path": path}));
        assert_eq!(again["label"], "Good2");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// A cached result that does not belong to the document it is in (the
/// document edited, as by another program; a cache from another version)
/// is never shown: opened, the part is what its document says.
#[test]
fn a_cached_result_that_is_not_the_documents_is_built_again_not_shown() {
    let dir = scratch("stale");
    let (good_file, want) = good(&dir);
    // the first extrude made 8 mm deeper in the document, its cache as was
    let mut f = good_file.clone();
    with_document(&mut f, |v| {
        let objects = v["model"]["objects"].as_object_mut().unwrap();
        let k = objects
            .iter()
            .find(|(_, o)| o["data"]["kind"] == "extrude")
            .map(|(k, _)| k.clone())
            .unwrap();
        objects.get_mut(&k).unwrap()["data"]["end"]["length"] = json!(8.0);
    });
    let (mut e, result) = opened(&dir, "stale", &f);
    let doc = result.unwrap();
    let got = volumes(&e, doc);
    assert_ne!(got, want, "not the cached shape of the 5 mm deep one");
    // 20 x 10 x 8 less the corner the fillet of 2 takes off
    let first: f64 = got
        .iter()
        .map(|(_, v)| v.parse::<f64>().unwrap())
        .find(|v| *v > 1000.0)
        .expect("the first body");
    let wanted = 1600.0 - (1.0 - std::f64::consts::FRAC_PI_4) * 4.0 * 8.0;
    assert!((first - wanted).abs() < 1e-6, "{first} against {wanted}");
    for f in tree(&mut e, doc)["part"]["features"].as_array().unwrap() {
        assert_eq!(f["status"]["state"], "ok");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// A file with no cached results at all (bodies only, as an option writes
/// it), one with the cache of another version, and one with a cache
/// entry for each: opened, built, the same part.
#[test]
fn a_file_without_its_cache_opens_and_builds_the_same_part() {
    let dir = scratch("nocache");
    let (mut f, want) = good(&dir);
    f.features = None;
    let (mut e, result) = opened(&dir, "nocache", &f);
    let doc = result.unwrap();
    assert_eq!(volumes(&e, doc), want);
    // the results the file keeps for each body, garbage: not read here
    let (mut g, want) = good(&dir);
    for r in &mut g.results {
        r.shape = vec![0xAB; 64];
    }
    let (e2, result) = opened(&dir, "garbage-bodies", &g);
    assert_eq!(volumes(&e2, result.unwrap()), want);
    // a part and a drawing both can say what they are: the manifest's
    // kind is not the engine's to refuse here
    let _ = (&mut e, e2);
    let _ = std::fs::remove_dir_all(dir);
}

/// A file cut anywhere, or the bytes of another kind of file, is refused
/// by the engine's open in the library's words, naming the file.
#[test]
fn a_file_cut_short_or_not_one_is_refused_by_the_engine_naming_the_file() {
    let dir = scratch("library");
    let (good_file, _) = good(&dir);
    let bytes = cad_files::to_bytes(&good_file).unwrap();
    let mut e = Engine::new(0);
    let try_open = |e: &mut Engine, name: &str, bytes: &[u8]| -> String {
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        refused(e, "doc.open", json!({"path": p}))
    };
    // a file of plain text opens as a script, whatever it is named, so a cut keeps at least the zip's first four bytes
    for cut in [4, 50, bytes.len() / 3, bytes.len() / 2, bytes.len() - 1] {
        let why = try_open(&mut e, "cut.vola", &bytes[..cut]);
        assert!(
            why.starts_with("cut.vola could not be read"),
            "{cut}: {why}"
        );
    }
    for junk in [
        &b"\x00\x01not a zip"[..],
        b"PK\x03\x04 and nothing else",
        &[0u8; 1000],
    ] {
        let why = try_open(&mut e, "junk.vola", junk);
        assert!(
            why.contains("could not be read") && why.contains(&format!("{} file", cad_brand::APP)),
            "{why}"
        );
    }
    assert_eq!(call(&mut e, "doc.list", json!({})), json!([]));
    let _ = std::fs::remove_dir_all(dir);
}

/// The journal's name comes from the document's uid, and the uid comes from
/// the file: a uid with a path in it makes the engine write, and on close
/// delete, a `.journal` file outside the folder it keeps them in.
#[test]
fn a_uid_from_a_file_cannot_take_the_journal_out_of_its_folder() {
    let dir = scratch("uid");
    let (mut f, _) = good(&dir);
    f.meta.uid = "../../escaped".into();
    let journals = dir.join("journals");
    let options = journaled(&dir);
    let path = dir.join("Hostile.vola");
    cad_files::write(&path, &f).unwrap();
    let _ = std::fs::remove_file(dir.parent().unwrap().join("escaped.journal"));
    let mut e = Engine::with_options(0, options);
    let info = call(&mut e, "doc.open", json!({"path": path}));
    let doc: cad_core::ids::DocId = serde_json::from_value(info["id"].clone()).unwrap();
    call(
        &mut e,
        "object.set_label",
        json!({"doc": doc, "object": "Extrude", "label": "x"}),
    );
    let journal: PathBuf = journal_of(&e, doc, &dir);
    let outside = journal.canonicalize().unwrap();
    let inside = outside.starts_with(journals.canonicalize().unwrap());
    if !inside {
        let _ = std::fs::remove_file(&outside);
    }
    assert!(inside, "the journal is at {outside:?}");
    // two folders up from the journal folder is where "../../escaped" goes
    let escaped = dir.parent().unwrap().join("escaped.journal");
    let went = escaped.exists();
    let _ = std::fs::remove_file(&escaped);
    assert!(!went, "{escaped:?} was written");
    let _ = std::fs::remove_dir_all(dir);
}
