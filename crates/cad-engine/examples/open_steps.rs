//! A part opened as the app opens one, each request timed (open, data,
//! tree, sketches, the part's mesh as pieces, a save of a copy), and what it
//! answers written out, so two builds of the engine can be compared:
//!
//! `cargo run --release -p cad-engine --example open_steps -- part.vola out-dir`
use cad_engine::Engine;
use serde_json::json;
use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a file");
    let out = args.next().expect("where its answers go");
    std::fs::create_dir_all(&out).expect("the folder made");
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    let step = |e: &mut Engine, name: &str, method: &str, params: serde_json::Value| {
        let t = Instant::now();
        let got = e
            .handle(method, params)
            .unwrap_or_else(|err| panic!("{method}: {}", err.message));
        print!("{name} {:.1} ms  ", t.elapsed().as_secs_f64() * 1e3);
        let mut bytes = got.0.to_string().into_bytes();
        for (_, b) in &got.1 {
            bytes.extend_from_slice(b);
        }
        std::fs::write(format!("{out}/{name}.out"), &bytes).expect("written");
        got.0
    };
    let info = step(&mut e, "open", "doc.open", json!({ "path": path }));
    let doc = info["id"].clone();
    step(&mut e, "data", "doc.data", json!({ "doc": doc }));
    step(&mut e, "tree", "doc.tree", json!({ "doc": doc }));
    step(
        &mut e,
        "sketches",
        "sketch.states",
        json!({ "doc": doc, "have": [] }),
    );
    step(
        &mut e,
        "mesh",
        "shape.tessellate",
        json!({"doc": doc, "object": "Part", "linear_deflection": 0.05,
               "angular_deflection": 12.0, "part": "result", "have": []}),
    );
    step(&mut e, "geometry", "part.geometry", json!({ "doc": doc }));
    step(
        &mut e,
        "save",
        "doc.save",
        json!({ "doc": doc, "path": format!("{out}/copy.vola"), "copy": true }),
    );
    println!();
}
