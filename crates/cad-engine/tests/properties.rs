//! The document model and its files through the protocol, over random
//! sequences of requests: boxes and fillets made, features changed, bound
//! to variables, deleted, moved, the bar rolled, labels and views changed,
//! sessions kept and aborted, undo and redo. After every request that is
//! refused the document is as it was; after any request the model checks
//! and its results are the objects it builds; every few requests the
//! document saved and opened in another engine is the same part, and its
//! journal recovered in a third is the same document, history and results;
//! and undone to the start it is empty, redone it is the end.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::*;
use proptest::prelude::*;
use serde_json::{Value, json};

#[derive(Clone, Debug)]
enum Op {
    Box { x: u8, w: u8, h: u8, depth: u8 },
    Fillet { edge: u8, r: u8 },
    Length { who: u8, len: u8 },
    Label { who: u8, text: u8 },
    Show { who: u8, visible: bool },
    Var { name: u8, value: u8 },
    Bind { who: u8, name: u8 },
    Rename { from: u8, to: u8 },
    DeleteVar { name: u8 },
    Delete { who: u8 },
    DeleteMany { a: u8, b: u8, ask: bool },
    Move { who: u8, after: Option<u8> },
    Tip { who: Option<u8> },
    Undo,
    Redo,
    Session { ops: Vec<Op>, keep: bool },
    Check,
}

fn simple() -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => (0u8..8, 2u8..9, 2u8..9, 1u8..7).prop_map(|(x, w, h, depth)| Op::Box { x, w, h, depth }),
        3 => (any::<u8>(), 0u8..4).prop_map(|(edge, r)| Op::Fillet { edge, r }),
        3 => (any::<u8>(), 1u8..9).prop_map(|(who, len)| Op::Length { who, len }),
        1 => (any::<u8>(), 0u8..4).prop_map(|(who, text)| Op::Label { who, text }),
        1 => (any::<u8>(), any::<bool>()).prop_map(|(who, visible)| Op::Show { who, visible }),
        2 => (0u8..3, 1u8..9).prop_map(|(name, value)| Op::Var { name, value }),
        2 => (any::<u8>(), 0u8..3).prop_map(|(who, name)| Op::Bind { who, name }),
        1 => (0u8..3, 0u8..4).prop_map(|(from, to)| Op::Rename { from, to }),
        1 => (0u8..3).prop_map(|name| Op::DeleteVar { name }),
        2 => any::<u8>().prop_map(|who| Op::Delete { who }),
        1 => (any::<u8>(), any::<u8>(), any::<bool>()).prop_map(|(a, b, ask)| Op::DeleteMany { a, b, ask }),
        2 => (any::<u8>(), proptest::option::of(any::<u8>())).prop_map(|(who, after)| Op::Move { who, after }),
        2 => proptest::option::of(any::<u8>()).prop_map(|who| Op::Tip { who }),
        3 => Just(Op::Undo),
        2 => Just(Op::Redo),
    ]
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        14 => simple(),
        2 => (proptest::collection::vec(simple(), 1..4), any::<bool>()).prop_map(|(ops, keep)| Op::Session { ops, keep }),
        1 => Just(Op::Check),
    ]
}

const VARS: [&str; 4] = ["alpha", "beta", "gamma", "delta"];

/// The row names of the part's features.
fn rows(t: &Value) -> Vec<String> {
    t["part"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap().to_owned())
        .collect()
}

/// The part's vertical edges at the bar, by number, with where they stand.
fn vertical(e: &Engine, doc: DocId) -> Vec<String> {
    let Some(bodies) = e.docs[&doc].bodies_at_bar() else {
        return vec![];
    };
    let mut out = vec![];
    let mut n = 0;
    for b in bodies.iter() {
        for (k, info) in b.shape.topology.edges.iter().enumerate() {
            if info.curve == 0
                && (info.start[0] - info.end[0]).abs() < 1e-9
                && (info.start[1] - info.end[1]).abs() < 1e-9
            {
                out.push(format!("Edge{}", n + k + 1));
            }
        }
        n += b.shape.edges.len();
    }
    out
}

/// Does `op`; a refused request leaves the state as it was (checked).
fn run(e: &mut Engine, doc: DocId, op: &Op) {
    let before = state(e, doc);
    let t = tree(e, doc);
    let features = rows(&t);
    let objects: Vec<String> = t["objects"].as_object().unwrap().keys().cloned().collect();
    let pick = |names: &[String], i: u8| -> Option<String> {
        (!names.is_empty()).then(|| names[i as usize % names.len()].clone())
    };
    let result: Result<Value, cad_protocol::RpcError> = match op {
        Op::Box { x, w, h, depth } => {
            let sk = e.handle(
                "sketch.create",
                json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
            );
            match sk {
                Err(err) => Err(err),
                Ok((v, _)) => {
                    let name = v["sketch"].as_str().unwrap().to_owned();
                    let (x, w, h) = (*x as f64 * 25.0, *w as f64, *h as f64);
                    let c = [[x, 0.0], [x + w, 0.0], [x + w, h], [x, h]];
                    let ops: Vec<Value> = (0..4)
                        .map(|i| json!({"op": "add_geometry", "geometry": {"type": "line", "start": c[i], "end": c[(i + 1) % 4]}}))
                        .collect();
                    e.handle("sketch.apply", json!({"doc": doc, "sketch": name, "name": "Rectangle", "ops": ops}))
                        .and_then(|_| {
                            e.handle(
                                "feature.create",
                                json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": name}]}, "params": {"distance": *depth as f64}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
                            )
                        })
                        .map(|(v, _)| v)
                }
            }
        }
        Op::Fillet { edge, r } => {
            let edges = vertical(e, doc);
            match pick(&edges, *edge) {
                None => return,
                Some(edge) => {
                    let radius = [0.5, 1.0, 1.5, 60.0][*r as usize];
                    e.handle(
                        "feature.create",
                        json!({"doc": doc, "call": {"tool": "feature.fillet", "version": 1, "inputs": {"edges": [{"object": "Part", "element": edge}]}, "params": {"radius": radius}, "options": {"type": "fillet"}}}),
                    )
                    .map(|(v, _)| v)
                }
            }
        }
        Op::Length { who, len } => {
            let Some(f) = pick(&features, *who) else {
                return;
            };
            match e.handle("feature.get", json!({"doc": doc, "feature": f})) {
                Err(err) => Err(err),
                Ok((mut got, _)) => {
                    let mut c = got["call"].take();
                    if c["tool"] == "feature.extrude" {
                        c["params"]["distance"] = json!(*len as f64);
                    } else if c["tool"] == "feature.fillet" {
                        c["params"]["radius"] = json!(0.25 * *len as f64);
                    }
                    e.handle(
                        "feature.update",
                        json!({"doc": doc, "feature": f, "call": c}),
                    )
                    .map(|(v, _)| v)
                }
            }
        }
        Op::Label { who, text } => match pick(&objects, *who) {
            None => return,
            Some(o) => {
                let label = ["", "Web", "Rib <&>", "名前"][*text as usize];
                e.handle(
                    "object.set_label",
                    json!({"doc": doc, "object": o, "label": label}),
                )
                .map(|(v, _)| v)
            }
        },
        Op::Show { who, visible } => match pick(&objects, *who) {
            None => return,
            Some(o) => e
                .handle(
                    "object.set_visible",
                    json!({"doc": doc, "object": o, "visible": visible}),
                )
                .map(|(v, _)| v),
        },
        Op::Var { name, value } => e
            .handle(
                "variable.set",
                json!({"doc": doc, "name": VARS[*name as usize], "expression": value.to_string()}),
            )
            .map(|(v, _)| v),
        Op::Bind { who, name } => {
            let Some(f) = pick(&features, *who) else {
                return;
            };
            match e.handle("feature.get", json!({"doc": doc, "feature": f})) {
                Err(err) => Err(err),
                Ok((mut got, _)) => {
                    let c = got["call"].take();
                    let path = match c["tool"].as_str() {
                        Some("feature.extrude") => "distance",
                        Some("feature.fillet") => "radius",
                        _ => return,
                    };
                    let text = format!("={}", VARS[*name as usize]);
                    e.handle(
                        "feature.update",
                        json!({"doc": doc, "feature": f, "call": c, "expressions": {path: text}}),
                    )
                    .map(|(v, _)| v)
                }
            }
        }
        Op::Rename { from, to } => {
            let to = ["alpha", "beta", "gamma", "omega"][*to as usize];
            e.handle(
                "variable.rename",
                json!({"doc": doc, "from": VARS[*from as usize], "to": to}),
            )
            .map(|(v, _)| v)
        }
        Op::DeleteVar { name } => e
            .handle(
                "variable.delete",
                json!({"doc": doc, "name": VARS[*name as usize]}),
            )
            .map(|(v, _)| v),
        Op::Delete { who } => match pick(&objects, *who) {
            None => return,
            Some(o) => e
                .handle("object.delete", json!({"doc": doc, "object": o}))
                .map(|(v, _)| v),
        },
        Op::DeleteMany { a, b, ask } => {
            let named: Vec<String> = [pick(&objects, *a), pick(&objects, *b)]
                .into_iter()
                .flatten()
                .collect();
            e.handle(
                "part.delete_features",
                json!({"doc": doc, "objects": named, "ask": ask}),
            )
            .map(|(v, _)| v)
        }
        Op::Move { who, after } => match pick(&features, *who) {
            None => return,
            Some(f) => {
                let after = after.and_then(|a| pick(&features, a));
                e.handle(
                    "feature.move",
                    json!({"doc": doc, "feature": f, "after": after}),
                )
                .map(|(v, _)| v)
            }
        },
        Op::Tip { who } => {
            let tip = who.and_then(|w| pick(&features, w));
            e.handle("feature.set_tip", json!({"doc": doc, "feature": tip}))
                .map(|(v, _)| v)
        }
        Op::Undo => e.handle("doc.undo", json!({"doc": doc})).map(|(v, _)| v),
        Op::Redo => e.handle("doc.redo", json!({"doc": doc})).map(|(v, _)| v),
        Op::Session { .. } | Op::Check => unreachable!("the caller's"),
    };
    if let Err(err) = result {
        assert_eq!(
            state(e, doc),
            before,
            "{op:?} was refused ({}) and changed the document",
            err.message
        );
    }
}

/// The document sound after any request: the model checks, the objects the
/// rebuild wants are the objects with results, each failure says why.
fn sound(e: &mut Engine, doc: DocId) -> Result<(), TestCaseError> {
    let d = &e.docs[&doc];
    d.model.doc.check().map_err(TestCaseError::fail)?;
    let wanted: std::collections::BTreeSet<_> =
        cad_model::wanted(&d.model.doc).into_iter().collect();
    let have: std::collections::BTreeSet<_> = d.results.built.keys().copied().collect();
    prop_assert_eq!(
        &have,
        &wanted,
        "the objects with results are the ones the bar builds"
    );
    for (id, b) in &d.results.built {
        if let Err(err) = &b.result {
            prop_assert!(
                !err.cancelled && !err.message.is_empty(),
                "{:?} failed without saying why",
                id
            );
        }
    }
    let t = tree(e, doc);
    for f in t["part"]["features"].as_array().unwrap() {
        if f["status"]["state"] == "error" {
            prop_assert!(!english(&f["status"]["message"]).is_empty());
        }
    }
    Ok(())
}

/// The value without any key `visible`, wherever it is.
fn unshown(mut v: Value) -> Value {
    match &mut v {
        Value::Object(m) => {
            m.remove("visible");
            for x in m.values_mut() {
                *x = unshown(std::mem::take(x));
            }
        }
        Value::Array(a) => {
            for x in a.iter_mut() {
                *x = unshown(std::mem::take(x));
            }
        }
        _ => {}
    }
    v
}

/// Where two values first differ: its path and the two.
fn first_diff(a: &Value, b: &Value, path: &str) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let keys: std::collections::BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            keys.into_iter().find_map(|k| match (x.get(k), y.get(k)) {
                (Some(p), Some(q)) => first_diff(p, q, &format!("{path}.{k}")),
                (p, q) => Some(format!("{path}.{k}: {p:?} against {q:?}")),
            })
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return Some(format!(
                    "{path}: {} entries against {}: {x:?} / {y:?}",
                    x.len(),
                    y.len()
                ));
            }
            x.iter()
                .zip(y)
                .enumerate()
                .find_map(|(i, (p, q))| first_diff(p, q, &format!("{path}[{i}]")))
        }
        _ => (a != b).then(|| format!("{path}: {a} against {b}")),
    }
}

/// Saved, opened in another engine, and the journal recovered in a third:
/// the same part (the first without history, the second with it).
fn agree(e: &mut Engine, doc: DocId, dir: &std::path::Path, k: usize) -> Result<(), TestCaseError> {
    let live = state(e, doc);
    let live_volumes: Vec<String> = volumes(e, doc).into_iter().map(|(_, v)| v).collect();
    // saved
    let file = dir.join(format!("p{k}.vola"));
    call(
        e,
        "doc.save",
        json!({"doc": doc, "path": file, "copy": true}),
    );
    let mut other = Engine::new(0);
    let back: DocId =
        serde_json::from_value(call(&mut other, "doc.open", json!({"path": file}))["id"].clone())
            .unwrap();
    let mut got = state(&mut other, back);
    // (a file opened is named for the file: the one thing that differs)
    got["part"]["label"] = live["part"]["label"].clone();
    got["objects"]["Part"]["label"] = live["objects"]["Part"]["label"].clone();
    prop_assert!(
        got["part"] == live["part"],
        "the file is the part: {:?}",
        first_diff(&got["part"], &live["part"], "part")
    );
    prop_assert!(
        got["objects"] == live["objects"],
        "{:?}",
        first_diff(&got["objects"], &live["objects"], "objects")
    );
    let got_volumes: Vec<String> = volumes(&other, back).into_iter().map(|(_, v)| v).collect();
    prop_assert_eq!(got_volumes, live_volumes);
    // recovered from the journal
    let journal = journal_of(e, doc, dir);
    let copy = dir.join(format!("j{k}.journal"));
    std::fs::copy(&journal, &copy).unwrap();
    let (mut third, id) =
        recovered(&copy, cad_engine::Options::default()).map_err(TestCaseError::fail)?;
    let recovered_state = state(&mut third, id);
    prop_assert!(
        recovered_state == live,
        "the journal is the document, history and all: {:?}",
        first_diff(&recovered_state, &live, "state")
    );
    prop_assert_eq!(
        results(&third, id),
        results(e, doc),
        "element by element, id by id"
    );
    Ok(())
}

proptest! {
    #![proptest_config(common_cases(24))]

    #[test]
    fn any_run_of_requests_keeps_the_document_sound_saved_and_recoverable(
        ops in proptest::collection::vec(op(), 1..22),
    ) {
        let dir = scratch("props");
        let mut e = Engine::with_options(0, journaled(&dir));
        let doc = part(&mut e, "Random");
        let mut checks = 0;
        for (k, o) in ops.iter().enumerate() {
            match o {
                Op::Session { ops: inner, keep } => {
                    let before = state(&mut e, doc);
                    call(&mut e, "doc.transaction_begin", json!({"doc": doc, "name": "Session"}));
                    for i in inner {
                        // (what shows, changed in a session, is journaled
                        // before the session and with whole objects, tested on its own)
                        if matches!(i, Op::Show { .. }) {
                            continue;
                        }
                        run(&mut e, doc, i);
                        // a request in a session that is refused leaves the session
                        sound(&mut e, doc)?;
                    }
                    if *keep {
                        call(&mut e, "doc.transaction_commit", json!({"doc": doc}));
                    } else {
                        call(&mut e, "doc.transaction_abort", json!({"doc": doc}));
                        // (what shows is the view's: an abort leaves it as it is)
                        let after = unshown(state(&mut e, doc));
                        let before = unshown(before);
                        prop_assert!(after["part"] == before["part"], "an abort leaves the part: {:?}", first_diff(&after["part"], &before["part"], "part"));
                        prop_assert_eq!(&after["undo"], &before["undo"]);
                    }
                }
                Op::Check => {
                    checks += 1;
                    agree(&mut e, doc, &dir, checks)?;
                }
                other => run(&mut e, doc, other),
            }
            sound(&mut e, doc)?;
            if k % 7 == 6 {
                checks += 1;
                agree(&mut e, doc, &dir, checks)?;
            }
        }
        // undone to the start: an empty part; redone: the end
        let end_redone = {
            while e.handle("doc.redo", json!({"doc": doc})).map(|(v, _)| v["redo"].as_array().is_some_and(|r| !r.is_empty())).unwrap_or(false) {}
            state(&mut e, doc)
        };
        let mut undone = 0;
        loop {
            let t = tree(&mut e, doc);
            if t["undo"].as_array().unwrap().is_empty() {
                break;
            }
            call(&mut e, "doc.undo", json!({"doc": doc}));
            undone += 1;
            prop_assert!(undone < 500);
        }
        let t = tree(&mut e, doc);
        prop_assert_eq!(&t["part"]["features"], &json!([]), "undone to the start");
        prop_assert!(t["part"]["variables"].is_null() || t["part"]["variables"] == json!([]));
        sound(&mut e, doc)?;
        for _ in 0..undone {
            call(&mut e, "doc.redo", json!({"doc": doc}));
        }
        // (an object made again by a redo is shown, as the step made it:
        // what shows is the view's and a step that makes an object sets it)
        let end = unshown(state(&mut e, doc));
        let end_redone = unshown(end_redone);
        prop_assert!(end["part"] == end_redone["part"], "redone to the end: {:?}", first_diff(&end["part"], &end_redone["part"], "part"));
        prop_assert!(end["objects"] == end_redone["objects"], "{:?}", first_diff(&end["objects"], &end_redone["objects"], "objects"));
        let _ = std::fs::remove_dir_all(dir);
    }
}

fn common_cases(default: u32) -> ProptestConfig {
    let n = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default);
    ProptestConfig::with_cases(n)
}
