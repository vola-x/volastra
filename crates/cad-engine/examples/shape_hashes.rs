//! Every shape a rebuild of a whole part makes, by a hash of all that is in
//! it: each face's surface with its poles, knots and weights, each edge's
//! curves in space and on its faces, the trims and the tolerances, to the
//! last bit, and every element's name. Two builds that print the same lines
//! made the same surfaces, not alike ones: what a change
//! to how fast features build is held to.
//!
//! `cargo run --release -p cad-engine --example shape_hashes -- part.vola [times] > before.txt`
//! rebuilds it so many times over (once) and says how long each took: what a
//! rebuild keeps for the next one is then in what it prints. With
//! `SHAPES_OUT=folder` each body's bytes go there too, to see what differs.
use cad_engine::Engine;
use cad_features::Built;
use cad_topo::NamedShape;
use rayon::prelude::*;
use serde_json::json;
use std::hash::{DefaultHasher, Hash, Hasher};

fn hash(shape: &NamedShape) -> String {
    let mut h = DefaultHasher::new();
    let bytes = shape.shape.to_binary().expect("the shape written");
    bytes.hash(&mut h);
    let mut names = DefaultHasher::new();
    for (kind, id) in shape.ids().iter() {
        format!("{kind:?}{}", id.hex()).hash(&mut names);
    }
    format!(
        "{:016x} {:016x} {}",
        h.finish(),
        names.finish(),
        bytes.len()
    )
}

fn main() {
    let path = std::env::args().nth(1).expect("a part");
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    let info = e
        .handle("doc.open", json!({ "path": path }))
        .unwrap_or_else(|err| panic!("{}", err.message))
        .0;
    let times = std::env::args().nth(2).and_then(|n| n.parse().ok());
    for _ in 0..times.unwrap_or(1) {
        let started = std::time::Instant::now();
        e.handle("doc.recompute", json!({ "doc": info["id"] }))
            .unwrap_or_else(|err| panic!("{}", err.message));
        eprintln!("rebuilt in {:.2} s", started.elapsed().as_secs_f64());
    }
    let doc = e.docs.values().next().expect("the part");
    let results: Vec<_> = doc.results.built.iter().collect();
    let out = std::env::var_os("SHAPES_OUT");
    let lines: Vec<String> = results
        .par_iter()
        .flat_map_iter(|(id, built)| {
            let mut lines = vec![];
            match built.result.as_ref().map(|r| &**r) {
                Ok(Built::Solid { bodies, tool, .. }) => {
                    for b in bodies.iter().filter(|b| b.changed_by == **id) {
                        if let Some(out) = &out {
                            let bytes = b.shape.shape.to_binary().expect("the shape written");
                            let name = format!("{}-{}.bin", id.0, b.id.0);
                            std::fs::write(std::path::Path::new(out).join(name), bytes)
                                .expect("the bytes written");
                        }
                        lines.push(format!("{} body {} {}", id.0, b.id.0, hash(&b.shape)));
                    }
                    for t in tool.iter() {
                        lines.push(format!("{} tool {}", id.0, hash(t)));
                    }
                }
                Ok(Built::Sketch { wires: Some(w), .. }) => {
                    lines.push(format!("{} sketch {}", id.0, hash(w)));
                }
                Ok(Built::Datum(d)) => lines.push(format!("{} datum {:?}", id.0, d.frame)),
                Ok(_) => {}
                Err(err) => lines.push(format!("{} failed: {}", id.0, err.summary)),
            }
            lines
        })
        .collect();
    for line in lines {
        println!("{line}");
    }
}
