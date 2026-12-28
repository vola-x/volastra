//! Where a surface tool's time goes on a big freeform face, on the app's
//! engine: the generated big part (`make
//! big-part`) read in, a skin (the fuselage's, a tube 840 mm long; a
//! wing's) offset and the offset dragged, its end extended, a copy of it
//! thickened, and the copy's end joined to the offset's by Loft, Boundary
//! and Velar; each build and the mesh the view asks after it (0.05 mm, 12
//! degrees) timed apart. A measurement: `cargo test --release -p
//! cad-engine --test skin_speed -- --ignored --nocapture`.

mod common;

use cad_engine::Engine;
use common::flows::*;
use common::*;
use serde_json::{Value, json};
use std::time::Instant;

fn mesh(e: &mut Engine, doc: cad_core::ids::DocId) -> f64 {
    let t = Instant::now();
    call(
        e,
        "shape.tessellate",
        json!({"doc": doc, "object": "Part", "linear_deflection": 0.05, "angular_deflection": 12.0}),
    );
    t.elapsed().as_secs_f64() * 1000.0
}

/// `spec` made, then changed to each of `then` (a drag's steps), each
/// build and mesh timed and said; the feature made.
fn run(
    e: &mut Engine,
    doc: cad_core::ids::DocId,
    what: &str,
    spec: impl Fn(f64) -> Value,
    first: f64,
    then: &[f64],
) -> Option<String> {
    let t = Instant::now();
    let r = call(
        e,
        "feature.create",
        json!({"doc": doc, "call": spec(first), "scope": "feature"}),
    );
    let build = t.elapsed().as_secs_f64() * 1000.0;
    if r["recompute"]["ok"] != true {
        eprintln!("{what}: fails: {}", r["recompute"]["failures"]);
        return None;
    }
    let f = r["feature"].as_str().unwrap().to_owned();
    let m = mesh(e, doc);
    eprintln!("{what}: built {build:.0} ms, meshed {m:.0} ms");
    for &x in then {
        let t = Instant::now();
        let r = call(
            e,
            "feature.update",
            json!({"doc": doc, "feature": f, "call": spec(x), "scope": "feature"}),
        );
        let build = t.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(r["recompute"]["ok"], true, "{}", r["recompute"]["failures"]);
        let m = mesh(e, doc);
        eprintln!("  a step to {x}: built {build:.0} ms, meshed {m:.0} ms");
    }
    Some(f)
}

/// Edge `k` (1-based) of the body `back` from the last, numbered on the
/// part.
fn part_edge(e: &Engine, doc: cad_core::ids::DocId, back: usize, k: u32) -> String {
    let all = e.docs[&doc].bodies_at_bar().unwrap();
    let list: Vec<_> = all.iter().collect();
    let at = list.len() - 1 - back;
    let before: usize = list[..at]
        .iter()
        .map(|b| b.shape.topology.edges.len())
        .sum();
    format!("Edge{}", before + k as usize)
}

/// The open edges (1-based) of the body `back` from the last, longest first.
fn open_edges(e: &Engine, doc: cad_core::ids::DocId, back: usize) -> Vec<u32> {
    let all = e.docs[&doc].bodies_at_bar().unwrap();
    let list: Vec<_> = all.iter().collect();
    let b = list[list.len() - 1 - back];
    let mut open = cad_occt::surfaces::open_edges(&b.shape.shape).unwrap();
    let size = |k: &u32| {
        let x = &b.shape.topology.edges[*k as usize - 1];
        (0..3).map(|i| (x.high[i] - x.low[i]).powi(2)).sum::<f64>()
    };
    open.sort_by(|a, b| size(b).total_cmp(&size(a)));
    open
}

/// The fuselage's skin (the part's largest freeform face, 840 by 135 mm)
/// and a wing's (183 by 490 mm, its trailing edge a crease inside the face:
/// OCCT meshed its offset for half a minute).
#[test]
#[ignore = "a measurement: run it by name"]
fn a_big_skins_tools_build_and_mesh() {
    measure("the fuselage's skin", |_| true);
    measure("a wing's skin", |ext| ext[2] < 30.0 && ext[1] > 400.0);
}

fn measure(name: &str, which: impl Fn([f64; 3]) -> bool) {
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
    // every body meshed once, as the view has them before any tool runs
    let first = mesh(&mut e, doc);
    eprintln!("the part meshed first: {first:.0} ms");
    // the largest face not on a plane, of those asked for
    let (face, size) = {
        let all = e.docs[&doc].bodies_at_bar().unwrap();
        let mut n = 0;
        let mut best = (0usize, 0.0f64);
        for b in all.iter() {
            for (k, f) in b.shape.topology.faces.iter().enumerate() {
                let ext: [f64; 3] = std::array::from_fn(|i| f.high[i] - f.low[i]);
                let d = ext.iter().map(|x| x * x).sum::<f64>().sqrt();
                if f.surface != 0 && which(ext) && d > best.1 {
                    best = (n + k + 1, d);
                }
            }
            n += b.shape.topology.faces.len();
        }
        (format!("Face{}", best.0), best.1)
    };
    eprintln!("{name}: {face}, {size:.0} mm across");
    let offset = |d: f64| json!({"tool": "feature.offset_surface", "version": 1, "inputs": {"faces": [{"object": "Part", "element": face}]}, "params": {"distance": d}});
    begin(&mut e, doc, "Offset Surface");
    if run(&mut e, doc, "Offset Surface", offset, 2.0, &[3.0, 4.0, 5.0]).is_none() {
        return;
    }
    commit(&mut e, doc);
    let m = mesh(&mut e, doc);
    eprintln!("  OK: meshed {m:.0} ms");
    // the offset's end carried on
    let end = part_edge(&e, doc, 0, open_edges(&e, doc, 0)[0]);
    begin(&mut e, doc, "Extend Surface");
    run(
        &mut e,
        doc,
        "Extend Surface",
        |d| json!({"tool": "feature.extend_surface", "version": 1, "inputs": {"edges": [{"object": "Part", "element": end}]}, "params": {"distance": d}, "options": {"extension": "same_surface"}}),
        10.0,
        &[15.0, 20.0],
    );
    abort(&mut e, doc);
    mesh(&mut e, doc);
    // a copy of the skin (an offset of 0), kept: the offset is the body
    // before it
    begin(&mut e, doc, "Copy");
    run(
        &mut e,
        doc,
        "A copy (Offset Surface, 0 mm)",
        offset,
        0.0,
        &[],
    )
    .unwrap();
    commit(&mut e, doc);
    mesh(&mut e, doc);
    let copy = bodies(&mut e, doc).last().unwrap().0.clone();
    for side in ["side1", "side2"] {
        begin(&mut e, doc, "Thicken");
        let made = run(
            &mut e,
            doc,
            &format!("Thicken ({side})"),
            |t| {
                tool_call(
                    "feature.thicken",
                    json!({ "bodies": [{"object": copy}] }),
                    json!({ "thickness": t }),
                    json!({"side": side, "thicken_op": "add", "thicken_merge": false}),
                )
            },
            2.0,
            &[2.5, 3.0],
        );
        abort(&mut e, doc);
        mesh(&mut e, doc);
        if made.is_some() {
            break;
        }
    }
    // the copy's ring at one end and the offset's beside it, joined
    let (ring, outer) = {
        let (a, b) = (open_edges(&e, doc, 0), open_edges(&e, doc, 1));
        let low = |back: usize, list: &[u32]| {
            let all = e.docs[&doc].bodies_at_bar().unwrap();
            let v: Vec<_> = all.iter().collect();
            let body = v[v.len() - 1 - back];
            *list
                .iter()
                .min_by(|x, y| {
                    let lx = body.shape.topology.edges[**x as usize - 1].low[0];
                    let ly = body.shape.topology.edges[**y as usize - 1].low[0];
                    lx.total_cmp(&ly)
                })
                .unwrap()
        };
        (
            part_edge(&e, doc, 0, low(0, &a)),
            part_edge(&e, doc, 1, low(1, &b)),
        )
    };
    let curve = |edge: &str| json!({"object": "Part", "element": edge});
    let joins = [
        (
            "Loft",
            json!({"tool": "feature.loft", "version": 1, "inputs": {"profiles": section_picks(&json!([
                {"from": "curve", "contact": "contact", "curve": curve(&ring)},
                {"from": "curve", "contact": "contact", "curve": curve(&outer)}]))},
                "options": {"start_tension": "1", "end_tension": "1", "result": "surface"}}),
        ),
        (
            "Boundary",
            json!({"tool": "feature.boundary", "version": 1, "inputs": {"first": row_picks(&json!([{"curve": curve(&ring)}, {"curve": curve(&outer)}]))}}),
        ),
        (
            "Velar",
            json!({"tool": "feature.velar", "version": 1, "inputs": {"edges": edge_picks(&json!([{"edge": curve(&ring)}, {"edge": curve(&outer)}]))}}),
        ),
    ];
    for (what, spec) in joins {
        begin(&mut e, doc, what);
        run(&mut e, doc, what, |_| spec.clone(), 0.0, &[]);
        abort(&mut e, doc);
        mesh(&mut e, doc);
    }
}
