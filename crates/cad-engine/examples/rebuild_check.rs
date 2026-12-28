//! A part's geometry as its file kept it, then as a forced rebuild makes it
//! here, compared: whether a change to how features build (or how fast)
//! leaves every body, row and sketch as it was. Prints the rebuild's time
//! and the first places the two differ.
//!
//! `cargo run --release -p cad-engine --example rebuild_check -- part.vola [out-dir]`
use cad_engine::Engine;
use serde_json::{Value, json};
use std::time::Instant;

/// The places `a` and `b` differ, up to `room` of them, numbers compared to
/// a relative 1e-9.
fn differ(path: &str, a: &Value, b: &Value, out: &mut Vec<String>, room: usize) {
    if out.len() >= room {
        return;
    }
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    Some(w) => differ(&format!("{path}.{k}"), v, w, out, room),
                    None => out.push(format!("{path}.{k}: only before")),
                }
            }
            for k in y.keys().filter(|k| !x.contains_key(*k)) {
                out.push(format!("{path}.{k}: only after"));
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                out.push(format!("{path}: {} before, {} after", x.len(), y.len()));
            }
            for (i, (v, w)) in x.iter().zip(y).enumerate() {
                differ(&format!("{path}[{i}]"), v, w, out, room);
            }
        }
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap_or(0.0), y.as_f64().unwrap_or(0.0));
            if (x - y).abs() > 1e-9 * x.abs().max(y.abs()).max(1.0) {
                out.push(format!("{path}: {x} before, {y} after"));
            }
        }
        _ if a != b => out.push(format!("{path}: {a} before, {b} after")),
        _ => {}
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a file");
    let dir = args.next();
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    let info = e
        .handle("doc.open", json!({ "path": path }))
        .map(|(v, _)| v)
        .unwrap_or_else(|err| panic!("{}", err.message));
    let doc = info["id"].clone();
    let geometry = |e: &mut Engine| {
        e.handle("part.geometry", json!({ "doc": doc }))
            .map(|(v, _)| v)
            .unwrap_or_else(|err| panic!("{}", err.message))
    };
    let before = geometry(&mut e);
    let t = Instant::now();
    e.handle("doc.recompute", json!({ "doc": doc }))
        .unwrap_or_else(|err| panic!("{}", err.message));
    println!("rebuilt in {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let after = geometry(&mut e);
    if let Some(dir) = dir {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(format!("{dir}/before.json"), before.to_string());
        let _ = std::fs::write(format!("{dir}/after.json"), after.to_string());
    }
    let mut out = vec![];
    differ("", &before, &after, &mut out, 40);
    if out.is_empty() {
        println!("the same");
    } else {
        println!("{} or more differences:", out.len());
        for d in out {
            println!("  {d}");
        }
    }
}
