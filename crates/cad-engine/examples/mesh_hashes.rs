//! Every shape a part's features made meshed as the view draws it, by a hash
//! of its triangles, normals, edges and corners, to the last bit, at three
//! tolerances and as FreeCAD meshes it: two builds that print the same lines
//! draw the same. What a change to meshing is held to, as
//! `shape_hashes` holds the shapes. Says how long it took too, the longest first.
//!
//! Each shape is meshed from nothing. With `kept`, taking the triangles of the
//! faces that did not change since the shapes before it
//! (`cad_occt::forget_faces`), as an edit in the app does: the same lines
//! are to come out. With `stopped`, each is meshed first with a stop a quarter, a
//! half and three quarters of the way, as a preview is when the drag goes on:
//! nothing half made is to be left for the next mesh. With `edited 5`, every
//! fifth feature is left out and put back and every fifth extrude made longer
//! and put back, what each step changed meshed as in the app, then again with
//! nothing kept: it says how many differ, how long both took and how much was
//! kept.
//!
//! `cargo run --release -p cad-engine --example mesh_hashes -- part.vola [kept|stopped|edited [nth]] > before.txt`
use cad_engine::Engine;
use cad_features::{Built, End, Feature};
use cad_occt::{Cancel, MeshParams, Shape, Tessellation, tessellate_bodies};
use serde_json::json;
use std::time::Instant;

/// A mesh by its triangles and a hash of all it is.
fn told(made: &cad_occt::Result<Tessellation>) -> String {
    let m = match made {
        Ok(m) => m,
        Err(e) => return format!("failed {e}"),
    };
    let bytes = format!(
        "{:?} {:?} {:?} {:?} {:?} {:?}",
        m.face_corners, m.edge_points, m.bbox, m.mended, m.splined, m.stitched
    );
    let mut h = xxhash_rust::xxh3::Xxh3::new();
    h.update(bytes.as_bytes());
    for list in [
        &m.positions,
        &m.normals,
        &m.edge_positions,
        &m.vertex_positions,
    ] {
        for x in list {
            h.update(&x.to_bits().to_le_bytes());
        }
    }
    format!("{} {:016x}", m.triangles(), h.digest())
}

/// Every `nth` feature left out and put back, and every `nth` blind extrude made
/// a little longer and put back, the bodies each step changed meshed as the
/// view asks for them, faces of the meshes before kept. Then each of those
/// bodies meshed again, nothing kept: the same meshes are to come out.
fn edited(doc: &mut cad_engine::Doc, nth: usize) {
    let cancel = Cancel::new();
    let params = cad_features::drawing_params(0.05);
    let (mut seen, mut most): (Vec<(Shape, String, f64)>, usize) = (vec![], 0);
    let mut look = |doc: &cad_engine::Doc| {
        let last = doc.model.doc.order().iter().rev();
        let Some(bodies) = last.filter_map(|id| doc.results.ok(*id)?.bodies()).next() else {
            return;
        };
        for b in bodies.iter() {
            if seen.iter().any(|(s, ..)| s.shares(&b.shape.shape)) {
                continue;
            }
            let t = Instant::now();
            let made = tessellate_bodies(&[&b.shape.shape], &params, &cancel);
            let ms = t.elapsed().as_secs_f64() * 1e3;
            seen.push((b.shape.shape.clone(), told(&made[0]), ms));
        }
        most = most.max(cad_occt::kept_faces());
    };
    cad_occt::forget_faces();
    look(doc);
    let first = cad_occt::kept_faces();
    let order: Vec<_> = doc.model.doc.order().to_vec();
    for longer in [false, true] {
        let can = |id: &&cad_model::ObjectId| match &doc.model.doc.get(**id).expect("listed").data {
            Feature::Extrude(x) => !longer || matches!(x.end, End::Blind { .. }),
            Feature::Sketch(_) => false,
            _ => !longer,
        };
        let which: Vec<_> = order.iter().filter(can).copied().step_by(nth).collect();
        for id in which {
            doc.model.begin("edit").expect("nothing open");
            let edit = |o: &mut cad_model::Object<Feature>| match &mut o.data {
                Feature::Extrude(x) if longer => {
                    if let End::Blind { length } = &mut x.end {
                        *length += 0.05 * length.signum();
                    }
                }
                _ => o.suppressed = !o.suppressed,
            };
            doc.model.set(id, edit).expect("it is there");
            doc.model.commit().expect("open");
            doc.rebuild_with(&cancel, false);
            look(doc);
            doc.model.undo().expect("a step");
            doc.rebuild_with(&cancel, false);
            look(doc);
        }
    }
    let (mut other, mut kept, mut afresh) = (0, 0.0, 0.0);
    for (shape, before, ms) in &seen {
        cad_occt::forget_faces();
        let t = Instant::now();
        let made = tessellate_bodies(&[shape], &params, &cancel);
        afresh += t.elapsed().as_secs_f64() * 1e3;
        kept += ms;
        other += (told(&made[0]) != *before) as usize;
    }
    println!(
        "{} bodies meshed, {other} other when nothing is kept: {:.2} s with faces kept, {:.2} s \
         without; {:.1} MB kept once open, {:.1} at most",
        seen.len(),
        kept / 1e3,
        afresh / 1e3,
        first as f64 / 1e6,
        most as f64 / 1e6,
    );
}

fn main() {
    let path = std::env::args().nth(1).expect("a part");
    let how = std::env::args().nth(2).unwrap_or_default();
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    e.handle("doc.open", json!({ "path": path }))
        .unwrap_or_else(|err| panic!("{}", err.message));
    if how == "edited" {
        let nth = std::env::args().nth(3).and_then(|n| n.parse().ok());
        return edited(
            e.docs.values_mut().next().expect("the part"),
            nth.unwrap_or(1),
        );
    }
    let doc = e.docs.values().next().expect("the part");
    let cancel = Cancel::new();
    let mut stopped = 0;
    let mut took = vec![];
    // each shape the file keeps, as its feature left it
    for (id, built) in &doc.results.built {
        let Ok(Built::Solid { bodies, .. }) = built.result.as_ref().map(|r| &**r) else {
            continue;
        };
        for b in bodies.iter().filter(|b| b.changed_by == *id) {
            let mut said = vec![];
            for params in [
                cad_features::drawing_params(0.05),
                cad_features::drawing_params(0.3),
                cad_features::drawing_params(2.0),
                MeshParams::as_freecad(0.3),
            ] {
                if how != "kept" {
                    cad_occt::forget_faces();
                }
                if how == "stopped" {
                    let asked = Cancel::new();
                    let whole = tessellate_bodies(&[&b.shape.shape], &params, &asked);
                    let asks = if whole[0].is_ok() { asked.checks() } else { 0 };
                    cad_occt::forget_faces();
                    for quarter in 1..4 {
                        let stop = Cancel::new();
                        stop.cancel_after(asks * quarter / 4 + 1);
                        stopped += tessellate_bodies(&[&b.shape.shape], &params, &stop)[0].is_err()
                            as usize;
                    }
                }
                let t = Instant::now();
                let made = tessellate_bodies(&[&b.shape.shape], &params, &cancel);
                said.push(told(&made[0]));
                took.push((t.elapsed().as_secs_f64() * 1e3, id.0, b.id.0));
            }
            println!("{} body {} {}", id.0, b.id.0, said.join(" "));
        }
    }
    let all: f64 = took.iter().map(|t| t.0).sum();
    took.sort_by(|a, b| b.0.total_cmp(&a.0));
    eprintln!("meshed in {:.2} s, {} meshes", all / 1e3, took.len());
    if how == "stopped" {
        eprintln!("{stopped} meshes stopped");
    }
    for (ms, id, body) in took.iter().take(5) {
        eprintln!("  {ms:.0} ms  {id} body {body}");
    }
}
