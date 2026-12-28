//! What an edit costs those who show the part: a part opened and drawn, each
//! extrude's length raised a little on its own and rebuilt, then its bodies
//! asked for as the view asks for their meshes and as an assembly using it asks
//! for their shapes, each saying what it has: how long that takes, how many
//! bodies come and how many bytes.
//!
//! `cargo run --release -p cad-engine --example edit_view -- part.vola [every-nth]`
use cad_engine::Engine;
use cad_features::{End, Feature};
use cad_model::ObjectId;
use cad_occt::{Cancel, Shape};
use cad_topo::NamedShape;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::Instant;

/// The part's bodies' meshes, those of `have` left out: the keys of all, how
/// many came, and their bytes.
fn drawn(e: &mut Engine, doc: &Value, have: &[String]) -> (Vec<String>, usize, usize) {
    let (answer, attachments) = e
        .handle(
            "shape.tessellate",
            json!({
                "doc": doc, "object": "Part", "linear_deflection": 0.05,
                "angular_deflection": 12.0, "part": "result", "have": have,
            }),
        )
        .unwrap_or_else(|err| panic!("{}", err.message));
    let pieces = answer["pieces"].as_array().expect("pieces");
    let key = |p: &Value| p["key"].as_str().expect("a key").to_owned();
    (
        pieces.iter().map(key).collect(),
        pieces.iter().filter(|p| !p["faces"].is_null()).count(),
        attachments.iter().map(|(_, b)| b.len()).sum(),
    )
}

/// What came of each version of a body: its shape and its elements' names.
type Came = BTreeMap<String, Vec<u8>>;

/// The part's bodies' shapes, as [`drawn`]: the versions of all, and what came.
fn sent(e: &mut Engine, doc: &Value, have: &[String]) -> (Vec<String>, Came) {
    let (answer, attachments) = e
        .handle("part.result", json!({ "doc": doc, "have": have }))
        .unwrap_or_else(|err| panic!("{}", err.message));
    let bodies = answer["bodies"].as_array().expect("bodies");
    let version = |b: &Value| b["version"].as_str().expect("a version").to_owned();
    (
        bodies.iter().map(version).collect(),
        attachments.into_iter().map(|(m, b)| (m.name, b)).collect(),
    )
}

/// How long each edit's answer took (ms), how many bodies came, their bytes.
type Took = Vec<(f64, usize, usize)>;

fn say(what: &str, mut took: Took, all: usize) {
    took.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mean = |f: &dyn Fn(&(f64, usize, usize)) -> f64| {
        took.iter().map(f).sum::<f64>() / took.len().max(1) as f64
    };
    println!(
        "{what}: {} edits; half of them under {:.1} ms, the mean {:.1} ms; \
         {:.1} of {all} bodies and {:.2} MB sent an edit",
        took.len(),
        took.get(took.len() / 2).map_or(0.0, |x| x.0),
        mean(&|x| x.0),
        mean(&|x| x.1 as f64),
        mean(&|x| x.2 as f64 / 1e6),
    );
}

fn main() {
    let path = std::env::args().nth(1).expect("a file");
    let nth = std::env::args().nth(2).and_then(|t| t.parse().ok());
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    let (info, _) = e
        .handle("doc.open", json!({ "path": path }))
        .unwrap_or_else(|err| panic!("{}", err.message));
    let doc = info["id"].clone();
    let (mut have, all, _) = drawn(&mut e, &doc, &[]);
    let (mut held, mut assembly_has) = sent(&mut e, &doc, &[]);
    let cancel = Cancel::new();
    let d = e.docs.values().next().expect("the part");
    let edits: Vec<ObjectId> = d
        .model
        .doc
        .order()
        .iter()
        .copied()
        .filter(|id| {
            matches!(&d.model.doc.get(*id).expect("listed").data, Feature::Extrude(x)
                if matches!(x.end, End::Blind { .. }))
        })
        .collect();
    let (mut view, mut assembly): (Took, Took) = (vec![], vec![]);
    for id in edits.into_iter().step_by(nth.unwrap_or(1)) {
        let d = e.docs.values_mut().next().expect("the part");
        d.model.begin("edit").expect("nothing open");
        d.model
            .set(id, |o| {
                if let Feature::Extrude(x) = &mut o.data
                    && let End::Blind { length } = &mut x.end
                {
                    *length += 0.05 * length.signum();
                }
            })
            .expect("it is there");
        d.model.commit().expect("open");
        d.rebuild_with(&cancel, false);
        let t = Instant::now();
        let (keys, came, bytes) = drawn(&mut e, &doc, &have);
        view.push((t.elapsed().as_secs_f64() * 1e3, came, bytes));
        have = keys;
        let t = Instant::now();
        let (versions, came) = sent(&mut e, &doc, &held);
        let bytes = came.values().map(Vec::len).sum();
        // a shape and its names a body
        assembly.push((t.elapsed().as_secs_f64() * 1e3, came.len() / 2, bytes));
        held = versions;
        assembly_has.extend(came);
    }
    // what an assembly was sent of each body, some of it edits ago, is what it
    // would be sent now
    let (_, now) = sent(&mut e, &doc, &[]);
    let itself = |b: &[u8]| Shape::from_binary(b).expect("a shape").itself();
    let other = now.iter().filter(|(name, b)| {
        let had = &assembly_has[*name];
        had != *b && (!name.ends_with(".shape") || itself(had) != itself(b))
    });
    println!(
        "{} shapes and lists of names an assembly holds, {} not as the part has them",
        now.len(),
        other.count()
    );
    // the mesh kept of each body through the edits is the one it has made
    // anew: a Rebuild keeps no shape, so nothing kept is of one. Only where
    // that gives the body the shape it had: it solves its sketches again.
    let every = |e: &mut Engine| -> Vec<(NamedShape, Vec<Vec<u8>>)> {
        let d = e.docs.values().next().expect("the part");
        let last = d.model.doc.order().iter().rev();
        let bodies = last
            .filter_map(|id| d.results.ok(*id)?.bodies())
            .next()
            .expect("bodies")
            .clone();
        let (keys, _, _) = drawn(e, &doc, &[]);
        let one = |k: usize| {
            let others: Vec<&String> = (0..keys.len())
                .filter(|o| *o != k)
                .map(|o| &keys[o])
                .collect();
            let (_, attachments) = e
                .handle(
                    "shape.tessellate",
                    json!({
                        "doc": doc, "object": "Part", "linear_deflection": 0.05,
                        "angular_deflection": 12.0, "part": "result", "have": others,
                    }),
                )
                .unwrap_or_else(|err| panic!("{}", err.message));
            attachments.into_iter().map(|(_, b)| b).collect()
        };
        let meshes: Vec<_> = (0..keys.len()).map(one).collect();
        assert_eq!(bodies.len(), meshes.len());
        bodies.iter().map(|b| b.shape.clone()).zip(meshes).collect()
    };
    let kept = every(&mut e);
    let d = e.docs.values_mut().next().expect("the part");
    d.rebuild_with(&cancel, true);
    let anew = every(&mut e);
    let same: Vec<bool> = kept
        .iter()
        .zip(&anew)
        .map(|((a, _), (b, _))| a.shape.same_to_the_bit(&b.shape))
        .collect();
    let differ = |of: bool| {
        (kept.iter().zip(&anew).zip(&same))
            .filter(|(((_, a), (_, b)), same)| **same == of && a != b)
            .count()
    };
    println!(
        "{} bodies the same to the bit after a Rebuild, {} meshes of them differ; \
         {} others, {} meshes",
        same.iter().filter(|s| **s).count(),
        differ(true),
        same.iter().filter(|s| !**s).count(),
        differ(false),
    );
    say("to the view", view, all);
    say("to an assembly", assembly, all);
}
