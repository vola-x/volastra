//! An Import as the app asks it, timed request by request: `cargo run
//! --release -p cad-engine --example import_cost -- file.step`
use cad_engine::Engine;
use serde_json::json;
use std::time::Instant;

fn main() {
    let path = std::env::args().nth(1).expect("a STEP file");
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    let t = Instant::now();
    let info = e
        .handle("doc.new", json!({"label": "P", "part": true}))
        .unwrap()
        .0;
    let doc = info["id"].clone();
    e.handle(
        "doc.transaction_begin",
        json!({"doc": doc, "name": "Import"}),
    )
    .unwrap();
    let r = e
        .handle(
            "feature.create",
            json!({"doc": doc, "spec": {"kind": "import", "path": path},
                   "progress": {"linear_deflection": 0.05, "angular_deflection": 12.0}}),
        )
        .unwrap()
        .0;
    println!("create {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let feature = r["feature"].as_str().unwrap().to_owned();
    for part in ["result", "tool"] {
        let t = Instant::now();
        let _ = e.handle(
            "shape.tessellate",
            json!({"doc": doc, "object": feature, "part": part, "linear_deflection": 0.05, "angular_deflection": 12.0}),
        );
        println!(
            "tessellate {part} {:.1} ms",
            t.elapsed().as_secs_f64() * 1e3
        );
    }
    let t = Instant::now();
    let _ = e.handle("shape.tessellate", json!({"doc": doc, "object": "Part", "linear_deflection": 0.05, "angular_deflection": 12.0}));
    println!("tessellate Part {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let t = Instant::now();
    let got = e
        .handle("feature.get", json!({"doc": doc, "feature": feature}))
        .unwrap()
        .0;
    println!("get {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let mut spec = got["spec"].clone();
    let first = got["found"][0]["name"].clone();
    spec["skip"] = json!([first]);
    let t = Instant::now();
    e.handle("feature.update", json!({"doc": doc, "feature": feature, "spec": spec, "progress": {"linear_deflection": 0.05, "angular_deflection": 12.0}})).unwrap();
    println!("toggle {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    for part in ["result", "tool"] {
        let t = Instant::now();
        let _ = e.handle(
            "shape.tessellate",
            json!({"doc": doc, "object": feature, "part": part, "linear_deflection": 0.05, "angular_deflection": 12.0}),
        );
        println!(
            "tessellate {part} {:.1} ms",
            t.elapsed().as_secs_f64() * 1e3
        );
    }
}
