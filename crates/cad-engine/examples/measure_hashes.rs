//! What a part's bodies measure, to the last digit: what each weighs as a
//! boolean checks it, its mass properties as a measure shows them, and what
//! every face, edge and vertex of it is described as. Two builds that print the
//! same lines measure alike: what a change to how fast that
//! goes is held to, as `shape_hashes` holds the shapes.
//!
//! `cargo run --release -p cad-engine --example measure_hashes -- part.vola > before.txt`
use cad_engine::Engine;
use cad_features::Built;
use serde_json::json;
use std::hash::{DefaultHasher, Hash, Hasher};

fn main() {
    let path = std::env::args().nth(1).expect("a part");
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    e.handle("doc.open", json!({ "path": path }))
        .unwrap_or_else(|err| panic!("{}", err.message));
    let doc = e.docs.values().next().expect("the part");
    // each shape the file keeps, as its feature left it
    for (id, built) in &doc.results.built {
        let Ok(Built::Solid { bodies, .. }) = built.result.as_ref().map(|r| &**r) else {
            continue;
        };
        for b in bodies.iter().filter(|b| b.changed_by == *id) {
            let shape = &b.shape.shape;
            // (`{:?}` writes a number so that it reads back as the same bits)
            let mut described = DefaultHasher::new();
            format!("{:?}", shape.describe().expect("described")).hash(&mut described);
            println!(
                "{} body {} {:?} {:?} {:016x}",
                id.0,
                b.id.0,
                shape.weighed().ok(),
                shape.mass_properties().ok(),
                described.finish()
            );
        }
    }
}
