//! A mass re-match: a plate with a grid of holes and a reference to every
//! element of it; then the holes drawn again as new curves, so every hole's
//! element has a new id, and every reference resolved in one pass
//! ([`cad_topo::resolve_all`]): the plate's by its id, the holes' by geometry.

use crate::script::{Case, Scripted};
use crate::{Time, timed};
use cad_topo::{Kind, Reference, Verdict, resolve_all};
use serde_json::json;
use std::time::Instant;

/// The plate's script: `n` x `n` holes of radius 1 on a 4 mm grid, the
/// holes' curves tagged from `first` (drawn again: other tags).
pub fn plate(n: usize, first: u64) -> Case {
    let w = 4.0 * n as f64 + 4.0;
    let mut curves = vec![];
    let p = [[0.0, 0.0], [w, 0.0], [w, w], [0.0, w]];
    for i in 0..4 {
        curves.push(json!({"tag": 1 + i as u64, "line": [p[i], p[(i + 1) % 4]]}));
    }
    let mut tag = first;
    for i in 0..n {
        for j in 0..n {
            curves.push(
                json!({"tag": tag, "circle": [[4.0 + 4.0 * i as f64, 4.0 + 4.0 * j as f64], 1.0]}),
            );
            tag += 1;
        }
    }
    serde_json::from_value(json!({
        "name": format!("plate {n}x{n}"),
        "states": [{"features": [
            {"id": "s1", "type": "sketch", "plane": {"origin": [0, 0, 0], "x": [1, 0, 0], "normal": [0, 0, 1]}, "curves": curves},
            {"id": "e1", "type": "extrude", "profile": "s1", "end": {"blind": 3.0}}
        ]}]
    }))
    .expect("a plate's script")
}

/// What a mass re-match found and how long it took.
#[derive(Clone, Debug)]
pub struct Rematch {
    pub elements: usize,
    pub kept: usize,
    pub found: usize,
    /// Followed, ambiguous, lost or changed: none expected.
    pub other: usize,
    /// Resolved to an element other than the one in the same place: none.
    pub wrong: usize,
    pub build_ns: u64,
    pub time: Time,
}

/// The re-match on an `n` x `n` plate, timed.
pub fn run(n: usize) -> Rematch {
    let mut part = Scripted::new();
    let t0 = Instant::now();
    part.apply(&plate(n, 100).states[0].features)
        .expect("the plate builds");
    let build_ns = t0.elapsed().as_nanos() as u64;
    let before = part.bodies().0[0].shape.clone();
    let refs: Vec<Reference> = Kind::ALL
        .iter()
        .flat_map(|&k| (1..=before.elements(k).len() as u32).map(move |i| (k, i)))
        .map(|(k, i)| Reference::to(&before, k, i).expect("an element"))
        .collect();
    // the holes drawn again: new curves, every hole element a new id
    part.apply(&plate(n, 1_000_000).states[0].features)
        .expect("drawn again");
    let after = part.bodies().0[0].shape.clone();
    let verdicts = resolve_all(&refs, &after);
    let (mut kept, mut found, mut other, mut wrong) = (0, 0, 0, 0);
    for (r, v) in refs.iter().zip(&verdicts) {
        match v {
            Verdict::Kept(i) | Verdict::Found(i) => {
                if matches!(v, Verdict::Kept(_)) {
                    kept += 1;
                } else {
                    found += 1;
                }
                // the same place: its signature's points where they were
                let s = cad_topo::signature(&after, r.kind, *i).expect("there");
                let close = r
                    .signature
                    .points
                    .iter()
                    .zip(&s.points)
                    .all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-6));
                if !close {
                    wrong += 1;
                }
            }
            _ => other += 1,
        }
    }
    // the pass alone, on a shape whose index is new each time
    let time = timed(
        || {},
        || {
            let fresh = cad_topo::NamedShape::from_parts(
                after.shape.clone(),
                after.faces.clone(),
                after.edges.clone(),
                after.vertices.clone(),
                (*after.derivation).clone(),
            )
            .expect("the same shape");
            let _ = resolve_all(&refs, &fresh);
        },
    );
    Rematch {
        elements: refs.len(),
        kept,
        found,
        other,
        wrong,
        build_ns,
        time,
    }
}
