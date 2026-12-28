//! Whether shapes are written as OCCT writes them (`cad-occt`'s
//! `binary.cpp`, which does it straight in memory), and
//! whether a shape read is the one that was saved, to the last bit, over everything a part has: each shape its file keeps,
//! read and written again, and each its features made, as it opens and rebuilt
//! whole, written both ways, then read and written again. The bytes hold every
//! pole, knot, weight, trim, flag and tolerance and what shares what, so the
//! same bytes are the same shape. Prints what differs and exits with 1, or how
//! much was compared.
//!
//! `cargo run --release -p cad-engine --example binary_check -- part.vola...`
use cad_engine::Engine;
use cad_features::Built;
use cad_occt::Shape;
use serde_json::json;

/// Written the first time: its bytes counted right.
fn written_here(shape: &Shape) -> Vec<u8> {
    let once = shape.to_binary_once().expect("written here");
    once.expect("as many bytes as were counted")
}

fn main() {
    let mut wrong = 0;
    for path in std::env::args().skip(1) {
        let mut compared = (0, 0);
        let mut same = |what: String, a: &[u8], b: &[u8]| {
            compared.0 += 1;
            compared.1 += a.len();
            if a != b {
                wrong += 1;
                println!("{path}: {what} differs ({} and {} bytes)", a.len(), b.len());
            }
        };
        let file = std::fs::read(&path).expect("a file");
        for (name, bytes) in cad_files::every_entry(&file).expect("a part's file") {
            if !name.ends_with(".bin") {
                continue;
            }
            let ours = Shape::from_binary(&bytes).expect("read here");
            let ours_written = ours.to_binary_by_occt().expect("written by OCCT");
            let here = written_here(&ours);
            same(format!("{name}, written"), &here, &ours_written);
            same(format!("{name}, read"), &here, &bytes);
        }
        let mut e = Engine::new(0);
        e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
        let mut ask = |method: &str, params| {
            let answer = e.handle(method, params);
            let answer = answer.unwrap_or_else(|err| panic!("{}", err.message)).0;
            let doc = e.docs.values().next().expect("the part");
            for (id, built) in &doc.results.built {
                let shapes: Vec<_> = match built.result.as_ref().map(|r| &**r) {
                    Ok(Built::Solid { bodies, tool, .. }) => {
                        let bodies = bodies.iter().filter(|b| b.changed_by == *id);
                        bodies.map(|b| &b.shape).chain(tool.iter()).collect()
                    }
                    Ok(Built::Sketch { wires: Some(w), .. }) => vec![w],
                    _ => vec![],
                };
                for s in shapes {
                    let here = written_here(&s.shape);
                    let occt = s.shape.to_binary_by_occt().expect("written by OCCT");
                    same(format!("{method}, feature {}", id.0), &here, &occt);
                    let again = Shape::from_binary(&here).expect("read here");
                    let what = format!("{method}, feature {}, read again", id.0);
                    same(what, &written_here(&again), &here);
                }
            }
            answer
        };
        let info = ask("doc.open", json!({ "path": path }));
        ask("doc.recompute", json!({ "doc": info["id"] }));
        println!(
            "{path}: {} shapes compared, {} bytes",
            compared.0, compared.1
        );
    }
    std::process::exit(i32::from(wrong > 0));
}
