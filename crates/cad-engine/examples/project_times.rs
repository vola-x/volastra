//! A part opened and the projections an app's trace asked for made from it,
//! each timed: what making a drawing's views costs, without
//! the app. The trace's `drawing.project` requests are sent to the part's
//! own document (their `doc` replaced, their `part` taken out).
//!
//! `cargo run --release -p cad-engine --example project_times -- part.vola engine-1234.jsonl [out-dir]`
use cad_engine::Engine;
use serde_json::{Value, json};
use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a part");
    let trace = args.next().expect("a trace");
    let out = args.next();
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    let t = Instant::now();
    let info = e
        .handle("doc.open", json!({ "path": path }))
        .unwrap_or_else(|err| panic!("{}", err.message))
        .0;
    println!("open: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let doc = info["id"].clone();
    let text = std::fs::read_to_string(&trace).expect("the trace read");
    for (n, line) in text.lines().enumerate() {
        let v: Value = serde_json::from_str(line).expect("a JSON line");
        if v["method"] != "drawing.project" {
            continue;
        }
        let mut params = v["params"].clone();
        params["doc"] = doc.clone();
        if let Some(o) = params.as_object_mut() {
            o.remove("part");
            o.remove("check");
        }
        let t = Instant::now();
        let got = e.handle("drawing.project", params);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        match &got {
            Ok((v, a)) => println!(
                "project {n}: {ms:.1} ms, {} B",
                v.to_string().len() + a.iter().map(|(_, b)| b.len()).sum::<usize>()
            ),
            Err(err) => println!("project {n}: {ms:.1} ms, refused: {}", err.message),
        }
        if let (Some(out), Ok((v, a))) = (&out, &got) {
            std::fs::create_dir_all(out).expect("the folder made");
            let mut bytes = v.to_string().into_bytes();
            for (_, b) in a {
                bytes.extend_from_slice(b);
            }
            std::fs::write(format!("{out}/{n:04}-project"), bytes).expect("written");
        }
    }
}
