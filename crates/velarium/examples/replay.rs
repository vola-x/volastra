//! What Velarium makes of requests kept from the engine, and how long it
//! takes: `replay <runs> <request.json or folder> ...`. The engine writes a
//! request for each surface it solves into the folders `CAD_VELAR_REQUEST`
//! and `CAD_SKIN_REQUEST` name.
//!
//! A line for each request in each way it is asked (as a fill is at OK, as a
//! preview, relaxed round its guides): its name, the hash of its whole answer
//! and the best time in milliseconds. The answer is written with every digit
//! a number has, so two builds make the same surface to the last bit where
//! their lines' first two columns are the same.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::time::Instant;

use serde_json::{Value, json};
use velarium::{Guide, Options, Section, Side, SkinOptions, fill_through, skin};

fn main() {
    let mut args = std::env::args().skip(1);
    let runs: usize = args
        .next()
        .and_then(|n| n.parse().ok())
        .expect("how many runs of each");
    let mut files: Vec<PathBuf> = Vec::new();
    for path in args.map(PathBuf::from) {
        if path.is_dir() {
            let read = std::fs::read_dir(&path).expect("a folder of requests");
            files.extend(read.map(|e| e.expect("a file in it").path()));
        } else {
            files.push(path);
        }
    }
    files.sort();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("a request");
        let request: Value = serde_json::from_str(&text).expect("JSON");
        let name = file.file_stem().unwrap_or_default().to_string_lossy();
        if request["sections"].is_array() {
            timed(runs, &name, "skin", &|| skinned(&request));
            continue;
        }
        // as `cad-features`' velar.rs asks for each
        let mut ways = vec![
            ("ok", json!({ "open": true })),
            (
                "preview",
                json!({ "open": true, "max_spans": 32, "across_spans": 32, "light": false }),
            ),
        ];
        if request["guides"].as_array().is_some_and(|g| !g.is_empty()) {
            ways.push(("relaxed", json!({ "open": true, "relax_within": 1.0 })));
        }
        for (way, options) in ways {
            timed(runs, &name, way, &|| filled(&request, &options));
        }
    }
}

fn filled(request: &Value, options: &Value) -> String {
    let sides: Vec<Side> = serde_json::from_value(request["sides"].clone()).expect("sides");
    // null where a request has none
    let guides: Option<Vec<Guide>> =
        serde_json::from_value(request["guides"].clone()).expect("guides");
    let options: Options = serde_json::from_value(options.clone()).expect("options");
    match fill_through(&sides, &guides.unwrap_or_default(), &options) {
        Ok(made) => serde_json::to_string(&made).expect("an answer"),
        Err(e) => e.to_string(),
    }
}

fn skinned(request: &Value) -> String {
    let sections: Vec<Section> =
        serde_json::from_value(request["sections"].clone()).expect("sections");
    let guides: Vec<Guide> = serde_json::from_value(request["guides"].clone()).expect("guides");
    let tension = |key: &str| request[key].as_f64().expect("a tension");
    let options = SkinOptions {
        start_tension: tension("start_tension"),
        end_tension: tension("end_tension"),
        ..SkinOptions::default()
    };
    match skin(&sections, &guides, &options) {
        Ok(made) => serde_json::to_string(&made).expect("an answer"),
        Err(e) => e.to_string(),
    }
}

fn timed(runs: usize, name: &str, way: &str, make: &dyn Fn() -> String) {
    let (mut best, mut hash) = (f64::INFINITY, None);
    for _ in 0..runs.max(1) {
        let start = Instant::now();
        let answer = make();
        best = best.min(start.elapsed().as_secs_f64() * 1e3);
        let mut hasher = DefaultHasher::new();
        answer.hash(&mut hasher);
        let now = hasher.finish();
        assert!(
            hash.is_none_or(|h| h == now),
            "{name} {way}: not the same twice"
        );
        hash = Some(now);
    }
    println!(
        "{name}\t{way}\t{:016x}\t{best:.1}",
        hash.unwrap_or_default()
    );
}
