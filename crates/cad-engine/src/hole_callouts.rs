//! What a drawing says of the holes a Hole feature made: their size, depth,
//! counterbore or countersink and thread as the feature has them, and how many
//! there are, the copies a pattern or a mirror made of them with them.
//!
//! The sizes are the feature's, never measured. The count is of what the part
//! has: a copy that fell off the plate is not there to be drilled. Which faces
//! are a hole's is read from their names, through the features that copied them
//! ([`cad_topo::Origins`]).

use crate::configurations::BuiltAs;
use crate::part::Upto;
use cad_features::{Feature, Hole, HoleEnd, HoleKind, hole_sizes, thread};
use cad_model::{Document, ObjectId};
use cad_occt::FaceInfo;
use cad_protocol::methods::drawing as pd;
use cad_topo::{Kind, NamedShape};
use std::collections::{BTreeMap, HashMap};

/// OCCT's surface types, as [`FaceInfo::surface`] says them.
const CYLINDER: u8 = 1;
const CONE: u8 = 2;

/// The holes of a part as `built` has it, a body's of one feature together.
pub(crate) fn holes_as(doc: &Document<Feature>, built: &BuiltAs) -> Vec<pd::PublishedHole> {
    let hole = |f: u64| match doc.get(ObjectId(f)).map(|o| &o.data) {
        Some(Feature::Hole(h)) => Some(h),
        _ => None,
    };
    if !doc.order().iter().any(|id| hole(id.0).is_some()) {
        return vec![];
    }
    let mut origins = crate::opens::origins_as(doc, built);
    let mut out = vec![];
    for b in crate::part::fold(doc, built, Upto::Bar).iter() {
        // its round faces, by the hole they came from
        let mut of: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
        for (i, info) in b.shape.topology.faces.iter().enumerate() {
            if matches!(info.surface, CYLINDER | CONE)
                && let Some(face) = b.shape.faces.get(i)
            {
                let made = origins.of(&b.shape, face).feature;
                if hole(made).is_some() {
                    of.entry(made).or_default().push(i);
                }
            }
        }
        for (f, faces) in of {
            let infos = faces.iter().map(|i| &b.shape.topology.faces[*i]);
            let Some(callout) = hole(f).and_then(|h| callout(h, infos)) else {
                continue;
            };
            out.push(pd::PublishedHole {
                body: b.id.0,
                faces: faces.iter().map(|i| b.shape.faces[*i].id.hex()).collect(),
                callout,
            });
        }
    }
    out
}

/// What is said of hole `h`, whose faces on a body are `faces`; none for a
/// size that is no thread's.
fn callout<'a>(h: &Hole, faces: impl Iterator<Item = &'a FaceInfo>) -> Option<pd::HoleCallout> {
    let s = hole_sizes(h.kind, &h.size, h.fit).ok()?;
    let depth = match h.end {
        HoleEnd::Blind { depth } => Some(depth),
        HoleEnd::ThroughAll => None,
    };
    let walls: Vec<&FaceInfo> = faces
        .filter(|f| f.surface == CYLINDER && (2.0 * f.radius - s.diameter).abs() < 1e-4)
        .collect();
    Some(pd::HoleCallout {
        count: count(&walls, depth).max(1),
        diameter: s.diameter,
        depth,
        thread: (h.kind == HoleKind::Tapped)
            .then(|| thread(&h.size))
            .flatten()
            .map(|t| pd::HoleThread {
                diameter: t.diameter,
                pitch: t.pitch,
            }),
        cut: s.cut.map(|(diameter, depth, angle)| match h.kind {
            HoleKind::Counterbore => pd::HoleCut::Counterbore { diameter, depth },
            _ => pd::HoleCut::Countersink { diameter, angle },
        }),
    })
}

/// How many holes `walls` are of: a wall in pieces (a slot across it, two
/// plates of one body) is one hole's. Two holes may share an axis, drilled from
/// each side; no piece of one is further from its start than it is deep.
fn count(walls: &[&FaceInfo], depth: Option<f64>) -> u32 {
    // rounded off from values a part is likely to have, so that two pieces of
    // one wall never fall to either side of a step
    let step = |v: f64| (v * 1e3 + 0.137).round() as i64;
    let mut axes: HashMap<[i64; 6], Vec<[f64; 2]>> = HashMap::new();
    for w in walls {
        let flip = w.direction.iter().find(|v| v.abs() > 1e-9) < Some(&0.0);
        let d = w.direction.map(|v| if flip { -v } else { v });
        let dot = |p: [f64; 3]| p[0] * d[0] + p[1] * d[1] + p[2] * d[2];
        let along = dot(w.location);
        let foot: [f64; 3] = std::array::from_fn(|k| w.location[k] - along * d[k]);
        axes.entry(std::array::from_fn(|k| {
            step(if k < 3 { foot[k] } else { d[k - 3] })
        }))
        .or_default()
        .push(reach(w, d));
    }
    let Some(depth) = depth else {
        return axes.len() as u32;
    };
    axes.into_values()
        .map(|mut pieces| {
            pieces.sort_by(|a, b| a[0].total_cmp(&b[0]));
            let mut holes = 0;
            let mut start = f64::NEG_INFINITY;
            for [low, high] in pieces {
                if high > start + depth + 1e-3 {
                    holes += 1;
                    start = low;
                }
            }
            holes
        })
        .sum()
}

/// Where a cylinder is along its axis `d`, from its box: along the axis the
/// box is nearest square to, less what its radius adds there.
fn reach(w: &FaceInfo, d: [f64; 3]) -> [f64; 2] {
    let k = (0..3).fold(0, |m, k| if d[k].abs() > d[m].abs() { k } else { m });
    let middle: [f64; 3] = std::array::from_fn(|k| (w.low[k] + w.high[k]) / 2.0);
    let round = w.radius * (1.0 - d[k] * d[k]).max(0.0).sqrt();
    let half = ((w.high[k] - w.low[k]) / 2.0 - round).max(0.0) / d[k].abs().max(1e-9);
    let at = middle[0] * d[0] + middle[1] * d[1] + middle[2] * d[2];
    [at - half, at + half]
}

/// The face element `local` of `kind` is, or those an edge is between,
/// counted from 1.
fn faces_at(shape: &NamedShape, kind: Kind, local: u32) -> Vec<u32> {
    match kind {
        Kind::Face => vec![local],
        Kind::Edge => shape.topology.faces_of_edge(local).to_vec(),
        Kind::Vertex => vec![],
    }
}

/// Whether element `local` of `kind` can be on a hole: a round face or an
/// edge of one.
pub(crate) fn round(shape: &NamedShape, kind: Kind, local: u32) -> bool {
    (faces_at(shape, kind, local).into_iter())
        .filter_map(|f| shape.topology.faces.get((f as usize).checked_sub(1)?))
        .any(|f| matches!(f.surface, CYLINDER | CONE))
}

/// What is said of the hole element `local` of `kind` of body `body` is on: a
/// wall of it, or an edge of one.
pub(crate) fn on(
    holes: &[pd::PublishedHole],
    body: u64,
    shape: &NamedShape,
    kind: Kind,
    local: u32,
) -> Option<pd::HoleCallout> {
    if !holes.iter().any(|h| h.body == body) {
        return None;
    }
    faces_at(shape, kind, local).into_iter().find_map(|f| {
        let id = shape.element(Kind::Face, f)?.id.hex();
        holes
            .iter()
            .find(|h| h.body == body && h.faces.contains(&id))
            .map(|h| h.callout.clone())
    })
}
