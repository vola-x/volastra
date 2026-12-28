//! A part rebuilt whole and kept, to hold two builds of the engine to each
//! other to the byte: the part opened, every feature built again, its
//! geometry (`part.geometry`) written to `<out>/geometry.json`, the
//! rebuild's answer (its tree with the body numbers' checks) to
//! `<out>/recompute.json`, and the part saved as `<out>/rebuilt.vola`,
//! whose `results/` are each feature's shape
//! as OCCT's binary BRep. A change made for speed that changes no answer
//! leaves both files' results the same on the two builds
//! (`scripts/compare-rebuilt.py`).
//!
//! `cargo run --release -p cad-engine --example rebuilt_copy -- part.vola out-dir`
use cad_engine::Engine;
use serde_json::json;
use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a file");
    let out = std::path::PathBuf::from(args.next().expect("where to write"));
    std::fs::create_dir_all(&out).expect("the folder made");
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    let info = e
        .handle("doc.open", json!({ "path": path }))
        .map(|(v, _)| v)
        .unwrap_or_else(|err| panic!("{}", err.message));
    let doc = info["id"].clone();
    let t = Instant::now();
    let (recomputed, _) = e
        .handle("doc.recompute", json!({ "doc": doc, "force": true }))
        .unwrap_or_else(|err| panic!("{}", err.message));
    println!("rebuilt in {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    // what the rebuild answers: its failures and the tree, with the body
    // numbers' checks
    std::fs::write(
        out.join("recompute.json"),
        serde_json::to_string_pretty(&recomputed).expect("JSON"),
    )
    .expect("the answer written");
    let geometry = e
        .handle("part.geometry", json!({ "doc": doc }))
        .map(|(v, _)| v)
        .unwrap_or_else(|err| panic!("{}", err.message));
    std::fs::write(
        out.join("geometry.json"),
        serde_json::to_string_pretty(&geometry).expect("JSON"),
    )
    .expect("the geometry written");
    e.handle(
        "doc.save",
        json!({ "doc": doc, "path": out.join("rebuilt.vola"), "copy": true }),
    )
    .unwrap_or_else(|err| panic!("{}", err.message));
    println!("written to {}", out.display());
}
