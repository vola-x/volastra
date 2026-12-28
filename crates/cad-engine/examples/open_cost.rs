//! A file opened as the app opens a part, timed, then saved as a copy and
//! the copy opened in an engine of its own: whether opening builds anything
//! (a file of older build rules builds again; its copy, saved now, should
//! not).
//!
//! `cargo run --release -p cad-engine --example open_cost -- part.vola copy.vola`
use cad_engine::Engine;
use serde_json::json;
use std::time::Instant;

fn open(path: &str) -> (Engine, serde_json::Value) {
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    let t = Instant::now();
    let info = e
        .handle("doc.open", json!({ "path": path }))
        .map(|(v, _)| v)
        .unwrap_or_else(|err| panic!("{}", err.message));
    println!("open {path}: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let doc = info["id"].clone();
    let t = Instant::now();
    let _ = e.handle(
        "shape.tessellate",
        json!({"doc": doc, "object": "Part", "linear_deflection": 0.05,
               "angular_deflection": 12.0, "part": "result", "have": []}),
    );
    println!("  meshed: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    (e, doc)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a file");
    let copy = args.next().expect("where its copy goes");
    let (mut e, doc) = open(&path);
    let t = Instant::now();
    e.handle(
        "doc.save",
        json!({ "doc": doc, "path": copy, "copy": true }),
    )
    .unwrap_or_else(|err| panic!("{}", err.message));
    println!("saved the copy: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    drop(e);
    let _ = open(&copy);
}
