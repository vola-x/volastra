//! An assembly or a part opened as the app opens one, each request timed (open, each
//! different part's mesh, a second look at the files), and what it answers
//! written out, so two builds of the engine can be compared:
//!
//! `cargo run --release -p cad-engine --example open_assembly -- a.volaasm out-dir`
use cad_engine::Engine;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a file");
    let out = args.next().expect("where its answers go");
    std::fs::create_dir_all(&out).expect("the folder made");
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    let ask = |e: &mut Engine, name: &str, method: &str, params: Value| {
        let t = Instant::now();
        let got = e
            .handle(method, params)
            .unwrap_or_else(|err| panic!("{method}: {}", err.message));
        let took = t.elapsed().as_secs_f64() * 1e3;
        let mut bytes = got.0.to_string().into_bytes();
        for (_, b) in &got.1 {
            bytes.extend_from_slice(b);
        }
        std::fs::write(format!("{out}/{name}.out"), &bytes).expect("written");
        (got.0, took)
    };
    let (info, opened) = ask(&mut e, "open", "doc.open", json!({ "path": path }));
    let doc = info["id"].clone();
    let (_, data) = ask(&mut e, "data", "doc.data", json!({ "doc": doc }));
    let (tree, read) = ask(&mut e, "tree", "doc.tree", json!({ "doc": doc }));
    let mut seen = BTreeSet::new();
    let mut meshed = 0.0;
    let mut longest: f64 = 0.0;
    // (a part: its bodies)
    let components = (tree["assembly"]["components"].as_array().cloned())
        .unwrap_or_else(|| vec![json!({"name": "Part"})]);
    for c in components {
        if c["part"]["missing"] == json!(true) || !seen.insert(c["part"].to_string()) {
            continue;
        }
        let name = format!("mesh-{}", seen.len());
        let (_, took) = ask(
            &mut e,
            &name,
            "shape.tessellate",
            json!({"doc": doc, "object": c["name"], "linear_deflection": 0.05,
                   "angular_deflection": 12.0, "part": "result",
                   "fast": {"linear_deflection": 0.5}}),
        );
        meshed += took;
        longest = longest.max(took);
    }
    let (_, again) = ask(&mut e, "again", "doc.tree", json!({ "doc": doc }));
    println!(
        "open {opened:.0} ms, data {data:.0}, tree {read:.0}, {} meshes {meshed:.0} \
         (longest {longest:.0}), tree again {again:.0}",
        seen.len()
    );
}
