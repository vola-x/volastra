//! A branch merged into another where both added features: the merged branch's are given new ids, and a body it cut in
//! two keeps each piece's name, material and what was made from it, whatever
//! order the new ids put the pieces in.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use common::flows::*;
use common::*;
use serde_json::{Value, json};
use std::path::Path;

fn opened(e: &mut Engine, file: &Path) -> DocId {
    let info = call(e, "doc.open", json!({"path": file}));
    serde_json::from_value(info["id"].clone()).unwrap()
}

fn rows(e: &mut Engine, doc: DocId) -> Vec<Value> {
    call(e, "doc.tree", json!({"doc": doc}))["part"]["bodies"]
        .as_array()
        .unwrap()
        .clone()
}

/// Each body's volume, label and material, the smallest first.
fn looks(e: &mut Engine, doc: DocId) -> Vec<(i64, String, String)> {
    let rows = rows(e, doc);
    let mass = call(e, "part.mass_properties", json!({"doc": doc}));
    let mass = mass["bodies"].as_array().unwrap().clone();
    assert_eq!(rows.len(), mass.len());
    let mut out: Vec<_> = rows
        .iter()
        .zip(&mass)
        .map(|(r, m)| {
            (
                m["volume"].as_f64().unwrap().round() as i64,
                r["label"].as_str().unwrap_or_default().to_owned(),
                r["material"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    out.sort();
    out
}

#[test]
fn pieces_of_a_merged_branch_keep_what_they_were_given() {
    let dir = scratch("merge-pieces");
    let mut wrong = vec![];
    for n in 1..=12 {
        let mut e = Engine::new(0);
        let doc = part(&mut e, "Base");
        boss(&mut e, doc, 100.0, 0.0, 5.0, 5.0, 5.0);
        let base = dir.join(format!("base-{n}.vola"));
        call(&mut e, "doc.save", json!({"doc": doc, "path": base}));

        let theirs = opened(&mut e, &base);
        let bar = boss(&mut e, theirs, -10.0, 0.0, 40.0, 10.0, 5.0);
        create(
            &mut e,
            theirs,
            json!({"tool": "feature.cut_bodies", "version": 1, "inputs": {"tool": [{"object": "YZ_Plane", "element": ""}], "bodies": [{"object": bar}]}, "options": {"mode": "standard"}}),
        );
        let mass = call(&mut e, "part.mass_properties", json!({"doc": theirs}));
        let of = rows(&mut e, theirs);
        for (i, b) in of.iter().enumerate() {
            let v = mass["bodies"][i]["volume"].as_f64().unwrap().round() as i64;
            let (label, material) = match v {
                500 => ("Short", "Steel"),
                1500 => ("Long", "Brass"),
                _ => continue,
            };
            for change in [
                json!({"set": "material", "value": material}),
                json!({"set": "label", "value": label}),
            ] {
                call(
                    &mut e,
                    "part.set_bodies",
                    json!({"doc": theirs, "bodies": [b["name"]], "change": change}),
                );
            }
            if label == "Short" {
                create(
                    &mut e,
                    theirs,
                    json!({"tool": "feature.move_bodies", "version": 1, "inputs": {"bodies": [{"object": b["name"]}]},
                           "params": {"dx": 0.0, "dy": 40.0, "dz": 0.0, "count": 1},
                           "options": {"how": "translate", "copy": true}}),
                );
            }
        }
        let want = looks(&mut e, theirs);
        let file = dir.join(format!("theirs-{n}.vola"));
        call(&mut e, "doc.save", json!({"doc": theirs, "path": file}));

        let ours = opened(&mut e, &base);
        for k in 0..n {
            boss(&mut e, ours, 200.0 + 10.0 * k as f64, 0.0, 5.0, 5.0, 4.0);
        }
        begin(&mut e, ours, "Merge");
        let r = call(
            &mut e,
            "merge.set",
            json!({"doc": ours, "base": base, "theirs": file,
                   "version": {"version": "v3", "branch": "theirs"}}),
        );
        commit(&mut e, ours);
        let got: Vec<_> = looks(&mut e, ours)
            .into_iter()
            .filter(|(v, ..)| *v != 100)
            .collect();
        assert_eq!(r["left"], 0, "no question");
        if got != want {
            wrong.push(format!("{n} added here:\n  want {want:?}\n  got  {got:?}"));
        }

        // saved with the merge in it and opened again; the branch goes on, the
        // long piece copied too, and is merged once more
        let merged = dir.join(format!("merged-{n}.vola"));
        call(&mut e, "doc.save", json!({"doc": ours, "path": merged}));
        let long = rows(&mut e, theirs)
            .iter()
            .find(|b| b["label"] == "Long")
            .expect("the long piece")["name"]
            .clone();
        create(
            &mut e,
            theirs,
            json!({"tool": "feature.move_bodies", "version": 1, "inputs": {"bodies": [{"object": long}]},
                   "params": {"dx": 0.0, "dy": -40.0, "dz": 0.0, "count": 1},
                   "options": {"how": "translate", "copy": true}}),
        );
        let want = looks(&mut e, theirs);
        let on = dir.join(format!("theirs-on-{n}.vola"));
        call(&mut e, "doc.save", json!({"doc": theirs, "path": on}));
        let mut e = Engine::new(0);
        let ours = opened(&mut e, &merged);
        begin(&mut e, ours, "Merge");
        let r = call(
            &mut e,
            "merge.set",
            json!({"doc": ours, "base": file, "theirs": on, "through_ours": ["v3"],
                   "version": {"version": "v5", "branch": "theirs"}}),
        );
        commit(&mut e, ours);
        let changed: Vec<_> = r["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x["from"] == "theirs")
            .map(|x| x["label"].clone())
            .collect();
        if changed.len() != 1 || r["left"] != 0 {
            wrong.push(format!(
                "{n}, again: from the branch came {changed:?}, {} left",
                r["left"]
            ));
        }
        let got: Vec<_> = looks(&mut e, ours)
            .into_iter()
            .filter(|(v, ..)| *v != 100)
            .collect();
        if got != want {
            wrong.push(format!("{n}, again:\n  want {want:?}\n  got  {got:?}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of 12\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
