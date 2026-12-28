//! A part opened, its rollback bar moved half way down its features and
//! back, each request timed: what moving the bar costs where the bodies
//! there were read from the file and not yet described.
//!
//! `cargo run --release -p cad-engine --example rollback_steps -- part.vola`
use cad_engine::Engine;
use serde_json::{Value, json};
use std::time::Instant;

fn main() {
    let path = std::env::args().nth(1).expect("a file");
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    let step = |e: &mut Engine, name: &str, method: &str, params: Value| -> Value {
        let t = Instant::now();
        let got = e
            .handle(method, params)
            .unwrap_or_else(|err| panic!("{method}: {}", err.message));
        println!("{name}: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
        got.0
    };
    let info = step(&mut e, "open", "doc.open", json!({ "path": path }));
    let doc = info["id"].clone();
    let tree = step(&mut e, "tree", "doc.tree", json!({ "doc": doc }));
    let features: Vec<Value> = tree["part"]["features"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let name = |f: &Value| f.get("name").cloned().unwrap_or_else(|| f.clone());
    let (Some(middle), Some(last)) = (features.get(features.len() / 2), features.last()) else {
        println!("no features");
        return;
    };
    let mesh = json!({"doc": doc, "object": "Part", "linear_deflection": 0.05,
                      "angular_deflection": 12.0, "part": "result", "have": []});
    step(&mut e, "mesh at the end", "shape.tessellate", mesh.clone());
    step(
        &mut e,
        "bar half way",
        "feature.set_tip",
        json!({ "doc": doc, "feature": name(middle) }),
    );
    step(&mut e, "tree there", "doc.tree", json!({ "doc": doc }));
    step(&mut e, "mesh there", "shape.tessellate", mesh.clone());
    step(
        &mut e,
        "bar back",
        "feature.set_tip",
        json!({ "doc": doc, "feature": name(last) }),
    );
    step(&mut e, "tree back", "doc.tree", json!({ "doc": doc }));
    step(&mut e, "mesh back", "shape.tessellate", mesh);
}
