//! A part opened with its rebuild before the answer and opened with
//! `rebuild_later` then built by `doc.rebuild`, compared: the deferred
//! open answers sooner, says what it must build, shows its saved shapes,
//! refuses a change until it is built, reports as it builds, and ends with
//! the same geometry to the byte.
//!
//! `cargo run --release -p cad-engine --example open_later -- part.vola`
use cad_engine::Engine;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Instant;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

fn main() {
    let path = std::env::args().nth(1).expect("a part");
    let mesh = |doc: &Value| {
        json!({"doc": doc, "object": "Part", "linear_deflection": 0.05,
               "angular_deflection": 12.0, "part": "result", "have": []})
    };

    let mut a = Engine::new(0);
    a.events = Some(Arc::new(|_: &str, _, _: Vec<_>| {}));
    let t = Instant::now();
    let info = a.handle("doc.open", json!({ "path": path })).unwrap().0;
    println!("built at once: {:.1} ms", ms(t));
    let geometry_a = a
        .handle("part.geometry", json!({ "doc": info["id"] }))
        .unwrap()
        .0;

    let mut b = Engine::new(0);
    let said: Arc<Mutex<Vec<Value>>> = Arc::default();
    let sink = said.clone();
    b.events = Some(Arc::new(move |name: &str, p, _: Vec<_>| {
        if name == "doc.progress" {
            sink.lock().unwrap().push(p);
        }
    }));
    let t = Instant::now();
    let info = b
        .handle("doc.open", json!({ "path": path, "rebuild_later": true }))
        .unwrap()
        .0;
    let doc = info["id"].clone();
    let due = info["rebuild"]["objects"].as_array().map_or(0, Vec::len);
    println!("deferred open: {:.1} ms, {due} objects to build", ms(t));
    // which: none, for a file saved by this build
    for o in info["rebuild"]["objects"].as_array().into_iter().flatten() {
        println!("  due: {o}");
    }
    let t = Instant::now();
    let saved = b.handle("shape.tessellate", mesh(&doc)).unwrap();
    println!(
        "  saved shapes meshed: {:.1} ms, {} bytes",
        ms(t),
        saved.1.iter().map(|(_, x)| x.len()).sum::<usize>()
    );
    match b.handle("part.geometry", json!({ "doc": doc })) {
        Ok(_) if due > 0 => println!("  NOT REFUSED while due: part.geometry"),
        Ok(_) => {}
        Err(e) => println!("  refused while due: {}", e.message),
    }
    let t = Instant::now();
    b.handle("doc.rebuild", json!({ "doc": doc })).unwrap();
    let said = said.lock().unwrap();
    println!(
        "  doc.rebuild: {:.1} ms, {} progress events",
        ms(t),
        said.len()
    );
    if let (Some(first), Some(last)) = (said.first(), said.last()) {
        println!(
            "  first: total {} built {}; last: total {} built {} building {}",
            first["total"],
            first["built"].as_array().map_or(0, Vec::len),
            last["total"],
            last["built"].as_array().map_or(0, Vec::len),
            last["building"].as_array().map_or(0, Vec::len)
        );
    }
    let info = b.handle("doc.list", json!({})).unwrap().0;
    println!(
        "  still due after: {}",
        info.to_string().contains("\"rebuild\"")
    );
    let geometry_b = b.handle("part.geometry", json!({ "doc": doc })).unwrap().0;
    println!(
        "geometry {}",
        if geometry_a == geometry_b {
            "the same"
        } else {
            "DIFFERS"
        }
    );
}
