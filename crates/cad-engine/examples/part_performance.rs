//! Part Performance (`part.performance`) of a file, as the app asks it once
//! the part is open: the slowest objects first, each with its kind, so a
//! slow feature or sketch is found without the app.
//!
//! A file of older build rules is built as it opens, then again by the
//! timed rebuild. To see where a slow feature's time goes, sample the
//! process while it rebuilds (`sample <pid> <seconds>` on macOS).
//!
//! `cargo run --release -p cad-engine --example part_performance -- part.vola [how-many]`
use cad_engine::Engine;
use serde_json::{Value, json};
use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a file");
    let shown: usize = args.next().and_then(|n| n.parse().ok()).unwrap_or(15);
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    let t = Instant::now();
    let info = e
        .handle("doc.open", json!({ "path": path }))
        .map(|(v, _)| v)
        .unwrap_or_else(|err| panic!("{}", err.message));
    println!("open: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let doc = info["id"].clone();
    // each object's kind, as the tree names it (`FeatureKind`: `{"kind":
    // "cut_extrude"}`, an engine's own `{"kind": "other", "detail": ..}`)
    let kinds: std::collections::BTreeMap<String, String> = e
        .handle("doc.tree", json!({ "doc": doc }))
        .map(|(v, _)| v)
        .ok()
        .and_then(|tree| {
            let objects = tree["objects"].as_object()?.clone();
            Some(
                objects
                    .iter()
                    .map(|(name, o)| {
                        let k = &o["kind"];
                        let kind = k["detail"]
                            .as_str()
                            .or(k["kind"].as_str())
                            .or(k.as_str())
                            .unwrap_or("?");
                        (name.clone(), kind.to_owned())
                    })
                    .collect(),
            )
        })
        .unwrap_or_default();
    let t = Instant::now();
    let perf = e
        .handle("part.performance", json!({ "doc": doc }))
        .map(|(v, _)| v)
        .unwrap_or_else(|err| panic!("{}", err.message));
    println!(
        "part.performance: {:.1} ms (total {:.2} s)",
        t.elapsed().as_secs_f64() * 1e3,
        perf["total"].as_f64().unwrap_or(0.0)
    );
    let mut objects: Vec<&Value> = perf["objects"]
        .as_array()
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    let sum: f64 = objects.iter().filter_map(|o| o["seconds"].as_f64()).sum();
    println!("{} objects, {sum:.2} s added up", objects.len());
    // by kind
    let mut by_kind: std::collections::BTreeMap<String, (usize, f64)> = Default::default();
    for o in &objects {
        let name = o["object"].as_str().unwrap_or("");
        let kind = kinds.get(name).cloned().unwrap_or_else(|| "?".into());
        let k = by_kind.entry(kind).or_default();
        k.0 += 1;
        k.1 += o["seconds"].as_f64().unwrap_or(0.0);
    }
    let mut kinds_sorted: Vec<_> = by_kind.into_iter().collect();
    kinds_sorted.sort_by(|a, b| b.1.1.total_cmp(&a.1.1));
    for (k, (n, s)) in kinds_sorted.iter().take(12) {
        println!("  {k:24} x{n:<5} {s:8.2} s");
    }
    objects.sort_by(|a, b| {
        b["seconds"]
            .as_f64()
            .unwrap_or(0.0)
            .total_cmp(&a["seconds"].as_f64().unwrap_or(0.0))
    });
    for o in objects.iter().take(shown) {
        let name = o["object"].as_str().unwrap_or("");
        println!(
            "  {:8.3} s  {:24} {}{}",
            o["seconds"].as_f64().unwrap_or(0.0),
            kinds.get(name).map(String::as_str).unwrap_or("?"),
            name,
            if o["failed"].as_bool() == Some(true) {
                "  (failed)"
            } else {
                ""
            }
        );
    }
}
