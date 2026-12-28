//! A demonstration, an example and not a test: an algorithmic part made, its script set, saved,
//! closed and opened showing the same bodies with nothing built, Undo taking a script change back,
//! a failing script keeping what built up to its failing line, what a part takes refused here by
//! name, and a script change brought back from the journal. Each check prints what it found and
//! PASS or FAIL. Now the file is the script alone: what older functions built is never read from
//! it, and a cached open is keyed by `cad_algo::API` (`results_cache::open_entry`).
//!
//!     cargo run -p cad-engine --example algo_doc -- <folder>

use cad_engine::part::Upto;
use cad_engine::{Engine, Options};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const SCRIPT: &str = r#"arg :length, 80.mm
arg :holes, 3
part_number "PL-#{length.to_i}-#{holes}"
outline = sketch(:xy, name: "Outline") { |s| s.rectangle([0, 0], [length, 40.mm]) }
plate = extrude outline, 6.mm, name: "Plate"
holes.times do |i|
  spot = sketch(:xy) { |s| s.circle([15.mm + i * 20.mm, 20.mm], radius: 3.mm) }
  extrude spot, 6.mm, operation: :cut, end: :through_all
end
"#;

fn call(e: &mut Engine, method: &str, p: Value) -> Result<Value, String> {
    e.handle(method, p)
        .map(|(v, _)| v)
        .map_err(|err| err.message)
}

fn verdict(ok: bool) -> &'static str {
    if ok { "PASS" } else { "FAIL" }
}

/// Every face's id of the part as it is built.
fn faces(e: &Engine, doc: &Value) -> BTreeSet<String> {
    let id = serde_json::from_value(doc.clone()).expect("a document id");
    e.docs[&id]
        .bodies(Upto::Bar)
        .iter()
        .flat_map(|b| b.shape.faces.iter().map(|f| f.id.hex()).collect::<Vec<_>>())
        .collect()
}

fn main() {
    let folder = std::env::args().nth(1).expect("a folder to save in");
    let path = std::path::Path::new(&folder).join(format!("Plate.{}", cad_brand::ALGO_EXT));
    // the arguments showing and the part's results are kept per computer
    // in the results cache: the file is the script alone
    let mut e = Engine::with_options(
        0,
        Options {
            results_cache: Some(std::path::Path::new(&folder).join("cache")),
            ..Options::from_env()
        },
    );

    println!("1. A new algorithmic part, its script set");
    let info = call(
        &mut e,
        "doc.new",
        json!({"label": "Plate", "part": true, "algorithmic": true}),
    )
    .expect("a new part");
    let doc = info["id"].clone();
    println!(
        "    doc.new says algorithmic: {}",
        verdict(info["algorithmic"] == json!(true))
    );
    let tree = call(
        &mut e,
        "algo.set_script",
        json!({"doc": doc, "script": SCRIPT}),
    )
    .expect("set");
    let algo = &tree["algo"];
    let declared: Vec<&str> = algo["declared"]
        .as_array()
        .map(|a| a.iter().filter_map(|d| d["name"].as_str()).collect())
        .unwrap_or_default();
    let first = faces(&e, &doc);
    println!(
        "    run {}, declares {:?}, {} faces, undo {:?}: {}",
        algo["run"]["outcome"],
        declared,
        first.len(),
        tree["undo"],
        verdict(
            algo["run"]["outcome"] == "built"
                && declared == ["length", "holes"]
                && !first.is_empty()
        )
    );

    println!("2. Arguments shown: what shows, its own step");
    let tree = call(
        &mut e,
        "algo.set_arguments",
        json!({"doc": doc, "values": {"holes": 2}}),
    )
    .expect("arguments");
    let two = faces(&e, &doc);
    println!(
        "    {} faces with 2 holes, values {}, undo {:?}: {}",
        two.len(),
        tree["algo"]["values"],
        tree["undo"],
        verdict(two.len() + 1 == first.len() && tree["undo"][0] == "Show Arguments")
    );

    println!("3. Saved, closed, opened: the same bodies, nothing built");
    let saved = call(&mut e, "doc.save", json!({"doc": doc, "path": path})).map(|_| ());
    println!("    saved to a .{} file: {:?}", cad_brand::ALGO_EXT, saved);
    let text = std::fs::read_to_string(&path).expect("the file");
    println!("    the file is the script alone: {}", text == SCRIPT);
    call(&mut e, "doc.close", json!({"doc": doc})).expect("closed");
    // the save keeps the part in the results cache on a thread of its own
    // (`results_cache::keep_open`): given a moment to land
    std::thread::sleep(std::time::Duration::from_secs(3));
    let info = call(&mut e, "doc.open", json!({"path": path})).expect("opened");
    let doc = info["id"].clone();
    let id = serde_json::from_value(doc.clone()).expect("an id");
    let built = e.docs[&id].built_anew;
    let tree = call(&mut e, "doc.tree", json!({"doc": doc})).expect("its tree");
    let again = faces(&e, &doc);
    println!(
        "    algorithmic {}, the same faces {}, built anew {}, script back {}, values {}, modified {}, undo {:?}: {}",
        info["algorithmic"],
        again == two,
        built,
        tree["algo"]["script"] == json!(SCRIPT),
        tree["algo"]["values"],
        tree["modified"],
        tree["undo"],
        verdict(
            again == two
                && built == 0
                && tree["algo"]["script"] == json!(SCRIPT)
                && tree["modified"] == json!(false)
                && text == SCRIPT
        )
    );

    println!("4. Undo takes a script change back");
    let longer = SCRIPT.replace("80.mm", "100.mm");
    let tree = call(
        &mut e,
        "algo.set_script",
        json!({"doc": doc, "script": longer}),
    )
    .expect("set");
    let changed = faces(&e, &doc);
    println!("    the script changed, undo {:?}", tree["undo"]);
    let tree = call(&mut e, "doc.undo", json!({"doc": doc})).expect("undone");
    let back = faces(&e, &doc);
    let script_back = call(&mut e, "doc.tree", json!({"doc": doc})).expect("tree")["algo"]["script"]
        == json!(SCRIPT);
    println!(
        "    undone: the script back {}, the faces back {} (ids kept under the change: {}), redo {:?}: {}",
        script_back,
        back == two,
        changed == two,
        tree["redo"],
        verdict(script_back && back == two)
    );

    println!("5. A failing script keeps what built up to its failing line, and says why");
    let broken = SCRIPT.replace("holes.times", "holez.times");
    let tree = call(
        &mut e,
        "algo.set_script",
        json!({"doc": doc, "script": broken}),
    )
    .expect("set");
    let kept = faces(&e, &doc);
    // line 6 fails: the plate of line 5 alone, its six faces
    println!(
        "    run {}, the script kept {}, the plate alone {}: {}",
        tree["algo"]["run"],
        tree["algo"]["script"] == json!(broken),
        kept.len() == 6,
        verdict(
            tree["algo"]["run"]["outcome"] == "failed"
                && tree["algo"]["run"]["line"] == 6
                && tree["algo"]["run"]["built_to"] == 5
                && tree["algo"]["script"] == json!(broken)
                && kept.len() == 6
        )
    );

    println!("6. What a part takes, refused here by name");
    let mut all = true;
    for (method, p) in [
        (
            "feature.create",
            json!({"doc": doc, "call": {"tool": "feature.extrude"}}),
        ),
        (
            "variable.set",
            json!({"doc": doc, "name": "w", "expression": "5"}),
        ),
        ("configuration.add", json!({"doc": doc, "name": "Long"})),
        ("sketch.create", json!({"doc": doc})),
        ("object.delete", json!({"doc": doc, "object": "Plate"})),
    ] {
        let r = call(&mut e, method, p);
        all &= r.is_err();
        println!(
            "    {method}: {}",
            r.err().unwrap_or_else(|| "taken".into())
        );
    }
    println!("    {}", verdict(all));

    println!("7. The journal brings a script change back: another engine recovers it");
    let options = || Options {
        journal_dir: Some(std::path::Path::new(&folder).join("journals")),
        ..Options::default()
    };
    let mut first = Engine::with_options(0, options());
    let info = call(
        &mut first,
        "doc.new",
        json!({"label": "Unsaved", "part": true, "algorithmic": true}),
    )
    .expect("a new part");
    let doc = info["id"].clone();
    call(
        &mut first,
        "algo.set_script",
        json!({"doc": doc, "script": SCRIPT}),
    )
    .expect("set");
    call(
        &mut first,
        "algo.set_arguments",
        json!({"doc": doc, "values": {"holes": 2}}),
    )
    .expect("shown");
    let made = faces(&first, &doc);
    let id = serde_json::from_value(doc.clone()).expect("an id");
    let journal = first.docs[&id]
        .journal
        .as_ref()
        .expect("a journal")
        .path()
        .to_owned();
    // the engine goes without closing it: a crash
    std::mem::forget(first);
    let mut other = Engine::with_options(1000, options());
    match other.recover(&journal) {
        Ok(back) => {
            let back = json!(back);
            let tree = call(&mut other, "doc.tree", json!({"doc": back})).expect("its tree");
            let ok = tree["algorithmic"] == json!(true) || tree["algo"].is_object();
            println!(
                "    algorithmic {}, the script back {}, the same faces {}, undo {:?}: {}",
                ok,
                tree["algo"]["script"] == json!(SCRIPT),
                faces(&other, &back) == made,
                tree["undo"],
                verdict(
                    ok && tree["algo"]["script"] == json!(SCRIPT) && faces(&other, &back) == made
                )
            );
        }
        Err(why) => println!("    not recovered: {why} FAIL"),
    }
}
