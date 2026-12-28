//! The files: `part.export` through the
//! protocol as the app drives it, with names, titles and looks of every awkward
//! kind: what file each body of a part is written to, the STL's header, the
//! 3MF's escaping of names and of the part's title, the looks that share a
//! material or are given twice, what is written over only when asked, what
//! cannot be written and says why, a part edited and undone exporting the
//! bytes it exported before. The texts it must come to are Python's
//! (`cases/python.json`); the functions that write them are held to it byte for
//! byte by `mesh_python.rs`.

#[path = "../../cad-engine/tests/common/mod.rs"]
mod common;
mod python;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::*;
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};

/// A part of boxes in a row, each a body of its own: the part, and each body's
/// feature (the name `object.set_label` and `bodies` take) and label.
fn boxes(e: &mut Engine, title: &str, n: usize) -> (DocId, Vec<(String, String)>) {
    let doc = part(e, title);
    for k in 0..n {
        boss(e, doc, 14.0 * k as f64, 0.0, 10.0, 6.0 + k as f64, 4.0);
    }
    let named = tree(e, doc)["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["name"].as_str().unwrap().to_owned(),
                b["label"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    (doc, named)
}

fn relabel(e: &mut Engine, doc: DocId, name: &str, label: &str) {
    call(
        e,
        "object.set_label",
        json!({"doc": doc, "object": name, "label": label}),
    );
}

fn export(e: &mut Engine, doc: DocId, path: &Path, format: &str, extra: Value) -> Value {
    let mut p = json!({"doc": doc, "path": path, "format": format});
    for (k, v) in extra.as_object().unwrap() {
        p[k] = v.clone();
    }
    call(e, "part.export", p)
}

fn files_of(r: &Value) -> Vec<String> {
    r["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap().to_owned())
        .collect()
}

/// A 3MF's model text.
fn model_of(path: &Path) -> String {
    let mut z = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut model = String::new();
    z.by_name("3D/3dmodel.model")
        .unwrap()
        .read_to_string(&mut model)
        .unwrap();
    model
}

/// A binary STL's header, as text.
fn header_of(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap()[..80].to_vec()
}

/// The 80 bytes an STL starts with: the product's name and the title,
/// eighty characters at most, each one past ASCII a `?`, then spaces.
fn header(title: &str) -> Vec<u8> {
    let mut h: Vec<u8> = format!("{} {title}", cad_brand::APP)
        .chars()
        .take(80)
        .map(|c| if c.is_ascii() { c as u8 } else { b'?' })
        .collect();
    h.resize(80, b' ');
    h
}

/// The bodies of a part, one to a file, are named after their
/// labels: `<stem> - <label><ext>`, a letter, digit, space, dot or
/// hyphen kept and any other character `_`, two names alike numbered on. The
/// recorded sets of labels are Python's own results: combining marks and
/// enclosed letters made `_` as Python's `\w` makes them,
/// names alike but for case numbered on as the disk folds them; the ones with blank labels (a body cannot be named so)
/// or a name too long for the disk are left out.
#[test]
fn bodies_written_one_to_a_file_are_named_after_their_labels() {
    let python = python::python();
    let dir = scratch("export-names");
    let mut checked = 0;
    for c in python
        .file_names
        .iter()
        .filter(|c| c.path == "/tmp/out/model.stl")
    {
        let odd = |l: &String| l.trim().is_empty() || l.chars().count() > 100;
        if c.labels.iter().any(odd) || c.labels.len() < 2 {
            continue;
        }
        let mut e = Engine::default();
        let (doc, named) = boxes(&mut e, "Names", c.labels.len());
        for ((name, _), label) in named.iter().zip(&c.labels) {
            relabel(&mut e, doc, name, label);
        }
        let sub = dir.join(format!("case{checked}"));
        let path = sub.join("model.stl");
        let r = export(&mut e, doc, &path, "stl", json!({"per_body": true}));
        let want: Vec<String> = c
            .outs
            .iter()
            .map(|o| o.replace("/tmp/out/model", &format!("{}/model", sub.display())))
            .collect();
        assert_eq!(files_of(&r), want, "labels {:?}", c.labels);
        for (f, label) in files_of(&r).iter().zip(&c.labels) {
            assert_eq!(
                header_of(Path::new(f)),
                header(&format!("Names {label}")),
                "{f}"
            );
        }
        checked += 1;
    }
    assert!(checked >= 4, "{checked} sets of labels");
    let _ = std::fs::remove_dir_all(dir);
}

/// A part's title and the labels of its bodies reach a 3MF as Python's
/// `escape` and `quoteattr` write them: `&`, `<`, `>`, both quotes, tabs and
/// line ends, controls, emoji, right-to-left text, five thousand characters.
/// (A control character, which is not XML, is left out.) And an STL's header carries
/// the title cut at eighty characters.
#[test]
fn a_parts_title_and_its_bodies_labels_reach_the_3mf_as_python_escapes_them() {
    let python = python::python();
    assert!(python.escapes.len() >= 30);
    let dir = scratch("export-escapes");
    let mut e = Engine::default();
    let mut checked = 0;
    for (k, (text, escaped, quoted)) in python.escapes.iter().enumerate() {
        // the document's name is trimmed and may not be blank, as a body's label may not
        if text.trim() != text || text.is_empty() {
            continue;
        }
        let (doc, named) = boxes(&mut e, "Placeholder", 2);
        call(&mut e, "doc.rename", json!({"doc": doc, "name": text}));
        relabel(&mut e, doc, &named[0].0, text);
        let path = dir.join(format!("case{k}.3mf"));
        export(&mut e, doc, &path, "3mf", json!({}));
        let model = model_of(&path);
        assert!(
            model.contains(&format!("<metadata name=\"Title\">{escaped}</metadata>")),
            "the title {text:?}: {}",
            &model[..model.len().min(300)]
        );
        assert!(
            model.contains(&format!(
                "<object id=\"1\" type=\"model\" name={quoted}><mesh>"
            )),
            "the label {text:?} as {quoted}: {}",
            &model[..model.len().min(600)]
        );
        // an STL of the same part: the header is the title, cut
        let stl = dir.join(format!("case{k}.stl"));
        export(&mut e, doc, &stl, "stl", json!({}));
        assert_eq!(header_of(&stl), header(text), "{text:?}");
        checked += 1;
        call(&mut e, "doc.close", json!({"doc": doc}));
    }
    assert!(checked >= 28, "{checked}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Looks: a body is given a colour and a material's name by the last look
/// that names it; two bodies of one material share its entry (the first
/// colour given); a look with no name takes the body's label; a body with no
/// look has no colour and no `pid`; a look for a body not in the part is
/// ignored; colours are upper-case hex of two digits, zero to 255.
#[test]
fn looks_given_twice_shared_or_missing_are_written_once_each() {
    let dir = scratch("export-looks");
    let mut e = Engine::default();
    let (doc, named) = boxes(&mut e, "Looks", 5);
    let n = |k: usize| named[k].0.clone();
    let looks = json!([
        {"body": n(0), "name": "Steel", "color": [1, 2, 3]},
        {"body": n(1), "name": "Steel", "color": [250, 251, 252]},
        // given twice: the last stands
        {"body": n(2), "name": "Old", "color": [9, 9, 9]},
        {"body": n(2), "name": "Brass", "color": [255, 0, 15]},
        // no name: the label
        {"body": n(3), "name": "", "color": [0, 0, 0]},
        // a body that is not there
        {"body": "NotABody", "name": "Ghost", "color": [7, 7, 7]},
    ]);
    let path = dir.join("looks.3mf");
    export(&mut e, doc, &path, "3mf", json!({"looks": looks}));
    let model = model_of(&path);
    let label3 = named[3].1.clone();
    let bases: Vec<&str> = model.lines().filter(|l| l.starts_with("<base ")).collect();
    assert_eq!(
        bases,
        [
            "<base name=\"Steel\" displaycolor=\"#010203FF\"/>",
            "<base name=\"Brass\" displaycolor=\"#FF000FFF\"/>",
            &format!("<base name=\"{label3}\" displaycolor=\"#000000FF\"/>"),
        ],
        "one entry a material, the first colour it was given"
    );
    let object = |k: usize| {
        model
            .lines()
            .find(|l| l.starts_with(&format!("<object id=\"{}\"", k + 1)))
            .unwrap()
            .to_owned()
    };
    assert!(
        object(0).contains("pid=\"6\" pindex=\"0\""),
        "{}",
        object(0)
    );
    assert!(
        object(1).contains("pid=\"6\" pindex=\"0\""),
        "shares Steel: {}",
        object(1)
    );
    assert!(
        object(2).contains("pid=\"6\" pindex=\"1\""),
        "{}",
        object(2)
    );
    assert!(
        object(3).contains("pid=\"6\" pindex=\"2\""),
        "{}",
        object(3)
    );
    assert!(
        !object(4).contains("pid="),
        "no look, no colour: {}",
        object(4)
    );
    assert!(
        model.contains("<basematerials id=\"6\">"),
        "the base materials' id is one past the objects'"
    );
    assert!(!model.contains("Ghost") && !model.contains("Old"));
    // no look at all: no basematerials
    let plain = dir.join("plain.3mf");
    export(&mut e, doc, &plain, "3mf", json!({}));
    assert!(!model_of(&plain).contains("basematerials"));
    let _ = std::fs::remove_dir_all(dir);
}

/// A part of forty bodies: one STL of every body (84 bytes and 50 a triangle),
/// forty STLs a body, a 3MF of forty objects; the triangles the answer
/// counts are the triangles written, and the files in the order of the part.
#[test]
fn forty_bodies_export_whole_and_one_to_a_file_with_the_triangles_they_count() {
    let dir = scratch("export-forty");
    let mut e = Engine::default();
    let (doc, named) = boxes(&mut e, "Forty", 40);
    let whole = export(&mut e, doc, &dir.join("all.stl"), "stl", json!({}));
    let bytes = std::fs::read(dir.join("all.stl")).unwrap();
    assert_eq!(whole["triangles"], 40 * 12);
    assert_eq!(bytes.len(), 84 + 50 * 480);
    assert_eq!(u32::from_le_bytes(bytes[80..84].try_into().unwrap()), 480);
    let each = export(
        &mut e,
        doc,
        &dir.join("each.stl"),
        "stl",
        json!({"per_body": true}),
    );
    let files = files_of(&each);
    assert_eq!(files.len(), 40);
    let mut sizes = 0;
    for (f, (_, label)) in files.iter().zip(&named) {
        assert!(f.ends_with(&format!("each - {label}.stl")), "{f}");
        sizes += std::fs::metadata(f).unwrap().len() as usize - 84;
    }
    assert_eq!(sizes, 50 * 480, "the same triangles, in forty files");
    let mf = export(&mut e, doc, &dir.join("all.3mf"), "3mf", json!({}));
    assert_eq!(mf["bodies"], 40);
    let model = model_of(&dir.join("all.3mf"));
    assert_eq!(model.matches("<object id=").count(), 40);
    assert_eq!(model.matches("<triangle ").count(), 480);
    // the bodies asked for come in the part's order, whichever the request's
    let some = export(
        &mut e,
        doc,
        &dir.join("some.stl"),
        "stl",
        json!({"per_body": true, "bodies": [named[7].0, named[2].0, named[2].0]}),
    );
    let names = files_of(&some);
    assert_eq!(names.len(), 2);
    assert!(
        names[0].ends_with(&format!("some - {}.stl", named[2].1)),
        "{names:?}"
    );
    assert!(
        names[1].ends_with(&format!("some - {}.stl", named[7].1)),
        "{names:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// What the disk refuses is said, in the app's words, and the files already
/// there are as they were: the folder of the file a file, a name too long for the
/// disk, a folder where a file goes.
#[test]
fn what_the_disk_refuses_is_said_and_what_is_there_is_left_as_it_was() {
    let dir = scratch("export-disk");
    let mut e = Engine::default();
    let (doc, named) = boxes(&mut e, "Disk", 3);
    // the file's folder is a file
    let blocker = dir.join("blocker");
    std::fs::write(&blocker, b"mine").unwrap();
    let why = refused(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": blocker.join("x.stl"), "format": "stl"}),
    );
    assert!(why.contains("could not be written"), "{why}");
    assert_eq!(std::fs::read(&blocker).unwrap(), b"mine");
    // a folder where the file would go, written over only when asked
    let folder = dir.join("taken.stl");
    std::fs::create_dir_all(&folder).unwrap();
    let r = call(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": folder, "format": "stl"}),
    );
    assert_eq!(r["exists"], json!([folder]), "a folder is something there");
    let why = refused(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": folder, "format": "stl", "replace": true}),
    );
    assert!(why.contains("could not be written"), "{why}");
    assert!(folder.is_dir());
    // a name too long for the disk
    let long = dir.join(format!("{}.stl", "x".repeat(300)));
    let why = refused(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": long, "format": "stl"}),
    );
    assert!(why.contains("could not be written"), "{why}");
    // the second body's file is a folder: the export fails in words
    let second = dir.join(format!("each - {}.stl", named[1].1));
    std::fs::create_dir_all(&second).unwrap();
    let why = refused(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": dir.join("each.stl"), "format": "stl", "per_body": true, "replace": true}),
    );
    assert!(why.contains("could not be written"), "{why}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Several files written for one export are written whole or not at all: when the
/// second cannot be written the first is not left on the disk, a half set the user
/// did not ask for.
#[test]
fn a_failed_export_of_several_files_leaves_none_of_them() {
    let dir = scratch("export-half");
    let mut e = Engine::default();
    let (doc, named) = boxes(&mut e, "Half", 3);
    std::fs::create_dir_all(dir.join(format!("each - {}.stl", named[1].1))).unwrap();
    let why = refused(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": dir.join("each.stl"), "format": "stl", "per_body": true, "replace": true}),
    );
    assert!(why.contains("could not be written"), "{why}");
    let first = dir.join(format!("each - {}.stl", named[0].1));
    assert!(
        !first.exists(),
        "the first body's file stays after the second failed"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Bodies whose labels differ only by case are files that differ: one file a
/// body on the disk, whether it folds case or not (it does on APFS, the Mac's).
#[test]
fn per_body_files_that_differ_only_by_case_are_different_files_on_disk() {
    let dir = scratch("export-case");
    let mut e = Engine::default();
    let (doc, named) = boxes(&mut e, "Case", 3);
    for ((name, _), label) in named.iter().zip(["Brkt", "brkt", "BRKT"]) {
        relabel(&mut e, doc, name, label);
    }
    let r = export(
        &mut e,
        doc,
        &dir.join("m.stl"),
        "stl",
        json!({"per_body": true}),
    );
    let listed = files_of(&r).len();
    let on_disk = std::fs::read_dir(&dir).unwrap().count();
    assert_eq!(
        (listed, on_disk),
        (3, 3),
        "three files named, {on_disk} on the disk"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A tolerance OCCT will not mesh at (under 1e-7) fails the export in words, with
/// the engine's words for it, and writes no file; one it takes writes the
/// least mesh a box has.
#[test]
fn a_tolerance_the_mesher_refuses_fails_the_export_in_words_and_writes_nothing() {
    let dir = scratch("export-tolerance");
    let mut e = Engine::default();
    let (doc, _) = boxes(&mut e, "Tol", 2);
    let path = dir.join("x.stl");
    let err = e
        .handle(
            "part.export",
            json!({"doc": doc, "path": path, "format": "stl", "tolerance": 1e-9}),
        )
        .expect_err("refused");
    assert_eq!(err.message, "The file could not be written.");
    let raw = err.data.as_ref().unwrap()["raw"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(raw.contains("invalid parameter value"), "{raw}");
    assert!(!path.exists());
    for tolerance in [1e-7, 1e-6, 1e9, 1e300] {
        let r = export(
            &mut e,
            doc,
            &path,
            "stl",
            json!({"tolerance": tolerance, "replace": true}),
        );
        assert_eq!(r["triangles"], 24, "{tolerance}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// An export is the part as it is: after an edit it is another file, after
/// the undo of the edit the first file again, byte for byte, STL and 3MF, and after
/// the redo the second; one thread or sixteen.
#[test]
fn an_export_follows_the_part_through_an_edit_an_undo_and_a_redo_byte_for_byte() {
    let dir = scratch("export-follow");
    for threads in [1usize, 16] {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        pool.install(|| {
            let mut e = Engine::default();
            let doc = part(&mut e, "Follow");
            let second = rectangle(&mut e, doc, 0.0, 0.0, 10.0, 6.0);
            call(
                &mut e,
                "feature.create",
                json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": second}]}, "params": {"distance": 4.0}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
            );
            fillet(&mut e, doc, 10.0, 0.0, 1.5);
            let take = |e: &mut Engine, tag: &str| {
                let stl = dir.join(format!("{tag}-{threads}.stl"));
                let mf = dir.join(format!("{tag}-{threads}.3mf"));
                export(e, doc, &stl, "stl", json!({"tolerance": 0.01}));
                export(e, doc, &mf, "3mf", json!({"tolerance": 0.01}));
                (std::fs::read(stl).unwrap(), model_of(&mf))
            };
            let first = take(&mut e, "first");
            call(&mut e, "doc.transaction_begin", json!({"doc": doc, "name": "Resize"}));
            resize(&mut e, doc, &second, 0.0, 0.0, 14.0, 6.0);
            call(&mut e, "doc.transaction_commit", json!({"doc": doc}));
            let edited = take(&mut e, "edited");
            assert_ne!(edited.0, first.0, "{threads}: the edit changed the file");
            assert_ne!(edited.1, first.1);
            call(&mut e, "doc.undo", json!({"doc": doc}));
            let undone = take(&mut e, "undone");
            assert_eq!(undone, first, "{threads}: the undo gives the first file back");
            call(&mut e, "doc.redo", json!({"doc": doc}));
            let redone = take(&mut e, "redone");
            assert_eq!(redone, edited, "{threads}: the redo gives the second");
        });
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// A path as a user types it: with `.` and `..` worked out as Python's
/// `os.path.abspath` works them out, a doubled slash collapsed, folders made as
/// needed; the answer names the file by its path so.
#[test]
fn a_path_with_dots_and_doubled_slashes_is_worked_out_and_its_folders_made() {
    let dir = scratch("export-path");
    let mut e = Engine::default();
    let (doc, _) = boxes(&mut e, "Path", 1);
    let typed: PathBuf = format!("{}/a/b/../c//./d/../model.stl", dir.display()).into();
    let r = export(&mut e, doc, &typed, "stl", json!({}));
    let want = dir.join("a/c/model.stl");
    assert_eq!(files_of(&r), [want.display().to_string()]);
    assert!(
        want.is_file() && !dir.join("a/b").exists(),
        "b is not made: it is stepped over"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The part exported is the part at the rollback bar: a body made after the bar
/// is not written, one the bar is on is, and the bar put back writes them all.
#[test]
fn an_export_writes_the_bodies_at_the_rollback_bar() {
    let dir = scratch("export-bar");
    let mut e = Engine::default();
    let (doc, named) = boxes(&mut e, "Bar", 4);
    let triangles = |e: &mut Engine, tag: &str| {
        let r = export(e, doc, &dir.join(format!("{tag}.stl")), "stl", json!({}));
        (
            r["bodies"].as_u64().unwrap(),
            r["triangles"].as_u64().unwrap(),
        )
    };
    assert_eq!(triangles(&mut e, "all"), (4, 48));
    for (k, want) in [
        (1usize, (2u64, 24u64)),
        (0, (1, 12)),
        (3, (4, 48)),
        (2, (3, 36)),
    ] {
        call(
            &mut e,
            "feature.set_tip",
            json!({"doc": doc, "feature": named[k].0}),
        );
        assert_eq!(
            triangles(&mut e, &format!("tip{k}")),
            want,
            "the bar on body {k}"
        );
    }
    // asking for a body the bar has left behind: it is no longer in the part
    let why = refused(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": dir.join("gone.stl"), "format": "stl", "bodies": [named[3].0]}),
    );
    assert_eq!(why, "A body to export is no longer in the part");
    let _ = std::fs::remove_dir_all(dir);
}
