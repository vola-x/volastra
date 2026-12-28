//! Where a drawing's time goes on the app's engine: the generated big
//! part (`make big-part`) read in, each view projected in-process with
//! the bridge's own timing (the cuts, HLR, reading its pieces, the
//! vertices). A measurement: `cargo test --release -p cad-engine --test
//! drawing_speed -- --ignored --nocapture`.

mod common;

use cad_engine::Engine;
use common::*;
use serde_json::json;
use std::time::Instant;

#[test]
#[ignore = "a measurement: run it by name"]
fn where_a_big_parts_views_spend_their_time() {
    let big =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/big-part.step");
    if !big.is_file() {
        eprintln!("no big part: make big-part");
        return;
    }
    let mut e = Engine::new(0);
    let doc = part(&mut e, "Big");
    call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.import", "version": 1, "options": {"file": big}}}),
    );
    let bodies: Vec<cad_occt::Shape> = e.docs[&doc]
        .bodies_at_bar()
        .unwrap()
        .iter()
        .map(|b| b.shape.shape.clone())
        .collect();
    let refs: Vec<&cad_occt::Shape> = bodies.iter().collect();
    eprintln!("{} bodies", refs.len());
    let s3 = 0.577_350_269_189_625_8;
    for (name, t, r, cut) in [
        ("front", [0.0, -1.0, 0.0], [1.0, 0.0, 0.0], false),
        ("top", [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], false),
        (
            "iso",
            [s3, -s3, s3],
            [
                std::f64::consts::FRAC_1_SQRT_2,
                std::f64::consts::FRAC_1_SQRT_2,
                0.0,
            ],
            false,
        ),
        ("section", [0.0, -1.0, 0.0], [1.0, 0.0, 0.0], true),
    ] {
        let planes = if cut {
            vec![cad_occt::hlr::Plane {
                origin: [0.0; 3],
                normal: [0.0, -1.0, 0.0],
            }]
        } else {
            vec![]
        };
        // the best of three: the machine has other work
        let mut best = None;
        let mut fastest = f64::INFINITY;
        for _ in 0..3 {
            let at = Instant::now();
            let p = cad_occt::hlr::project(&refs, t, r, &planes).unwrap();
            let took = at.elapsed().as_secs_f64();
            if took < fastest {
                fastest = took;
                best = Some(p);
            }
        }
        let p = best.unwrap();
        eprintln!(
            "{name:<8} {:>7.0} ms: cut {:.0}, hlr {:.0} (its data {:.0}, {} threads), pieces {:.0}, points {:.0}; {} curves",
            fastest * 1e3,
            p.timing.cut,
            p.timing.hlr,
            p.timing.update,
            p.timing.shares,
            p.timing.walk,
            p.timing.points,
            p.curves.len()
        );
    }
}
