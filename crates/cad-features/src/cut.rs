//! Cut (`bodyops.build_cut`, `features.Split`, `pieces_of`,
//! `_sync_pieces`): bodies, solids and surfaces alike, cut into pieces,
//! each kept piece a body.
//!
//! - **Standard**: one tool cuts the bodies picked (none: every body it cuts in two). The tool is
//!   a sketch (its curves swept square to its plane through all the bodies and past them), a plane
//!   or a flat face of a solid (its plane, as a face reaching past the bodies), a surface body
//!   (whole: by its row or a face of it), a solid body (whole: by its row or a curved face of it),
//!   or one curve (a 3D sketch's, the Curves' in Freeform, or a body's edge) swept through all
//!   along `along`, the way the view looked as Cut began, as Cut by a curve, else square to the
//!   plane it was drawn on. A body it does not cut in two fails it.
//! - **Mutual**: the bodies (two or more) cut each other; one the others do
//!   not cut through is one piece, as it was; it fails only when none is
//!   cut.
//!
//! A surface whose crossing with a body stops short of the body's edges,
//! on its own open edge, cuts the body as if carried on past that edge in
//! its own surface, just far enough: every body in Mutual,
//! a surface body cutting the bodies picked in Standard. Not a sketch or a
//! plane, nor Standard with no body picked, which would take in every body
//! a surface only comes near.
//!
//! Each body is sliced as FreeCAD's `BOPTools.SplitAPI.slice` in its Split
//! mode slices it (`cad_occt::surfaces::slice`), named once, whole, so
//! each piece's faces say what they were split from. Which pieces are
//! deleted is said by points, each naming the piece
//! nearest it (`nearest`), found again on every rebuild: an edit before the
//! Cut keeps the choice. The first kept piece of a body is that body's new
//! state (its id kept); every other kept piece is a body of its own, its
//! id from the Cut, its body and the side of what cuts it is on
//! (`pieces.rs`), the same wherever the cut moves to; a body every piece of which is
//! deleted ends here. Deleted pieces are kept with the result (`Pieces`),
//! for the app to show faint and click back.

use crate::bodies::{Bodies, Body, box_of, naming_failure, piece_body};
use crate::pieces::{Piece, Side, Sources};
use crate::resolve::{Cx, Pick, PlaneAt, bodies_of, element, one, plane_of, profile_of, refusals};
use crate::sketch::Plane;
use cad_model::{BuildError, ObjectId};
use cad_occt::{Cancel, Kind, OcctError, Operation, Shape, State};
use cad_topo::{ElementId, IdHasher, NamedShape, name};
use cad_words::features::cut as words;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// How a Cut cuts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CutMode {
    /// One tool cuts the bodies.
    #[default]
    Standard,
    /// The bodies cut each other.
    Mutual,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cut {
    /// The features whose bodies make the part at its place (a join).
    pub bases: Vec<ObjectId>,
    #[serde(default)]
    pub mode: CutMode,
    /// What cuts (Standard).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<Pick>,
    /// The bodies it cuts, by their lasting ids (Standard: none is every
    /// body the tool cuts).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bodies: Vec<ObjectId>,
    /// A point on each piece deleted (mm).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub delete: Vec<[f64; 3]>,
    /// Which piece each point of `delete` was put on, by place (none: not
    /// told). Found by that, the piece deleted stays the one that was clicked
    /// when a change before the Cut moves the point into another; by its point where that piece is gone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deleted: Vec<Option<PieceMark>>,
    /// The way a curve that cuts is swept: the view's as
    /// the Cut began; none, square to the plane it was drawn on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub along: Option<[f64; 3]>,
}

impl Cut {
    pub fn links(&self) -> Vec<ObjectId> {
        let mut out = self.bases.clone();
        if let Some(s) = self.tool.as_ref().and_then(|t| t.links()) {
            out.push(s);
        }
        out
    }
}

/// What tells one of a Cut's pieces from the others in every build: the body
/// it was cut from and which side of the cut it is on (`pieces.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PieceMark {
    pub source: ObjectId,
    pub key: ElementId,
}

/// One piece a Cut made, kept or deleted.
#[derive(Clone, Debug)]
pub struct CutPiece {
    /// The body it was cut from.
    pub source: ObjectId,
    /// The body it is after the Cut; none when it is deleted.
    pub body: Option<ObjectId>,
    /// The id it has as a body, or would have kept (a deleted one's: what
    /// names it to the app).
    pub id: ObjectId,
    /// What tells it from the other pieces of its body.
    pub key: ElementId,
    /// The points of `delete` that name it (their places in the list).
    pub points: Vec<usize>,
    pub shape: NamedShape,
}

/// A Cut's pieces as its build made them, in the order they are told by (body by
/// body), and the points of `delete` no piece holds any more.
#[derive(Clone, Debug, Default)]
pub struct Pieces {
    /// The bodies it cut, in order.
    pub sources: Vec<ObjectId>,
    pub list: Vec<CutPiece>,
    pub lost: Vec<usize>,
    /// The shape it made to cut with, of a sketch or a plane, in this run:
    /// its next build's where that makes the same one, whose slices then hold
    /// ([`crate::ahead::Ahead::tool`]).
    pub by: Option<NamedShape>,
}

impl Pieces {
    /// Which piece each of `points` is on, as a Cut keeps it
    /// ([`Cut::deleted`]): what `was` said of it where that Cut has the point
    /// already, else the piece it lies on now.
    pub fn marks(&self, was: &Cut, points: &[[f64; 3]]) -> Vec<Option<PieceMark>> {
        let shapes: Vec<&NamedShape> = self.list.iter().map(|x| &x.shape).collect();
        let reach = reach_of(&shapes);
        points
            .iter()
            .map(|p| {
                if let Some(k) = was.delete.iter().position(|q| q == p)
                    && let Some(Some(mark)) = was.deleted.get(k)
                {
                    return Some(*mark);
                }
                let x = &self.list[nearest(&shapes, *p, reach)?];
                Some(PieceMark {
                    source: x.source,
                    key: x.key,
                })
            })
            .collect()
    }

    /// What the Cut took away, for a pattern or a mirror of it: the solid pieces it deleted, one shape; none where it
    /// deleted none. Surfaces have nothing to take away.
    pub fn taken(&self, feature: u64) -> Result<Option<NamedShape>, BuildError> {
        let gone: Vec<&NamedShape> = self
            .list
            .iter()
            .filter(|x| x.body.is_none() && x.shape.topology.solids > 0)
            .map(|x| &x.shape)
            .collect();
        match gone.as_slice() {
            [] => Ok(None),
            [one] => Ok(Some((*one).clone())),
            several => crate::pattern::compound(feature, "cut.taken", several).map(Some),
        }
    }
}

/// A body named in a build's message: the engine says it by the body's
/// name as the part before the feature has it (`{body:N}`).
pub fn body_mark(id: ObjectId) -> String {
    format!("{{body:{}}}", id.0)
}

/// What cuts, resolved.
enum Tool {
    Plane(PlaneAt),
    Sketch(NamedShape, Plane),
    /// A body whole (a surface, or a solid by a curved face of it).
    Body(ObjectId, NamedShape),
}

/// Whether what cuts is one curve: a sketch's (a 3D sketch's, the Curves'),
/// a body's edge or a Projected Curve's.
fn is_curve(pick: &Pick) -> bool {
    match pick {
        Pick::Curve { .. } | Pick::Curve3d { .. } => true,
        Pick::Element { target } => target.kind() == Kind::Edge,
        _ => false,
    }
}

/// One curve as what cuts: read as Extrude reads curves
/// (`curves_profile::read`), swept through all as a sketch's curves are,
/// along `along` (the view's as the Cut began), else as an extrude of it
/// would go unasked (square to the plane it was drawn on, or its own).
/// Seen end on, a line sweeps nothing: refused.
fn curve_tool(
    feature: u64,
    cx: &Cx<'_>,
    pick: &Pick,
    along: Option<[f64; 3]>,
) -> Result<Tool, BuildError> {
    let rows = [crate::surface::Meeting::new(
        pick.clone(),
        crate::surface::Contact::Contact,
    )];
    let c = crate::curves_profile::read(feature, cx, &rows)?;
    let unit = |v: [f64; 3]| {
        let l = dot(v, v).sqrt();
        (l > 1e-12).then(|| [v[0] / l, v[1] / l, v[2] / l])
    };
    let way = along
        .and_then(unit)
        .unwrap_or_else(|| c.flat.map_or(c.way, |f| f.normal));
    if c.line.is_some_and(|l| dot(l, way).abs() > 1.0 - 1e-6) {
        return Err(BuildError::new(
            words::NO_WAY,
            words::SEEN_END_ON_THE_LINE_CUTS,
        ));
    }
    Ok(Tool::Sketch(
        c.wires,
        crate::curves_profile::plane_at(c.centre, way),
    ))
}

/// What a Cut's tool pick means (the kernel's `_tool_link`): a sketch, a
/// plane, a reference plane; a body by its row; a face of a surface body
/// that surface; a flat face of a solid its plane; a curved face of a solid
/// that solid.
fn tool_of(cx: &Cx<'_>, pick: &Pick) -> Result<Tool, crate::Refusal> {
    match pick {
        Pick::Sketch { .. } => {
            let (plane, wires) = profile_of(cx, pick).map_err(|r| crate::Refusal {
                reason: words::THAT_SKETCH_HAS_NO_CURVES_TO.into(),
                ..r
            })?;
            Ok(Tool::Sketch(wires, plane))
        }
        Pick::Plane { .. } | Pick::Datum { .. } => plane_of(cx, pick).map(Tool::Plane),
        Pick::Body { .. } => {
            let id = bodies_of(cx, pick)?;
            Ok(Tool::Body(
                id,
                cx.bodies.get(id).expect("found by bodies_of").shape.clone(),
            ))
        }
        Pick::Element { target } if target.kind() == Kind::Face => {
            let (body, i) = element(cx, pick, target, words::THAT_FACE)?;
            if body.shape.shape.solids() == 0 {
                return Ok(Tool::Body(body.id, body.shape.clone()));
            }
            if body.shape.topology.faces[i as usize - 1].surface != 0 {
                return Ok(Tool::Body(body.id, body.shape.clone()));
            }
            // a flat face's plane, through its middle along its normal (the
            // kernel's `cutter`: `valueAt` and `normalAt` of its middle)
            let (origin, normal) = cad_occt::surfaces::face_arrow(&body.shape.shape, i)
                .map_err(|_| crate::resolve::refusal(pick, words::THAT_FACE_CANNOT_BE_USED))?;
            Ok(Tool::Plane(PlaneAt { origin, normal }))
        }
        _ => Err(crate::resolve::refusal(
            pick,
            words::CUT_BY_A_SKETCH_A_PLANE,
        )),
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The box round several shapes.
fn around<'a>(shapes: impl IntoIterator<Item = &'a NamedShape>) -> Option<([f64; 3], [f64; 3])> {
    let mut out: Option<([f64; 3], [f64; 3])> = None;
    for s in shapes {
        let (lo, hi) = box_of(s);
        if !(lo.iter().chain(&hi).all(|x| x.is_finite())) {
            continue;
        }
        out = Some(match out {
            None => (lo, hi),
            Some((a, b)) => (
                [a[0].min(lo[0]), a[1].min(lo[1]), a[2].min(lo[2])],
                [b[0].max(hi[0]), b[1].max(hi[1]), b[2].max(hi[2])],
            ),
        });
    }
    out
}

fn failed_occt(e: OcctError, message: impl Into<cad_words::Text>) -> BuildError {
    let message = message.into();
    if cad_occt::unsound(&e) {
        return crate::bodies::occt_failure(e, words::THE_GEOMETRY_WOULD_NOT_BUILD, message);
    }
    match e {
        OcctError::Cancelled => BuildError::cancelled(),
        OcctError::Failed(raw) => match cad_occt::surfaces::said(&OcctError::Failed(raw.clone())) {
            Some(w) => BuildError::new(words::THE_GEOMETRY_WOULD_NOT_BUILD, w).detail(raw),
            None => BuildError::new(words::THE_GEOMETRY_WOULD_NOT_BUILD, message).detail(raw),
        },
    }
}

/// The shape a tool cuts with, for what lies in `bx` (the kernel's
/// `features.cutter` and `_swept`): a plane as a face reaching past the
/// box on every side, centred where the box is seen along it; a sketch's
/// curves swept square to its plane through the box and past it; a body
/// as it is. Named as the feature's.
fn cutter(
    feature: u64,
    tool: &Tool,
    bx: ([f64; 3], [f64; 3]),
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    let (lo, hi) = bx;
    let diag = ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2) + (hi[2] - lo[2]).powi(2)).sqrt();
    let centre = [
        0.5 * (lo[0] + hi[0]),
        0.5 * (lo[1] + hi[1]),
        0.5 * (lo[2] + hi[2]),
    ];
    match tool {
        Tool::Body(_, s) => Ok(s.clone()),
        Tool::Plane(p) => {
            let n = p.normal;
            let off = [
                centre[0] - p.origin[0],
                centre[1] - p.origin[1],
                centre[2] - p.origin[2],
            ];
            let reach = diag + dot(off, off).sqrt() + 10.0;
            let k = dot(off, n);
            let c = [
                centre[0] - n[0] * k,
                centre[1] - n[1] * k,
                centre[2] - n[2] * k,
            ];
            let face = Shape::plane_face(c, n, reach)
                .map_err(|e| failed_occt(e, words::THE_PLANE_IT_CUTS_BY_CANNOT))?;
            name(
                feature,
                "cut.plane",
                &[],
                Operation {
                    shape: face,
                    links: vec![],
                    deleted: vec![],
                },
            )
            .map_err(naming_failure)
        }
        Tool::Sketch(wires, plane) => {
            let n = plane.normal;
            let mut sides = vec![0.0f64];
            for x in [lo[0], hi[0]] {
                for y in [lo[1], hi[1]] {
                    for z in [lo[2], hi[2]] {
                        sides.push(dot(
                            [
                                x - plane.origin[0],
                                y - plane.origin[1],
                                z - plane.origin[2],
                            ],
                            n,
                        ));
                    }
                }
            }
            let margin = 1.0 + 0.1 * diag;
            let low = sides.iter().copied().fold(f64::INFINITY, f64::min) - margin;
            let high = sides.iter().copied().fold(f64::NEG_INFINITY, f64::max) + margin;
            // a copy of its own: OCCT writes into the profile it sweeps
            let copy = crate::profile::private_copy(wires).unwrap_or_else(|| wires.clone());
            let shift = cad_occt::transform(
                &copy.shape,
                cad_occt::translation([n[0] * low, n[1] * low, n[2] * low]),
                false,
            )
            .map_err(|e| failed_occt(e, words::ITS_SKETCH_CANNOT_BE_SWEPT))?;
            let moved = name(feature, "cut.sweep.move", &[&copy], shift).map_err(naming_failure)?;
            let span = high - low;
            let swept = cad_occt::prism(
                &moved.shape,
                [n[0] * span, n[1] * span, n[2] * span],
                cancel,
            )
            .map_err(|e| failed_occt(e, words::ITS_SKETCH_CANNOT_BE_SWEPT))?;
            name(feature, "cut.sweep", &[&moved], swept).map_err(naming_failure)
        }
    }
}

/// `source` sliced by `tools`, each piece named as the whole slice names
/// it; none when the tools miss it.
///
/// `apart`: each face of a tool cuts on its own, so a sketch's curves that
/// cross cut each other too; `reach`: a surface tool whose crossing stops
/// short of the source's edges cuts as if carried on (`cad_occt::surfaces::slice`).
pub(crate) fn sliced(
    feature: u64,
    source: &NamedShape,
    tools: &[&NamedShape],
    apart: bool,
    reach: bool,
    cancel: &Cancel,
) -> Result<Vec<NamedShape>, BuildError> {
    let mut inputs: Vec<&NamedShape> = vec![source];
    inputs.extend(tools.iter().copied());
    let asks = cancel.clone();
    let made = crate::apart::stoppable(cancel, "OCCT's slice", &inputs, move |shapes| {
        cad_occt::surfaces::slice(shapes[0], &shapes[1..], apart, reach, &asks)
    })
    .map_err(|e| failed_occt(e, words::THE_CUT_COULD_NOT_BE_MADE))?;
    let whole = name(feature, "cut", &inputs, made).map_err(naming_failure)?;
    let children = whole
        .shape
        .children()
        .map_err(|e| failed_occt(e, words::THE_CUT_COULD_NOT_BE_MADE))?;
    if children.is_empty() {
        return Ok(vec![]);
    }
    let lists = cad_occt::surfaces::child_elements(&whole.shape)
        .map_err(|e| failed_occt(e, words::THE_CUT_COULD_NOT_BE_MADE))?;
    children
        .into_iter()
        .zip(lists)
        .map(|(c, [f, e, v])| whole.piece(c, &f, &e, &v).map_err(naming_failure))
        .collect()
}

/// One of the things that cut, as its pieces are told by it: a body, a plane,
/// or curves of a sketch that run on into each other.
struct Cutter<'a> {
    rank: usize,
    by: ElementId,
    /// The body it is, which it does not cut.
    body: Option<ObjectId>,
    shape: &'a NamedShape,
    /// Its faces' places in `shape`, by their ids.
    faces: HashMap<ElementId, u32>,
}

impl<'a> Cutter<'a> {
    fn new(rank: usize, by: ElementId, shape: &'a NamedShape, faces: &[u32]) -> Cutter<'a> {
        let id = |i: &u32| Some((shape.faces.get(*i as usize - 1)?.id, *i));
        Cutter {
            rank,
            by,
            body: None,
            shape,
            faces: faces.iter().filter_map(id).collect(),
        }
    }

    fn whole(rank: usize, body: ObjectId, shape: &'a NamedShape) -> Cutter<'a> {
        let by = IdHasher::new("cut.body").number(body.0).finish();
        let faces: Vec<u32> = (1..=shape.faces.len() as u32).collect();
        Cutter {
            body: Some(body),
            ..Cutter::new(rank, by, shape, &faces)
        }
    }
}

/// What a Cut's one tool cuts by: a sketch's runs of curves, each by the first
/// drawn of it, in the order drawn; a body or a plane whole.
fn cutters_of<'a>(
    cx: &Cx<'_>,
    pick: Option<&Pick>,
    tool: &Tool,
    shape: &'a NamedShape,
) -> Vec<Cutter<'a>> {
    const COMPOUND: u8 = 0;
    if let Tool::Body(id, _) = tool {
        return vec![Cutter::whole(0, *id, shape)];
    }
    let all: Vec<u32> = (1..=shape.faces.len() as u32).collect();
    let one = IdHasher::new("cut.tool").finish();
    let curves: Vec<ElementId> = match pick {
        Some(Pick::Sketch { sketch }) => (cx.sketch)(*sketch)
            .map(|s| s.tags)
            .unwrap_or_default()
            .iter()
            .map(|tag| crate::sketch::curve_edge_id(sketch.0, *tag))
            .collect(),
        _ => vec![],
    };
    let runs = match shape.shape.shape_type() {
        COMPOUND if !curves.is_empty() => cad_occt::surfaces::child_elements(&shape.shape),
        _ => Ok(vec![]),
    };
    let sources = Sources::new(curves, &[], None);
    let mut out: Vec<Cutter<'a>> = runs
        .unwrap_or_default()
        .iter()
        .filter_map(|[faces, ..]| {
            let ids = faces
                .iter()
                .filter_map(|i| Some(shape.faces.get(*i as usize - 1)?.id));
            let (rank, by) = sources.least_of(shape, ids)?;
            Some(Cutter::new(rank, by, shape, faces))
        })
        .collect();
    if out.is_empty() {
        out.push(Cutter::new(0, one, shape, &all));
    }
    out
}

/// How many of the faces one cutter gave a piece are asked which side it is on.
/// They agree, but for a piece on both sides of it.
const ASKED: usize = 32;

/// The sides of `cutters` that `piece` is on: by the faces they gave it, a
/// solid's, or the open edges, a surface's.
fn sides_of(piece: &NamedShape, cutters: &[&Cutter<'_>]) -> Vec<Side> {
    let (kind, elements) = match piece.shape.solids() {
        0 => (Kind::Edge, &piece.edges),
        _ => (Kind::Face, &piece.faces),
    };
    let mut asked = vec![0usize; cutters.len()];
    let mut out: Vec<Side> = vec![];
    for (i, e) in elements.iter().enumerate() {
        let mut todo = vec![e.id];
        let mut seen: HashSet<ElementId> = HashSet::from([e.id]);
        while let Some(id) = todo.pop() {
            let by = cutters.iter().enumerate();
            for (k, (c, face)) in by.filter_map(|(k, c)| Some((k, (c, *c.faces.get(&id)?)))) {
                if asked[k] == ASKED {
                    continue;
                }
                asked[k] += 1;
                let (of, tool) = (&piece.shape, &c.shape.shape);
                let front = cad_occt::surfaces::in_front(of, kind, i as u32 + 1, tool, face);
                out.extend(front.map(|front| Side {
                    rank: c.rank,
                    front,
                    by: c.by,
                }));
            }
            if let Some(d) = piece.derivation.get(&id) {
                todo.extend(d.sources.iter().filter(|s| seen.insert(**s)));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// How far from a piece a point of `delete` may be and still name it (the
/// kernel's `reach_of`): a click lands on the view's mesh, off a curved
/// face by its deflection; an edit before the Cut may move the piece.
fn reach_of(pieces: &[&NamedShape]) -> f64 {
    match around(pieces.iter().copied()) {
        Some((lo, hi)) => {
            let d = ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2) + (hi[2] - lo[2]).powi(2))
                .sqrt();
            (0.02 * d).max(1.0)
        }
        None => 1.0,
    }
}

/// Which of `pieces` holds `point` (the kernel's `nearest`): the nearest
/// within `reach`; a point inside a solid is held by it (an edit before the
/// Cut grew it round the point) unless it lies on another piece; of two as
/// near, the first. Boxes first: an exact distance takes long on a detailed
/// piece. The pieces are tried nearest box first, and one whose box is
/// farther than the nearest piece found, by more than [`BOX_MARGIN`] of its
/// size, is not tried: it is no nearer, and a point outside a piece's box is
/// not inside it (most of a Cut of many bodies was spent
/// measuring every piece's distance to every point). The same piece as
/// trying them all, but where OCCT cannot measure one of those not tried:
/// trying it, that one was taken for the nearest.
pub fn nearest(pieces: &[&NamedShape], point: [f64; 3], reach: f64) -> Option<usize> {
    // each piece whose box reaches the point: how near it may be, which,
    // how far its box is and how far short of it the box may fall
    let mut near: Vec<(f64, usize, f64, f64)> = vec![];
    for (k, piece) in pieces.iter().enumerate() {
        let (lo, hi) = box_of(piece);
        if (0..3).any(|j| point[j] < lo[j] - reach || point[j] > hi[j] + reach) {
            continue;
        }
        let off: f64 = (0..3)
            .map(|j| (lo[j] - point[j]).max(point[j] - hi[j]).max(0.0).powi(2))
            .sum::<f64>()
            .sqrt();
        let size: f64 = (0..3).map(|j| (hi[j] - lo[j]).powi(2)).sum::<f64>().sqrt();
        let margin = BOX_MARGIN * size + 1e-6;
        near.push((off - margin, k, off, margin));
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut best: Option<(usize, (f64, f64))> = None;
    for (least, k, off, margin) in near {
        // no nearer than the nearest found, nor inside it: nor are those
        // after it; a distance OCCT could not take (-1) is nearest of all,
        // as before, so then every piece is tried
        if let Some((_, b)) = best
            && b.0 >= 0.0
            && least > b.0
        {
            break;
        }
        let piece = pieces[k];
        let Ok(on) = piece.shape.distances_of(&[point]).map(|d| d[0]) else {
            continue;
        };
        // a point outside a piece's box, by more than the box may fall short,
        // is not inside it
        let inside = off <= margin
            && piece.shape.solids() > 0
            && on > 1e-6
            && piece.shape.classify(point, 1e-6) == Ok(State::In);
        let key = (if inside { 0.0 } else { on }, on);
        // the least, and of those as near the first, as when tried in order
        let better = best.is_none_or(|(j, b)| (key.0, key.1, k) < (b.0, b.1, j));
        if key.0 <= reach && better {
            best = Some((k, key));
        }
    }
    best.map(|(k, _)| k)
}

/// How far short of its shape a piece's box may fall, of its size
/// ([`nearest`]): OCCT's box of a surface it samples, not bounds by its
/// poles, is the samples' (`cad_occt`'s quick box, its gap taken off).
const BOX_MARGIN: f64 = 1e-3;

/// Builds a Cut on the bodies before it: the part after it and its pieces.
pub fn cut(
    feature: u64,
    c: &Cut,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<(Bodies, Arc<Pieces>), BuildError> {
    cut_after(feature, c, cx, None, cancel)
}

/// [`cut`], taking what was made of it `ahead` of its turn.
pub(crate) fn cut_after(
    feature: u64,
    c: &Cut,
    cx: &Cx<'_>,
    ahead: Option<&crate::ahead::Ahead>,
    cancel: &Cancel,
) -> Result<(Bodies, Arc<Pieces>), BuildError> {
    let before = cx.bodies;
    // the bodies picked, each once, in order
    let mut picked: Vec<ObjectId> = vec![];
    let mut refused = vec![];
    for (k, b) in c.bodies.iter().enumerate() {
        // a pattern stands for every body it made
        match crate::resolve::bodies_each(cx, &Pick::Body { body: *b }) {
            Ok(each) => {
                for id in each {
                    if !picked.contains(&id) {
                        picked.push(id);
                    }
                }
            }
            Err(r) => refused.push(("bodies", k, r)),
        }
    }
    if !refused.is_empty() {
        return Err(refusals(&refused));
    }
    let (tool, tool_body) = match c.mode {
        CutMode::Mutual => {
            if picked.len() < 2 {
                return Err(BuildError::new(
                    words::NOTHING_TO_CUT,
                    words::PICK_TWO_OR_MORE_BODIES_TO,
                ));
            }
            (None, None)
        }
        CutMode::Standard => {
            let Some(pick) = &c.tool else {
                return Err(BuildError::new(
                    words::NOTHING_CUTS,
                    words::PICK_WHAT_CUTS_A_SKETCH_A,
                ));
            };
            let t = if is_curve(pick) {
                curve_tool(feature, cx, pick, c.along)?
            } else {
                one("tool", tool_of(cx, pick))?
            };
            let tb = match &t {
                Tool::Body(id, _) => Some(*id),
                _ => None,
            };
            if let Some(tb) = tb
                && picked.contains(&tb)
            {
                return Err(BuildError::new(
                    words::IT_CUTS_ITSELF,
                    words::tb_is_the_tool_it_does(body_mark(tb)),
                ));
            }
            (Some(t), tb)
        }
    };
    // Standard with no bodies: every body the tool cuts in two
    let every = c.mode == CutMode::Standard && picked.is_empty();
    let candidates: Vec<&Body> = if every {
        before.iter().filter(|b| Some(b.id) != tool_body).collect()
    } else {
        picked
            .iter()
            .map(|id| before.get(*id).expect("found by bodies_of"))
            .collect()
    };
    if candidates.is_empty() {
        return Err(BuildError::new(
            words::NOTHING_TO_CUT,
            words::IT_CUTS_NO_BODY,
        ));
    }
    let bx = around(candidates.iter().map(|b| &b.shape))
        .ok_or_else(|| BuildError::new(words::NOTHING_TO_CUT, words::THE_BODIES_IT_CUTS_HAVE_NO))?;
    let tool_shape = match &tool {
        Some(t @ Tool::Body(..)) => Some(cutter(feature, t, bx, cancel)?),
        Some(t) => {
            let made = cutter(feature, t, bx, cancel)?;
            Some(match ahead {
                Some(ahead) => ahead.tool(feature, made),
                None => made,
            })
        }
        None => None,
    };
    // each body's pieces, in the order they are told by; whether it was cut
    let mut groups: Vec<(ObjectId, Vec<Piece>)> = vec![];
    // the key each had while its faces told it, which a file from before
    // names the pieces it deletes by
    let mut by_faces: Vec<(ObjectId, ElementId, usize)> = vec![];
    let cutters = match (&tool, &tool_shape) {
        (Some(tool), Some(shape)) => cutters_of(cx, c.tool.as_ref(), tool, shape),
        _ => candidates
            .iter()
            .enumerate()
            .map(|(rank, b)| Cutter::whole(rank, b.id, &b.shape))
            .collect(),
    };
    // the bodies picked that it does not cut, all named at once: one a try
    // took a slice of every body each time
    let mut uncut: Vec<ObjectId> = vec![];
    // each body is sliced in a boolean of its own: the tools' freeform faces
    // meshed once for them all, not once per edge; nothing
    // changes the bodies or the tools meanwhile
    let kept = cad_occt::surfaces::keep_polyhedra();
    // a sketch's curves each cut, crossing ones each other too: the
    // kernel sweeps them as one shape, which the general fuse never
    // intersects with itself, so two crossing lines cut a box in two
    let apart = matches!(tool, Some(Tool::Sketch(..)));
    // a surface whose crossing with a body stops short of the body's edges
    // cuts it as if carried on past its own: in Mutual each
    // body cut by the others so, a surface body that cuts the bodies picked
    // too; not one that cuts every body it cuts in two, which would take in
    // bodies it only comes near
    let reach = match c.mode {
        CutMode::Mutual => true,
        CutMode::Standard => !every && matches!(tool, Some(Tool::Body(..))),
    };
    // each body sliced side by side (one after another, each
    // boolean kept a few cores busy), then taken in order below, so the
    // bodies, their pieces and the first failure are as one after another;
    // none where the tool's box misses the body's (the kernel's `_cuts`)
    let slices: Vec<Result<Option<Vec<NamedShape>>, BuildError>> = {
        use rayon::prelude::*;
        candidates
            .par_iter()
            .enumerate()
            .map(|(i, b)| {
                if let Some(t) = &tool_shape {
                    let (a, z) = box_of(t);
                    let (p, q) = box_of(&b.shape);
                    if (0..3).any(|k| a[k] > q[k] || p[k] > z[k]) {
                        return Ok(None);
                    }
                }
                let tools: Vec<&NamedShape> = match &tool_shape {
                    Some(t) => vec![t],
                    None => candidates
                        .iter()
                        .enumerate()
                        .filter(|(j, _)| *j != i)
                        .map(|(_, o)| &o.shape)
                        .collect(),
                };
                // made by the last build of these very shapes (a body's own
                // slice reaches past its edges but where every body is cut)
                let whole = matches!(tool, Some(Tool::Body(..)));
                if let (Some(ahead), [t], CutMode::Standard) = (ahead, &tools[..], c.mode)
                    && (reach || !whole)
                    && let Some(pieces) = ahead.again(feature, b.id, &b.shape, t)
                {
                    return Ok(Some(pieces));
                }
                // made while an earlier feature was built, or made here
                if let (Some(ahead), [t], false, true) = (ahead, &tools[..], apart, reach)
                    && let Some(made) = ahead.take(feature, b.id, &b.shape, t, cancel)
                {
                    return made.map(Some);
                }
                sliced(feature, &b.shape, &tools, apart, reach, cancel).map(Some)
            })
            .collect()
    };
    for (b, slice) in candidates.iter().zip(slices) {
        let Some(pieces) = slice? else {
            if !every && c.mode == CutMode::Standard {
                uncut.push(b.id);
            }
            continue;
        };
        if pieces.len() < 2 {
            match c.mode {
                CutMode::Standard if every => continue,
                CutMode::Standard => uncut.push(b.id),
                // whole: as it was, not with the slit's edges
                CutMode::Mutual => groups.push((
                    b.id,
                    vec![Piece {
                        shape: b.shape.clone(),
                        key: Default::default(),
                        at: 0,
                    }],
                )),
            }
            continue;
        }
        // told apart by the side of each cutter they are on, so each is the
        // body it was whatever its size and wherever the cut moves to
        let by: Vec<&Cutter> = cutters.iter().filter(|t| t.body != Some(b.id)).collect();
        let sides = pieces.iter().map(|p| sides_of(p, &by)).collect();
        let none = Default::default();
        if c.deleted.iter().any(|m| m.is_some()) {
            let old = crate::pieces::told(feature, false, pieces.clone(), &none, None);
            by_faces.extend(old.iter().map(|x| (b.id, x.key, x.at)));
        }
        let pieces = crate::pieces::told(feature, false, pieces, &none, Some(sides));
        groups.push((b.id, pieces));
    }
    drop(kept);
    if cancel.is_cancelled() {
        return Err(BuildError::cancelled());
    }
    if !uncut.is_empty() {
        let marks: Vec<String> = uncut.iter().map(|b| body_mark(*b)).collect();
        let named = cad_words::or_list_text(&marks);
        return Err(BuildError::new(
            words::THE_GEOMETRY_WOULD_NOT_BUILD,
            match tool {
                // one inside a body leaves it whole, rightly
                Some(Tool::Body(_, s)) if s.shape.solids() == 0 => {
                    words::it_does_not_cut_named_a(named)
                }
                _ => words::it_does_not_cut_named(named),
            },
        ));
    }
    if every && groups.is_empty() {
        return Err(BuildError::new(
            words::NOTHING_TO_CUT,
            words::IT_CUTS_NO_BODY,
        ));
    }
    if c.mode == CutMode::Mutual && groups.iter().all(|(_, p)| p.len() < 2) {
        return Err(BuildError::new(
            words::THE_GEOMETRY_WOULD_NOT_BUILD,
            words::THEY_DO_NOT_CUT_EACH_OTHER,
        ));
    }
    // which pieces the points of `delete` name
    let flat: Vec<&NamedShape> = groups
        .iter()
        .flat_map(|(_, p)| p.iter().map(|x| &x.shape))
        .collect();
    let marks: Vec<PieceMark> = groups
        .iter()
        .flat_map(|(source, p)| {
            p.iter().map(|x| PieceMark {
                source: *source,
                key: x.key,
            })
        })
        .collect();
    // the piece a mark names: by its key, or by the one its faces gave it
    let places: Vec<(ObjectId, usize)> = groups
        .iter()
        .flat_map(|(source, p)| p.iter().map(|x| (*source, x.at)))
        .collect();
    let marked = |m: PieceMark| {
        marks.iter().position(|x| *x == m).or_else(|| {
            let old = by_faces.iter().find(|x| (x.0, x.1) == (m.source, m.key))?;
            places.iter().position(|x| *x == (old.0, old.2))
        })
    };
    let reach = reach_of(&flat);
    // each point apart, side by side: nothing here runs on more than one
    // core, and the Cut's slicing is done
    let named: Vec<Option<usize>> = {
        use rayon::prelude::*;
        c.delete
            .par_iter()
            .enumerate()
            .map(|(k, p)| {
                let put_on = c.deleted.get(k).copied().flatten();
                if let Some(at) = put_on.and_then(marked) {
                    Some(at)
                } else if p.iter().all(|x| x.is_finite()) {
                    nearest(&flat, *p, reach)
                } else {
                    None
                }
            })
            .collect()
    };
    // the bodies: each source's first kept piece its new state, where it
    // was; every other kept piece a body of its own, after the rest
    let mut out = Bodies(vec![]);
    let mut extra: Vec<Body> = vec![];
    let mut list: Vec<CutPiece> = vec![];
    let mut slot = 0usize;
    let mut states: Vec<(ObjectId, Option<Body>)> = vec![];
    for (source, pieces) in &groups {
        let mut first: Option<Body> = None;
        for Piece { shape, key, .. } in pieces {
            let points: Vec<usize> = named
                .iter()
                .enumerate()
                .filter(|(_, m)| **m == Some(slot))
                .map(|(p, _)| p)
                .collect();
            slot += 1;
            let deleted = !points.is_empty();
            let id = if !deleted && first.is_none() {
                *source
            } else {
                piece_body(feature, *source, *key)
            };
            let body = (!deleted).then_some(id);
            if !deleted {
                let b = Body {
                    id,
                    changed_by: ObjectId(feature),
                    // a piece past the first is a body made from the one it was cut off
                    from: (id != *source).then_some(*source),
                    shape: shape.clone(),
                    // every piece of a sheet is a sheet
                    sheet: before.get(*source).and_then(|b| b.sheet.clone()),
                };
                if first.is_none() {
                    first = Some(b);
                } else {
                    extra.push(b);
                }
            }
            list.push(CutPiece {
                source: *source,
                body,
                id,
                key: *key,
                points,
                shape: shape.clone(),
            });
        }
        states.push((*source, first));
    }
    for b in before.iter() {
        match states.iter().find(|(s, _)| *s == b.id) {
            Some((_, Some(state))) => out.0.push(state.clone()),
            // every piece deleted: it ends here
            Some((_, None)) => {}
            None => out.0.push(b.clone()),
        }
    }
    out.0.extend(extra);
    let lost = named
        .iter()
        .enumerate()
        .filter(|(_, m)| m.is_none())
        .map(|(p, _)| p)
        .collect();
    Ok((
        out,
        Arc::new(Pieces {
            sources: groups.iter().map(|(s, _)| *s).collect(),
            list,
            lost,
            by: tool_shape.filter(|_| !matches!(tool, Some(Tool::Body(..)))),
        }),
    ))
}
