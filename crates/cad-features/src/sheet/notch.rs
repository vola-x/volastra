//! Bend Notch: a small V cut into the outline where a bend's line meets the edge of the flat,
//! centred on the line, so the brake's operator lines the bend up with no line marked on the
//! part. A feature of the part, not of the file written: drawn in the flat, as Corner
//! Relief's shapes are, and wrapped onto the folded part by `cut_flat`, so the model is what
//! comes off the laser.
//!
//! Three shapes, each `size` in from the edge: a V square at its point, `2 size`
//! across where it meets the edge; a square, `size` a side; a round, a half circle of radius
//! `size`. Only the ends on the flat's outside edge are notched, a relief's slot among them:
//! one where a hole cuts the line is no edge the operator sees.

use super::base::{Cv, closed_wire};
use super::normal_cut::{Cuts, cut_flat};
use super::unfold::{bend_of, root_outline};
use super::{BendRules, dot, norm, scaled, sub, unit};
use crate::bodies::{Bodies, Body};
use crate::profile::faces_of;
use crate::resolve::{Cx, faces_of_body};
use crate::sketch::Plane;
use crate::target::{Target, refused};
use cad_model::{BuildError, ObjectId};
use cad_occt::{Cancel, Kind, Shape};
use cad_topo::{IdHasher, NamedShape};
use cad_words::features::sheet_notch as words;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// A notch's shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotchShape {
    /// Square at its point, `size` in, `2 size` across at the edge.
    #[default]
    V,
    /// A square `size` a side.
    Square,
    /// A half circle of radius `size`.
    Round,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BendNotch {
    pub base: ObjectId,
    /// A round face of each bend to notch; with `all`, any face of the body.
    pub bends: Vec<Target>,
    /// Every bend of the body picked, its bends then not each picked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all: bool,
    #[serde(default)]
    pub shape: NotchShape,
    /// How far in from the edge, mm.
    pub depth: f64,
    /// The rules of bends that have their own, as they stood at the last change: where
    /// a bend's line lies in the flat depends on them (`BendRules`).
    #[serde(default, skip_serializing_if = "BendRules::is_empty")]
    pub own: BendRules,
}

/// A notch unless typed, mm.
pub const NOTCH_DEPTH: f64 = 1.0;

fn refuse(summary: impl Into<cad_words::Text>, message: impl Into<cad_words::Text>) -> BuildError {
    BuildError::new(summary, message)
}

/// Notches each bend picked at the ends of its line.
pub fn bend_notch(
    feature: u64,
    x: &BendNotch,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    if !x.depth.is_finite() || x.depth <= 0.0 {
        return Err(refuse(words::NO_DEPTH, words::A_NOTCHS_DEPTH_MUST_BE_MORE));
    }
    if x.bends.is_empty() {
        return Err(refuse(words::NO_BENDS, words::PICK_THE_BENDS_TO_NOTCH));
    }
    let (picks, body, found) = faces_of_body(cx, &x.bends, words::THE_FACE_IT_NOTCHES);
    if let Some(e) = refused(&picks) {
        return Err(e);
    }
    let body = body.ok_or_else(|| {
        refuse(
            words::MISSING_GEOMETRY,
            words::SOMETHING_IT_WAS_GIVEN_IS_GONE,
        )
    })?;
    let Some(sheet) = body.sheet.as_deref() else {
        return Err(refuse(
            words::NOT_SHEET_METAL,
            words::BEND_NOTCH_WORKS_ON_A_SHEET,
        ));
    };
    let t = &body.shape.topology;
    let mut wanted: Vec<u64> = vec![];
    if !x.all {
        for (_, face) in &found {
            let Some(b) = bend_of(sheet, &t.faces[*face as usize - 1]) else {
                return Err(refuse(words::NOT_A_BEND, words::PICK_A_BENDS_ROUND_FACE_OR));
            };
            if !wanted.contains(&b.id) {
                wanted.push(b.id);
            }
        }
    }
    let flat = root_outline(body, &|b| x.own.get(&b).cloned(), cancel).map_err(|e| {
        refuse(
            words::DOES_NOT_LIE_FLAT,
            words::its_bends_lines_come_from_its(e.text()),
        )
    })?;
    // the flat's outside edge: of the outline's loops, the one reaching furthest
    let outside = outside_edges(&flat.wires)?;
    let n = flat.normal;
    let mut notches: Vec<([f64; 3], [f64; 3])> = vec![];
    for line in &flat.bends {
        if !x.all && !wanted.contains(&line.bend) {
            continue;
        }
        let Some(way) = unit(sub(line.to, line.from)) else {
            continue;
        };
        for (end, inward) in [(line.from, way), (line.to, scaled(way, -1.0))] {
            let on = outside.iter().any(|e| {
                e.distances_of(&[end])
                    .is_ok_and(|d| d.first().is_some_and(|d| *d < 1e-6))
            });
            if on {
                notches.push((end, inward));
            }
        }
    }
    if notches.is_empty() {
        return Err(refuse(
            words::NO_ENDS,
            words::NONE_OF_THOSE_BENDS_LINES_REACHES,
        ));
    }
    let mut outlines: Vec<Outline> = vec![];
    for (k, (end, inward)) in notches.iter().enumerate() {
        // a square V, its point `depth` in, run on as far again past the edge so it cuts
        // clean through whatever way the edge runs there
        let (d, past) = (x.depth, x.depth);
        let plane = Plane {
            origin: *end,
            x_axis: *inward,
            y_axis: super::cross(n, *inward),
            normal: n,
        };
        let curves = match x.shape {
            NotchShape::V => vec![
                Cv::Line([d, 0.0], [-past, d + past]),
                Cv::Line([-past, d + past], [-past, -(d + past)]),
                Cv::Line([-past, -(d + past)], [d, 0.0]),
            ],
            NotchShape::Square => {
                let h = d / 2.0;
                vec![
                    Cv::Line([-past, -h], [d, -h]),
                    Cv::Line([d, -h], [d, h]),
                    Cv::Line([d, h], [-past, h]),
                    Cv::Line([-past, h], [-past, -h]),
                ]
            }
            NotchShape::Round => vec![
                Cv::Line([-past, -d], [0.0, -d]),
                Cv::Arc {
                    c: [0.0, 0.0],
                    r: d,
                    a0: -PI / 2.0,
                    sweep: PI,
                },
                Cv::Line([0.0, d], [-past, d]),
                Cv::Line([-past, d], [-past, -d]),
            ],
        };
        let id = IdHasher::new("sheet.notch.outline")
            .number(feature)
            .number(k as u64)
            .finish()
            .0 as u64;
        let wire = closed_wire(id, &curves, &plane, [0.0; 3])?;
        let faces = faces_of(id, &plane, &wire, cancel)?;
        outlines.push(Outline {
            panel: flat.root,
            at: *end,
            reach: REACH * x.depth,
            shape: faces.shape,
        });
    }
    // those clear of each other in one cut: the sheet laid out and cut once for them
    // all, where once a notch took seconds on a small box
    let was = &t.faces[flat.root as usize - 1];
    let mut out = body.clone();
    for together in clear_of_each_other(outlines) {
        // the sheet as it is by now, its root found again
        let root = same_plane(&out, was)
            .ok_or_else(|| refuse(words::DOES_NOT_LIE_FLAT, words::THE_FACE_IT_LIES_FLAT_FROM))?;
        let all = Shape::compound(together.iter().map(|o| &o.shape)).map_err(|_| {
            refuse(
                words::DOES_NOT_LIE_FLAT,
                words::ITS_FLAT_OUTLINE_COULD_NOT_BE,
            )
        })?;
        out.shape = cut_flat(feature, &out, root, &all, &x.own, Cuts::Together, cancel)?;
    }
    Ok(cx.bodies.with(body.id, feature, out.shape))
}

/// How far a notch's outline reaches from its bend line's end, in its own sizes: the
/// far corners of a V, twice its depth out and one back.
const REACH: f64 = 2.5;

/// One outline to cut in the flat, and where: what takes several cuts them together.
pub(super) struct Outline {
    /// The panel it is laid from.
    pub panel: u32,
    pub at: [f64; 3],
    /// How far it goes from there.
    pub reach: f64,
    pub shape: Shape,
}

/// The outlines in as few sets as leaves none reaching another of its set, each set's
/// from one panel, in the order they came.
pub(super) fn clear_of_each_other(outlines: Vec<Outline>) -> Vec<Vec<Outline>> {
    let mut sets: Vec<Vec<Outline>> = vec![];
    for outline in outlines {
        let clear = |o: &Outline| {
            o.panel == outline.panel && norm(sub(o.at, outline.at)) > o.reach + outline.reach
        };
        match sets.iter_mut().find(|s| s.iter().all(clear)) {
            Some(set) => set.push(outline),
            None => sets.push(vec![outline]),
        }
    }
    sets
}

/// The flat face of `body` on `was`'s plane, the largest: where its flat is laid from.
fn same_plane(body: &Body, was: &cad_occt::FaceInfo) -> Option<u32> {
    let t = &body.shape.topology;
    let mut best: Option<(f64, u32)> = None;
    for i in 1..=t.faces.len() as u32 {
        let f = &t.faces[i as usize - 1];
        if f.surface != 0
            || dot(f.direction, was.direction) < 1.0 - 1e-6
            || dot(sub(f.location, was.location), was.direction).abs() > 1e-6
        {
            continue;
        }
        let area = body.shape.shape.face_props(i).map_or(0.0, |(a, _)| a);
        if best.is_none_or(|(a, _)| area > a) {
            best = Some((area, i));
        }
    }
    best.map(|(_, i)| i)
}

/// The edges of the outline's outside loop: the loops told apart by the vertices their
/// edges share, the outside one the one reaching furthest. A relief's slot is part of it, a
/// hole is not.
fn outside_edges(wires: &NamedShape) -> Result<Vec<cad_occt::Shape>, BuildError> {
    let t = &wires.topology;
    let n = t.edges.len();
    let mut group: Vec<usize> = (0..n).collect();
    fn root(g: &mut [usize], i: usize) -> usize {
        let mut i = i;
        while g[i] != i {
            g[i] = g[g[i]];
            i = g[i];
        }
        i
    }
    for i in 0..n {
        for j in i + 1..n {
            let (a, b) = (&t.edges[i], &t.edges[j]);
            let shares = [a.first_vertex, a.last_vertex]
                .iter()
                .any(|v| *v != 0 && (*v == b.first_vertex || *v == b.last_vertex));
            if shares {
                let (ri, rj) = (root(&mut group, i), root(&mut group, j));
                group[ri] = rj;
            }
        }
    }
    let mut reach: std::collections::HashMap<usize, ([f64; 3], [f64; 3])> = Default::default();
    for i in 0..n {
        let r = root(&mut group, i);
        let e = &t.edges[i];
        let entry = reach.entry(r).or_insert(([f64::MAX; 3], [f64::MIN; 3]));
        for p in [e.start, e.end, e.middle] {
            for (k, x) in p.iter().enumerate() {
                entry.0[k] = entry.0[k].min(*x);
                entry.1[k] = entry.1[k].max(*x);
            }
        }
    }
    let size = |b: &([f64; 3], [f64; 3])| (0..3).map(|k| (b.1[k] - b.0[k]).powi(2)).sum::<f64>();
    let Some(outer) = reach
        .iter()
        .max_by(|a, b| size(a.1).total_cmp(&size(b.1)))
        .map(|(r, _)| *r)
    else {
        return Ok(vec![]);
    };
    let mut out = vec![];
    for i in 0..n {
        if root(&mut group, i) == outer {
            out.push(
                wires
                    .shape
                    .sub_shape(Kind::Edge, i as u32 + 1)
                    .map_err(|_| {
                        refuse(
                            words::DOES_NOT_LIE_FLAT,
                            words::ITS_FLAT_OUTLINE_COULD_NOT_BE,
                        )
                    })?,
            );
        }
    }
    Ok(out)
}
