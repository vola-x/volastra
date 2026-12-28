//! What a long session in Free mode holds: 200 OKs in a
//! row on a body of a few megabytes, each a Move that folds into the Base
//! and keeps the body as a new blob. The undo log keeps its steps within
//! its budget (a Base's weight counts the blobs each version added), and
//! the blobs and parsed bodies no step names any longer are let go of: what the store holds
//! stays within the budget and one body, and the engine's memory grows by
//! a bounded amount, not by a body an OK.
//!
//! Bounded on purpose (a run that died by signal 9 ran out of memory: make
//! the input smaller, never run it again as it was): a generated plate of
//! 1,296 holes, about 2 MB a blob, and an undo budget of 24 MB, so the store
//! is trimmed from the twelfth OK or so on. Alone in its binary, so the
//! process's memory is this test's.

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_model::Options;
use cad_protocol::sketch::Geometry;
use common::flows::*;
use common::*;
use serde_json::json;
use std::time::Instant;

/// The undo budget: small, so 200 OKs pass it many times over.
const BUDGET: usize = 24 << 20;

/// A plate of `n` by `n` holes, one body.
fn plate(e: &mut Engine, doc: DocId, n: usize) {
    let sketch = rectangle(e, doc, 0.0, 0.0, 10.0 * n as f64, 10.0 * n as f64);
    let ops: Vec<_> = (0..n * n)
        .map(|k| {
            let c = [5.0 + 10.0 * (k % n) as f64, 5.0 + 10.0 * (k / n) as f64];
            json!({"op": "add_geometry", "geometry": Geometry::Circle {center: c, radius: 3.0}})
        })
        .collect();
    call(
        e,
        "sketch.apply",
        json!({"doc": doc, "sketch": sketch, "name": "Holes", "ops": ops}),
    );
    let r = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": 4.0}, "options": {"end": "blind", "operation": "add", "merge": false}}}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
}

/// This process's resident memory, bytes (`ps`, on macOS and Linux).
fn resident() -> Option<u64> {
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    let kb: u64 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
    Some(kb * 1024)
}

#[test]
fn two_hundred_oks_in_free_mode_hold_a_bounded_store() {
    let options = Options {
        undo_budget: BUDGET,
        ..Options::default()
    };
    let mut e = Engine::with_options(0, options);
    let doc = part(&mut e, "Plate");
    plate(&mut e, doc, 36);
    call(&mut e, "part.collapse", json!({"doc": doc}));
    call(&mut e, "part.set_mode", json!({"doc": doc, "mode": "free"}));
    let body = bodies(&mut e, doc)[0].0.clone();
    let blob = e.docs[&doc].imports.held();
    assert!(
        blob > 1 << 20,
        "a body of megabytes: its blob is {blob} bytes"
    );
    let before = resident();
    let mut most = 0u64;
    let mut took = vec![];
    for k in 0..200 {
        let start = Instant::now();
        begin(&mut e, doc, "Move/Copy");
        let r = call(
            &mut e,
            "feature.create",
            json!({"doc": doc, "call": move_call(json!([{"object": body}]), &json!({"how": "translate", "translate": [1.0, 0.0, 0.0]}))}),
        );
        assert_eq!(r["recompute"]["ok"], true, "OK {k}: {r}");
        commit(&mut e, doc);
        took.push(start.elapsed().as_secs_f64() * 1000.0);
        let held = e.docs[&doc].imports.held();
        most = most.max(held);
        // within the budget, the body the newest step holds whatever it
        // weighs, and the one it replaced
        assert!(
            held <= BUDGET as u64 + 2 * blob + blob / 4,
            "OK {k}: the store holds {held} bytes, the budget {BUDGET}, a blob {blob}"
        );
    }
    let after = resident();
    // every OK folded: the Base and the Curves alone, the body 200 mm on
    let t = tree(&mut e, doc);
    let features = t["part"]["features"].as_array().unwrap();
    let names: Vec<_> = features
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Base", "Curves"], "{}", t["part"]["features"]);
    let x = |e: &Engine| {
        let all = e.docs[&doc].bodies_at_bar().unwrap();
        all.iter()
            .next()
            .unwrap()
            .shape
            .shape
            .bound_box()
            .unwrap()
            .0[0]
    };
    assert!((x(&e) - 200.0).abs() < 1e-6, "{}", x(&e));
    // the steps the budget kept still undo and redo
    for _ in 0..5 {
        call(&mut e, "doc.undo", json!({"doc": doc}));
    }
    assert!((x(&e) - 195.0).abs() < 1e-6, "{}", x(&e));
    call(&mut e, "doc.redo", json!({"doc": doc}));
    assert!((x(&e) - 196.0).abs() < 1e-6, "{}", x(&e));
    // the last OKs as quick as the first: a moved body's place was a chain
    // one longer at every move, the 150th OK ten times the first's
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let (first, last) = (mean(&took[..20]), mean(&took[180..]));
    eprintln!(
        "a blob {:.1} MB; the store at most {:.1} MB (budget {} MB); an OK {first:.1} ms at first, {last:.1} ms at the last",
        blob as f64 / 1e6,
        most as f64 / 1e6,
        BUDGET >> 20,
    );
    assert!(
        last < 3.0 * first + 5.0,
        "an OK took {first:.1} ms at first and {last:.1} ms at the last"
    );
    if let (Some(b), Some(a)) = (before, after) {
        let grew = a.saturating_sub(b);
        eprintln!(
            "resident {:.0} MB before the OKs, {:.0} MB after, {:.0} MB more",
            b as f64 / 1e6,
            a as f64 / 1e6,
            grew as f64 / 1e6,
        );
        // 200 bodies kept would be 200 blobs and as many parsed shapes, over
        // a gigabyte; what is kept is the budget's worth, the results a
        // rebuild keeps and the allocator's pools (measured: 110 MB more
        // after 200, level from there to 1,500 but for one step of 70 MB)
        assert!(
            grew < 200 * blob / 2,
            "the engine grew {grew} bytes over 200 OKs, a blob {blob}"
        );
    }
}
