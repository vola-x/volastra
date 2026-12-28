//! A stop at every check of meshing (family 6, through the protocol):
//! `kernel.stop` reaches the request in flight as its cancel token, which OCCT
//! asks at each of its steps. Whatever the step, a `shape.tessellate` or a
//! `part.export` is answered `stopped` or is the whole answer, never a half-made
//! mesh, a file with some of its triangles, or a mesh kept for the next request
//! that is not the mesh of its key; and the next request, with a fresh token, is
//! the answer an engine never stopped gives.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_occt::Cancel;
use cad_protocol::envelope::ErrorCode;
use common::flows::*;
use common::*;
use serde_json::{Value, json};
use std::io::Read;

/// A box, a box with a corner rounded, and a third box: three bodies.
fn three_bodies(e: &mut Engine) -> DocId {
    // every mesh by all of its stages: none takes a face from the one before
    cad_occt::keep_faces(false);
    let doc = part(e, "Stops");
    boss(e, doc, 0.0, 0.0, 12.0, 8.0, 5.0);
    boss(e, doc, 20.0, 0.0, 12.0, 8.0, 5.0);
    assert_eq!(fillet(e, doc, 32.0, 8.0, 2.5)["recompute"]["ok"], true);
    boss(e, doc, 40.0, 0.0, 8.0, 8.0, 5.0);
    doc
}

fn bytes(att: &[(cad_protocol::envelope::AttachmentMeta, Vec<u8>)]) -> Vec<Vec<u8>> {
    att.iter().map(|a| a.1.clone()).collect()
}

fn tessellate(e: &mut Engine, doc: DocId, d: f64, have: Option<Value>) -> cad_engine::Answer {
    let mut p =
        json!({"doc": doc, "object": "Part", "linear_deflection": d, "angular_deflection": 5.7});
    if let Some(h) = have {
        p["have"] = h;
    }
    e.handle("shape.tessellate", p)
}

/// A stop at each of the checks of a `shape.tessellate` of three bodies, whole
/// and as pieces: stopped, or the whole answer; and then the same request with
/// a token that is not stopped is the answer, on the engine that was.
#[test]
fn a_stop_at_any_check_of_a_tessellate_is_stopped_or_the_whole_answer() {
    for have in [None, Some(json!([]))] {
        let d = 0.02;
        let mut base = Engine::new(0);
        let doc = three_bodies(&mut base);
        base.cancel = Cancel::new();
        let (want_json, want) = tessellate(&mut base, doc, d, have.clone()).unwrap();
        let checks = base.cancel.checks();
        assert!(checks > 20, "{checks} checks");
        let pieces = |v: &Value| v["pieces"].as_array().map(|p| p.len()).unwrap_or(0);
        let step = (checks / 30).max(1);
        let mut stopped = 0;
        for k in (1..=checks + 3).step_by(step as usize).chain([
            checks - 1,
            checks,
            checks + 1,
            checks + 3,
        ]) {
            let mut e = Engine::new(0);
            let doc = three_bodies(&mut e);
            e.cancel = Cancel::new();
            e.cancel.cancel_after(k.max(1));
            match tessellate(&mut e, doc, d, have.clone()) {
                Err(err) => {
                    assert_eq!(
                        err.code,
                        ErrorCode::Stopped,
                        "a stop at check {k} of {checks}: {err:?}"
                    );
                    assert_eq!(err.message, "stopped");
                    stopped += 1;
                }
                Ok((v, att)) => {
                    assert!(k > checks - 2, "check {k} of {checks} was not stopped");
                    assert_eq!(
                        bytes(&att),
                        bytes(&want),
                        "a stop at check {k} of {checks}: another mesh"
                    );
                    assert_eq!(pieces(&v), pieces(&want_json));
                }
            }
            // the stop spent, the same request: the answer an engine never stopped gives
            e.cancel = Cancel::new();
            let (v, att) = tessellate(&mut e, doc, d, have.clone()).unwrap();
            assert_eq!(bytes(&att), bytes(&want), "after a stop at check {k}");
            assert_eq!(v["bbox"], want_json["bbox"]);
            // and again: from what the engine kept
            let (_, again) = tessellate(&mut e, doc, d, have.clone()).unwrap();
            assert_eq!(
                bytes(&again),
                bytes(&want),
                "after a stop at check {k}, from the engine's store"
            );
        }
        assert!(stopped >= 10, "{stopped} stopped");
    }
}

/// A stop while one of three bodies is meshed does not take the others' meshes
/// with it: the next request has all three, the two that were made not made again
/// (they are kept) and the third made.
#[test]
fn a_stop_leaves_the_meshes_that_were_made_whole_and_the_next_request_the_rest() {
    let d = 0.02;
    let mut e = Engine::new(0);
    let doc = three_bodies(&mut e);
    let (_, want) = tessellate(&mut e, doc, d, Some(json!([]))).unwrap();
    // another tolerance, so that nothing is kept; stop the third quarter of the way in
    let mut counted = Engine::new(0);
    let cdoc = three_bodies(&mut counted);
    counted.cancel = Cancel::new();
    tessellate(&mut counted, cdoc, 0.03, Some(json!([]))).unwrap();
    let checks = counted.cancel.checks();
    let mut e2 = Engine::new(0);
    let doc2 = three_bodies(&mut e2);
    e2.cancel = Cancel::new();
    e2.cancel.cancel_after(checks * 3 / 4);
    let first = tessellate(&mut e2, doc2, 0.03, Some(json!([])));
    if let Err(err) = &first {
        assert_eq!(err.code, ErrorCode::Stopped);
    }
    e2.cancel = Cancel::new();
    let (v, att) = tessellate(&mut e2, doc2, 0.03, Some(json!([]))).unwrap();
    assert_eq!(v["pieces"].as_array().unwrap().len(), 3);
    assert!(att.iter().all(|a| !a.1.is_empty()), "every body's data");
    // and the tolerance the first engine used, on this one, is the same bytes
    let (_, same) = tessellate(&mut e2, doc2, d, Some(json!([]))).unwrap();
    assert_eq!(bytes(&same), bytes(&want));
}

fn read_model(path: &std::path::Path) -> String {
    let mut z = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut s = String::new();
    z.by_name("3D/3dmodel.model")
        .unwrap()
        .read_to_string(&mut s)
        .unwrap();
    s
}

/// A stop at each check of a `part.export`, STL and 3MF: stopped, with no file
/// and nothing left in the folder, or the file the export writes when it is not
/// stopped, to the byte.
#[test]
fn a_stop_at_any_check_of_an_export_writes_no_file_or_the_whole_file() {
    let dir = scratch("stop-export");
    for format in ["stl", "3mf"] {
        let params = |doc: DocId, path: &std::path::Path| json!({"doc": doc, "path": path, "format": format, "tolerance": 0.02});
        let mut base = Engine::new(0);
        let doc = three_bodies(&mut base);
        let want_path = dir.join(format!("want.{format}"));
        base.cancel = Cancel::new();
        base.handle("part.export", params(doc, &want_path)).unwrap();
        let checks = base.cancel.checks();
        assert!(checks > 20, "{format}: {checks} checks");
        let read = |p: &std::path::Path| {
            if format == "stl" {
                std::fs::read(p).unwrap()
            } else {
                read_model(p).into_bytes()
            }
        };
        let want = read(&want_path);
        let out = dir.join(format!("out-{format}"));
        let step = (checks / 25).max(1);
        let mut stopped = 0;
        for k in (1..=checks + 3).step_by(step as usize).chain([
            checks - 1,
            checks,
            checks + 1,
            checks + 3,
        ]) {
            let _ = std::fs::remove_dir_all(&out);
            let mut e = Engine::new(0);
            let doc = three_bodies(&mut e);
            let path = out.join(format!("x.{format}"));
            e.cancel = Cancel::new();
            e.cancel.cancel_after(k.max(1));
            match e.handle("part.export", params(doc, &path)) {
                Err(err) => {
                    assert_eq!(
                        err.code,
                        ErrorCode::Stopped,
                        "{format}: a stop at check {k} of {checks}: {err:?}"
                    );
                    assert!(!path.exists(), "{format}: a stop at check {k} left a file");
                    let left: Vec<_> = std::fs::read_dir(&out)
                        .map(|d| d.map(|f| f.unwrap().file_name()).collect())
                        .unwrap_or_default();
                    assert!(
                        left.is_empty(),
                        "{format}: a stop at check {k} left {left:?}"
                    );
                    stopped += 1;
                }
                Ok(_) => {
                    assert!(
                        k > checks - 2,
                        "{format}: check {k} of {checks} was not stopped"
                    );
                    assert_eq!(
                        read(&path),
                        want,
                        "{format}: a stop at check {k}: another file"
                    );
                }
            }
            // the next export, a token not stopped, is the file
            e.cancel = Cancel::new();
            let again = out.join(format!("again.{format}"));
            e.handle("part.export", params(doc, &again)).unwrap();
            assert_eq!(read(&again), want, "{format}: after a stop at check {k}");
        }
        assert!(stopped >= 8, "{format}: {stopped} stopped");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// A cut's preview of what it takes away: the cut's tool where it meets the
/// block, worked out for the build and meshed. A stop at any of its checks
/// is stopped (`strict`: in the protocol's words, code `Stopped`; else any error) or the
/// whole answer; and asked again with a token that is not stopped it is the
/// answer a clean engine gives (the half of the work a stop interrupted is not
/// kept for the next ask).
fn stop_a_cut(strict: bool) {
    // a cut of a length of its own at each try, so that nothing is kept from the last
    let build = |length: f64| {
        let mut e = Engine::new(0);
        let doc = part(&mut e, "Cut");
        boss(&mut e, doc, 0.0, 0.0, 40.0, 20.0, 30.0);
        let pocket = rectangle(&mut e, doc, 10.0, 5.0, 10.0, 8.0);
        begin(&mut e, doc, "Cut-Extrude");
        let f = create(
            &mut e,
            doc,
            json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": pocket}]}, "params": {"distance": length}, "options": {"end": "blind", "operation": "cut"}}),
        );
        (e, doc, f)
    };
    let ask = |e: &mut Engine, doc: DocId, f: &str| {
        e.handle(
            "shape.tessellate",
            json!({"doc": doc, "object": f, "part": "removed", "linear_deflection": 0.05, "angular_deflection": 5.7}),
        )
    };
    let (mut counted, doc, f) = build(12.0);
    counted.cancel = Cancel::new();
    ask(&mut counted, doc, &f).unwrap();
    let checks = counted.cancel.checks();
    assert!(checks > 20, "{checks} checks");
    let step = (checks / 40).max(1);
    let mut stopped = 0;
    for k in (1..=checks + 2)
        .step_by(step as usize)
        .chain([checks, checks + 2])
    {
        let length = 12.0 + 0.0001 * k as f64;
        let (mut clean, cdoc, cf) = build(length);
        let (_, want) = ask(&mut clean, cdoc, &cf).unwrap();
        let (mut e, doc, f) = build(length);
        e.cancel = Cancel::new();
        e.cancel.cancel_after(k.max(1));
        match ask(&mut e, doc, &f) {
            Err(err) => {
                if strict {
                    assert_eq!(
                        err.code,
                        ErrorCode::Stopped,
                        "a stop at check {k} of {checks}: {err:?}"
                    );
                }
                stopped += 1;
            }
            Ok((_, att)) => assert_eq!(
                bytes(&att),
                bytes(&want),
                "a stop at check {k} of {checks}: another mesh"
            ),
        }
        e.cancel = Cancel::new();
        let (_, att) = ask(&mut e, doc, &f).unwrap();
        assert_eq!(
            bytes(&att),
            bytes(&want),
            "asked again after a stop at check {k}"
        );
    }
    assert!(stopped >= 5, "{stopped} of {checks} checks stopped");
}

#[test]
fn a_stop_while_a_cut_works_out_what_it_takes_away_leaves_nothing_half_made() {
    stop_a_cut(false);
}

#[test]
fn a_stop_while_a_cut_works_out_what_it_takes_away_is_answered_stopped() {
    stop_a_cut(true);
}
