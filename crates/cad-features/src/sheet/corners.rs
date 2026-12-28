//! Corner cuts.
//!
//! Break Corner takes a sheet's corner off through its thickness, by the short edge
//! there: a chamfer, a round or a square notch, each a prism in the panel's plane
//! and so exact lines and arcs in the flat. It stands in for Fillet and Chamfer,
//! which would not stay square to the sheet.
//!
//! Corner Relief replaces what is at a corner where two bends meet: a circle, a
//! square or a slot, centred where the bends' lines cross in the flat and cut by
//! `normal_cut`, so it wraps round both bends and the flat shows what was asked.

use super::base::{Cv, closed_wire};
use super::normal_cut::{Cuts, cut_flat, lengths_of};
use super::notch::{Outline, clear_of_each_other};
use super::unfold::{Laid, walk};
use super::{BendRules, add, cross, dot, norm, scaled, sub, unit};
use crate::bodies::{Bodies, Body, boolean_unchecked, naming_failure, occt_failure, refined};
use crate::profile::faces_of;
use crate::resolve::Cx;
use crate::sketch::Plane;
use crate::target::{Target, refused};
use cad_model::{BuildError, ObjectId};
use cad_occt::{Boolean, Cancel, Kind, Shape, prism};
use cad_topo::{IdHasher, NamedShape};
use cad_words::features::sheet_corners as words;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

/// How a corner is taken off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CornerKind {
    /// A straight cut across it, `size` back along each side.
    #[default]
    Chamfer,
    /// A round of radius `size`, tangent to both sides.
    Round,
    /// A square taken out, `size` along each side.
    Notch,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BreakCorner {
    pub base: ObjectId,
    /// The short edges across the sheet at its corners; a flat face stands for every
    /// free corner of its own.
    pub edges: Vec<Target>,
    /// How: not named `kind`, which a saved feature's tag already is.
    #[serde(default)]
    pub corner: CornerKind,
    /// mm.
    pub size: f64,
}

/// The shape cut where two bends meet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReliefShape {
    /// A circle where the bends' lines cross.
    #[default]
    Circular,
    /// A square there, its sides along the bends.
    Square,
    /// A slot from there in towards the panel.
    Obround,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CornerRelief {
    pub base: ObjectId,
    /// At each corner, the short edge across the sheet where two bends meet; a flat
    /// face stands for every such corner of its own.
    pub corners: Vec<Target>,
    #[serde(default)]
    pub shape: ReliefShape,
    /// A circle's or slot's radius, half a square's side, mm; none: enough to take
    /// the sharp corner there off, by half the thickness.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    /// The rules of bends that have their own: it is placed in the flat
    /// (`BendRules`).
    #[serde(default, skip_serializing_if = "BendRules::is_empty")]
    pub own: BendRules,
}

fn refuse(summary: impl Into<cad_words::Text>, message: impl Into<cad_words::Text>) -> BuildError {
    BuildError::new(summary, message)
}

fn occt(words: impl Into<cad_words::Text>) -> impl FnOnce(cad_occt::OcctError) -> BuildError {
    let words = words.into();
    move |e| occt_failure(e, words::DOES_NOT_BUILD, words)
}

const NOT_A_CORNER: cad_words::Msg = words::PICK_THE_SHORT_EDGE_ACROSS_THE;

/// What an edge across the sheet says of its corner: the panel, and the corner on
/// the panel's plane.
struct At {
    panel: u32,
    corner: [f64; 3],
    vertex: u32,
}

/// The flat face at one end of `edge` that it runs square to, and that end. The
/// edge is the sheet's thickness long: a long edge is square to a wall, too.
fn panel_at(shape: &NamedShape, edge: u32, thickness: f64) -> Option<At> {
    let t = &shape.topology;
    let e = &t.edges[edge as usize - 1];
    if e.degenerated || e.curve != 0 || (e.length - thickness).abs() > 1e-6 {
        return None;
    }
    let d = unit(e.direction)?;
    let mut best: Option<(f64, At)> = None;
    for (vertex, point) in [(e.first_vertex, e.start), (e.last_vertex, e.end)] {
        for &o in t.edges_of_vertex(vertex) {
            if o == edge {
                continue;
            }
            for &f in t.faces_of_edge(o) {
                let info = &t.faces[f as usize - 1];
                if info.surface != 0 || dot(info.direction, d).abs() < 1.0 - 1e-6 {
                    continue;
                }
                let area = shape.shape.face_props(f).map_or(0.0, |(a, _)| a);
                if best.as_ref().is_none_or(|(a, _)| area > *a) {
                    best = Some((
                        area,
                        At {
                            panel: f,
                            corner: point,
                            vertex,
                        },
                    ));
                }
            }
        }
    }
    best.map(|(_, a)| a)
}

/// The normal of the panel `edge` runs square to, when it is a short edge across the
/// sheet: the corner a laser cuts, which Fillet and Chamfer may take on a sheet too.
pub(crate) fn across_normal(shape: &NamedShape, edge: u32, thickness: f64) -> Option<[f64; 3]> {
    let at = panel_at(shape, edge, thickness)?;
    unit(shape.topology.faces[at.panel as usize - 1].direction)
}

/// A plane on a panel, x along `x`, its normal out of it.
fn plane_on(at: [f64; 3], normal: [f64; 3], x: [f64; 3]) -> Plane {
    Plane {
        origin: at,
        x_axis: x,
        y_axis: cross(normal, x),
        normal,
    }
}

/// `curves` in `plane` as a solid through the sheet there.
#[allow(clippy::too_many_arguments)]
fn through(
    feature: u64,
    k: u64,
    plane: &Plane,
    curves: &[Cv],
    thickness: f64,
    cancel: &Cancel,
) -> Result<NamedShape, BuildError> {
    let id = IdHasher::new("sheet.corner.tool")
        .number(feature)
        .number(k)
        .finish()
        .0 as u64;
    // exactly through the sheet and no further: anything more clips what lies just
    // beyond, the next wall across a corner's gap
    let wire = closed_wire(id, curves, plane, [0.0; 3])?;
    let faces = faces_of(id, plane, &wire, cancel)?;
    let swept = prism(&faces.shape, scaled(plane.normal, -thickness), cancel)
        .map_err(occt(words::THE_CORNER_COULD_NOT_BE_CUT))?;
    NamedShape::roots(id, swept.shape)
        .map(|tool| tool.owned_by(feature))
        .map_err(naming_failure)
}

/// A corner of a panel a cut can take off: both its sides free edges of the sheet.
struct Corner {
    at: At,
    /// Its two sides, each with its way from the corner and its length.
    sides: [(u32, [f64; 3], f64); 2],
}

/// The corner at `edge`, the short edge across the sheet there, or why it is not one.
fn corner_at(body: &Body, edge: u32, thickness: f64, size: f64) -> Result<Corner, BuildError> {
    let t = &body.shape.topology;
    let at = panel_at(&body.shape, edge, thickness)
        .ok_or_else(|| refuse(words::NOT_A_CORNER, NOT_A_CORNER))?;
    let of_panel = t.edges_of_face(at.panel);
    let sides: Vec<u32> = t
        .edges_of_vertex(at.vertex)
        .iter()
        .copied()
        .filter(|e| of_panel.contains(e))
        .collect();
    let [a, b] = sides.as_slice() else {
        return Err(refuse(words::NOT_A_CORNER, NOT_A_CORNER));
    };
    let side = |i: u32| {
        let e = &t.edges[i as usize - 1];
        let far = if norm(sub(e.start, at.corner)) < norm(sub(e.end, at.corner)) {
            e.end
        } else {
            e.start
        };
        (e.curve == 0)
            .then(|| unit(sub(far, at.corner)))
            .flatten()
            .map(|d| (i, d, e.length))
    };
    let (Some(s1), Some(s2)) = (side(*a), side(*b)) else {
        return Err(refuse(
            words::NOT_A_CORNER,
            words::BOTH_SIDES_OF_THAT_CORNER_MUST,
        ));
    };
    // a side a bend starts from is no edge of the sheet: a cut there would run into
    // the bend and leave a step in it
    let at_bend = [*a, *b].iter().any(|i| {
        t.faces_of_edge(*i)
            .iter()
            .any(|f| t.faces[*f as usize - 1].surface != 0)
    });
    if at_bend {
        return Err(refuse(
            words::AT_A_BEND,
            words::A_BEND_STARTS_AT_THAT_CORNER,
        ));
    }
    let angle = dot(s1.1, s2.1).clamp(-1.0, 1.0).acos();
    if angle < 1e-3 || PI - angle < 1e-3 {
        return Err(refuse(words::NOT_A_CORNER, NOT_A_CORNER));
    }
    // which side of the two the panel lies: a point just in along the bisector
    let bis = unit(add(s1.1, s2.1)).ok_or_else(|| refuse(words::NOT_A_CORNER, NOT_A_CORNER))?;
    let probe = add(
        at.corner,
        scaled(bis, (size / 4.0).min(s1.2.min(s2.2) / 4.0)),
    );
    let inside = body
        .shape
        .shape
        .sub_shape(Kind::Face, at.panel)
        .and_then(|f| f.distances_of(&[probe]))
        .map_err(occt(words::A_PANEL_COULD_NOT_BE_READ))?
        .first()
        .is_some_and(|d| *d < 1e-6);
    if !inside {
        return Err(refuse(
            words::INSIDE_CORNER,
            words::THAT_IS_AN_INSIDE_CORNER_BREAK,
        ));
    }
    Ok(Corner {
        at,
        sides: [s1, s2],
    })
}

/// The edges across the sheet at the corners of flat `face`: those from its vertices
/// when it is a side of the panel, those on its outline when it is one of the thin
/// walls. Which of them are corners that can be taken off, `corner_at` says.
fn across_of_face(shape: &NamedShape, face: u32, thickness: f64) -> Vec<u32> {
    let t = &shape.topology;
    let normal = t.faces[face as usize - 1].direction;
    let short = |i: u32| {
        let e = &t.edges[i as usize - 1];
        e.curve == 0 && !e.degenerated && (e.length - thickness).abs() <= 1e-6
    };
    let square = |i: u32| {
        unit(t.edges[i as usize - 1].direction).is_some_and(|d| dot(d, normal).abs() > 1.0 - 1e-6)
    };
    let mut out: Vec<u32> = vec![];
    for &e in t.edges_of_face(face) {
        let info = &t.edges[e as usize - 1];
        for vertex in [info.first_vertex, info.last_vertex] {
            for &o in t.edges_of_vertex(vertex) {
                if short(o) && square(o) && !out.contains(&o) {
                    out.push(o);
                }
            }
        }
    }
    if out.is_empty() {
        out.extend(t.edges_of_face(face).iter().copied().filter(|e| short(*e)));
    }
    out
}

/// The body the corners picked are on, and the edges and the faces among them,
/// by their numbers on it.
fn picked<'a>(
    cx: &Cx<'a>,
    targets: &[Target],
    input: &'static str,
    face: cad_words::Msg,
    edge: cad_words::Msg,
) -> Result<(Option<&'a Body>, Vec<u32>, Vec<u32>), BuildError> {
    let mut picks = vec![];
    let mut on: Option<&Body> = None;
    let (mut edges, mut faces): (Vec<u32>, Vec<u32>) = (vec![], vec![]);
    for (k, t) in targets.iter().enumerate() {
        let what = if t.kind() == Kind::Face { face } else { edge };
        let (mut pick, at) = cx.as_last(t).pick(cx.bodies, input, k, what, true);
        cx.refresh(t, at.as_ref().map(|(b, _)| *b), &pick.verdict);
        cx.verdicts
            .borrow_mut()
            .push((t.clone(), pick.verdict.clone()));
        if let Some((body, found)) = at {
            match on {
                Some(b) if b.id != body.id => {
                    pick.problem = Some(words::ITS_CORNERS_ARE_ALL_ON_ONE.into());
                }
                _ => {
                    on = Some(body);
                    match t.kind() {
                        Kind::Face => faces.extend(found),
                        _ => edges.extend(found),
                    }
                }
            }
        }
        picks.push(pick);
    }
    match refused(&picks) {
        Some(e) => Err(e),
        None => Ok((on, edges, faces)),
    }
}

/// One number for a panel's side whichever face of the sheet it is read on: `side`, or
/// the edge straight `through` the sheet from it where that is numbered lower. A corner
/// is read on whichever face its panel came from, and two on one side may come from
/// either.
fn either_face(shape: &NamedShape, side: u32, through: [f64; 3]) -> u32 {
    let t = &shape.topology;
    let to = add(t.edges[side as usize - 1].middle, through);
    t.faces_of_edge(side)
        .iter()
        .flat_map(|&f| t.edges_of_face(f))
        .copied()
        .find(|&e| norm(sub(t.edges[e as usize - 1].middle, to)) < 1e-6)
        .map_or(side, |e| e.min(side))
}

/// Takes the corners off.
pub fn break_corner(
    feature: u64,
    x: &BreakCorner,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    if !x.size.is_finite() || x.size <= 0.0 {
        return Err(refuse(words::NO_SIZE, words::TYPE_HOW_MUCH_OF_THE_CORNER));
    }
    if x.edges.is_empty() {
        return Err(refuse(words::NO_CORNERS, words::PICK_THE_CORNERS_TO_BREAK));
    }
    let (on, mut edges, faces) = picked(
        cx,
        &x.edges,
        "edges",
        words::THE_FACE_IT_BREAKS,
        words::THE_EDGE_IT_BREAKS,
    )?;
    let body = on.ok_or_else(|| {
        refuse(
            words::MISSING_GEOMETRY,
            words::SOMETHING_IT_WAS_GIVEN_IS_GONE,
        )
    })?;
    let Some(sheet) = body.sheet.as_deref() else {
        return Err(refuse(
            words::NOT_SHEET_METAL,
            words::BREAK_CORNER_WORKS_ON_A_SHEET,
        ));
    };
    let thickness = sheet.thickness;
    // an edge picked is that corner or a refusal; a face has those it has
    edges.sort_unstable();
    edges.dedup();
    let mut corners: Vec<(u32, Corner)> = vec![];
    for &edge in &edges {
        corners.push((edge, corner_at(body, edge, thickness, x.size)?));
    }
    let t = &body.shape.topology;
    // how far along each side a corner's cut runs, and whether its sides can take it
    let along_of = |c: &Corner| match x.corner {
        CornerKind::Chamfer | CornerKind::Notch => x.size,
        CornerKind::Round => {
            let angle = dot(c.sides[0].1, c.sides[1].1).clamp(-1.0, 1.0).acos();
            x.size / (angle / 2.0).tan()
        }
    };
    let fits = |c: &Corner| along_of(c) < c.sides[0].2.min(c.sides[1].2) - 1e-6;
    for &face in &faces {
        if t.faces[face as usize - 1].surface != 0 {
            return Err(refuse(words::NOT_FLAT, words::PICK_A_FLAT_FACE_OF_THE));
        }
        // a corner too small to take the size is left as it is (the ear beside a
        // wall's mitre, say): the face stands for those that can
        let (mut any, mut too_small) = (false, false);
        for edge in across_of_face(&body.shape, face, thickness) {
            let Ok(corner) = corner_at(body, edge, thickness, x.size) else {
                continue;
            };
            if !fits(&corner) {
                too_small = true;
                continue;
            }
            any = true;
            if !corners.iter().any(|(e, _)| *e == edge) {
                corners.push((edge, corner));
            }
        }
        if !any {
            return Err(if too_small {
                refuse(words::TOO_BIG, words::THAT_IS_TOO_BIG_FOR_EVERY)
            } else {
                refuse(words::NO_CORNERS, words::THAT_FACE_HAS_NO_CORNER_BETWEEN)
            });
        }
    }
    let mut out = body.shape.clone();
    let mut taken: HashMap<u32, f64> = HashMap::new();
    for (k, (_, corner)) in corners.iter().enumerate() {
        let at = &corner.at;
        let [(side1, d1, l1), (side2, d2, l2)] = corner.sides;
        let info = &t.faces[at.panel as usize - 1];
        let n = info.direction;
        let plane = plane_on(at.corner, n, d1);
        let to2 = |d: [f64; 3]| [dot(d, plane.x_axis), dot(d, plane.y_axis)];
        let (u1, u2) = (to2(d1), to2(d2));
        let angle = dot(d1, d2).clamp(-1.0, 1.0).acos();
        let bis = unit(add(d1, d2)).ok_or_else(|| refuse(words::NOT_A_CORNER, NOT_A_CORNER))?;
        let along = along_of(corner);
        if !fits(corner) {
            return Err(refuse(
                words::TOO_BIG,
                words::that_is_too_big_for_this(super::trimmed(along), super::trimmed(l1.min(l2))),
            ));
        }
        // two corners on one side share it; meeting exactly is a full round
        for (side, length) in [(side1, l1), (side2, l2)] {
            let used = taken
                .entry(either_face(&body.shape, side, scaled(n, -thickness)))
                .or_default();
            *used += along;
            if *used > length + 1e-6 {
                return Err(refuse(
                    words::TOO_BIG,
                    words::that_is_too_big_its_corners(
                        super::trimmed(length),
                        super::trimmed(*used),
                    ),
                ));
            }
        }
        let at1 = |s: f64| [u1[0] * s, u1[1] * s];
        let at2 = |s: f64| [u2[0] * s, u2[1] * s];
        // the point the cutter closes on, outside the corner
        let margin = sheet.thickness.clamp(0.1, 1.0);
        let out_at = [-(u1[0] + u2[0]) * margin, -(u1[1] + u2[1]) * margin];
        let curves: Vec<Cv> = match x.corner {
            CornerKind::Chamfer => vec![
                Cv::Line(at1(along), at2(along)),
                Cv::Line(at2(along), out_at),
                Cv::Line(out_at, at1(along)),
            ],
            CornerKind::Notch => {
                let inner = [(u1[0] + u2[0]) * x.size, (u1[1] + u2[1]) * x.size];
                vec![
                    Cv::Line(at1(along), inner),
                    Cv::Line(inner, at2(along)),
                    Cv::Line(at2(along), out_at),
                    Cv::Line(out_at, at1(along)),
                ]
            }
            CornerKind::Round => {
                let b2 = to2(bis);
                let reach = x.size / (angle / 2.0).sin();
                let c = [b2[0] * reach, b2[1] * reach];
                let (p, q) = (at1(along), at2(along));
                let angle_of = |v: [f64; 2]| (v[1] - c[1]).atan2(v[0] - c[0]);
                let a0 = angle_of(p);
                let mut sweep = (angle_of(q) - a0).rem_euclid(TAU);
                if sweep > PI {
                    sweep -= TAU;
                }
                vec![
                    Cv::Arc {
                        c,
                        r: x.size,
                        a0,
                        sweep,
                    },
                    Cv::Line(q, out_at),
                    Cv::Line(out_at, p),
                ]
            }
        };
        let tool = through(feature, k as u64, &plane, &curves, sheet.thickness, cancel)?;
        out = boolean_unchecked(
            feature,
            Boolean::Cut,
            &format!("corner.{k}"),
            words::CORNER,
            &[&out],
            &[&tool],
            cancel,
        )?;
    }
    let out = refined(feature, "corner.refine", &out, words::CORNER)?;
    if out.shape.solids() != 1 {
        return Err(refuse(words::IN_TWO, words::THAT_WOULD_CUT_THE_SHEET_IN));
    }
    Ok(cx.bodies.with(body.id, feature, out))
}

/// A bend's lines where it leaves a panel.
struct BendAt {
    bend: u64,
    /// A point on the line it starts on, and the line's way.
    entry: [f64; 3],
    w: [f64; 3],
    /// The way it goes in the flat, and how long it comes to there.
    along: [f64; 3],
    length: f64,
    /// How far along the line it runs.
    run: f64,
}

/// The bends that start from panel `root`, one entry each.
fn bends_from(
    shape: &NamedShape,
    root: u32,
    laid: &HashMap<u32, Laid>,
    lengths: &HashMap<u64, f64>,
) -> Vec<BendAt> {
    let t = &shape.topology;
    let mut out: Vec<BendAt> = vec![];
    for &edge in t.edges_of_face(root) {
        for &g in t.faces_of_edge(edge) {
            if g == root {
                continue;
            }
            let Some(lay) = laid.get(&g) else {
                continue;
            };
            let Some(r) = &lay.round else {
                continue;
            };
            let Some(&length) = lengths.get(&r.bend) else {
                continue;
            };
            let e = &t.edges[edge as usize - 1];
            let run = e.length;
            match out.iter_mut().find(|b| b.bend == r.bend) {
                Some(b) if b.run >= run => {}
                Some(b) => {
                    b.entry = r.entry;
                    b.run = run;
                }
                None => out.push(BendAt {
                    bend: r.bend,
                    entry: r.entry,
                    w: r.w,
                    along: r.along,
                    length,
                    run,
                }),
            }
        }
    }
    out
}

/// Where two bends meet near an edge.
struct Crossing {
    /// Where their lines in the flat cross.
    centre: [f64; 3],
    /// From there to the panel's own corner, and how far that is.
    inward: [f64; 3],
    reach: f64,
    /// The first bend's way in the flat: a square's side.
    x_way: [f64; 3],
    /// How big a relief there is room for.
    room: f64,
}

/// The two nearest bends of a panel that are not parallel, if `e` is at where they
/// meet: within a bend's length and a little of where their lines cross.
fn crossing(
    bends: &[BendAt],
    e: &cad_occt::EdgeInfo,
    n: [f64; 3],
    thickness: f64,
) -> Option<Crossing> {
    let mid = scaled(add(e.start, e.end), 0.5);
    let mut near: Vec<(f64, &BendAt)> = bends
        .iter()
        .map(|b| {
            let q = sub(mid, b.entry);
            (norm(sub(q, scaled(b.w, dot(q, b.w)))), b)
        })
        .collect();
    near.sort_by(|p, q| p.0.total_cmp(&q.0));
    let &(_, first) = near.first()?;
    let &(_, second) = near
        .iter()
        .skip(1)
        .find(|(_, b)| norm(cross(b.w, first.w)) > 1e-6)?;
    let p1 = add(first.entry, scaled(first.along, first.length / 2.0));
    let p2 = add(second.entry, scaled(second.along, second.length / 2.0));
    let denom = dot(cross(first.w, second.w), n);
    if denom.abs() < 1e-9 {
        return None;
    }
    let s = dot(cross(sub(p2, p1), second.w), n) / denom;
    let centre = add(p1, scaled(first.w, s));
    // on the panel's plane, the edge's nearer end must be at the corner, its further
    // one the corner the relief reaches
    let flat = |p: [f64; 3]| {
        let q = sub(p, centre);
        norm(sub(q, scaled(n, dot(q, n))))
    };
    let (d0, d1) = (flat(e.start), flat(e.end));
    let limit = first.length.max(second.length) + 4.0 * thickness;
    if d0.min(d1) > limit {
        return None;
    }
    let far = if d0 >= d1 { e.start } else { e.end };
    let q = sub(far, centre);
    let toward = sub(q, scaled(n, dot(q, n)));
    let reach = norm(toward).min(limit);
    Some(Crossing {
        centre,
        inward: unit(toward).unwrap_or(first.along),
        reach,
        x_way: first.along,
        room: first.run.min(second.run) / 2.0,
    })
}

/// Cuts each corner's relief.
pub fn corner_relief(
    feature: u64,
    x: &CornerRelief,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    if x.corners.is_empty() {
        return Err(refuse(
            words::NO_CORNERS,
            words::PICK_THE_CORNERS_TO_RELIEVE,
        ));
    }
    if x.size.is_some_and(|s| !s.is_finite() || s <= 0.0) {
        return Err(refuse(words::NO_SIZE, words::A_RELIEFS_SIZE_MUST_BE_MORE));
    }
    let (body, edges, faces) = picked(
        cx,
        &x.corners,
        "corners",
        words::THE_FACE_IT_RELIEVES,
        words::THE_EDGE_IT_RELIEVES,
    )?;
    let body = body.ok_or_else(|| {
        refuse(
            words::MISSING_GEOMETRY,
            words::SOMETHING_IT_WAS_GIVEN_IS_GONE,
        )
    })?;
    let Some(sheet) = body.sheet.as_deref() else {
        return Err(refuse(
            words::NOT_SHEET_METAL,
            words::CORNER_RELIEF_WORKS_ON_A_SHEET,
        ));
    };
    let lengths = lengths_of(sheet, &x.own)?;
    let not_there = || refuse(words::NO_CORNER, words::PICK_THE_SHORT_EDGE_AT_A);
    // each worked out on the sheet as it was, its place in the flat its own
    let t = &body.shape.topology;
    let mut at: Vec<(u32, Crossing)> = vec![];
    // the same corner named twice, by an edge and its face or by two edges of what
    // is cut there already, is relieved once, out to the furthest of them; the
    // face may be either side of the sheet, whichever the edge was read on
    let mut take = |panel: u32, c: Crossing| {
        let n = t_normal(&body.shape, panel);
        let same = |o: &Crossing| {
            let d = sub(o.centre, c.centre);
            let through = dot(d, n);
            through.abs() < sheet.thickness + 1e-6 && norm(sub(d, scaled(n, through))) < 1e-6
        };
        match at.iter_mut().find(|(_, o)| same(o)) {
            Some((_, o)) if o.reach >= c.reach => {}
            Some(o) => *o = (panel, c),
            None => at.push((panel, c)),
        }
    };
    for face in &faces {
        let n = t_normal(&body.shape, *face);
        let bends = walk(&body.shape, sheet, &lengths, *face)
            .map(|laid| bends_from(&body.shape, *face, &laid, &lengths))
            .unwrap_or_default();
        let mut any = false;
        for edge in across_of_face(&body.shape, *face, sheet.thickness) {
            let e = &t.edges[edge as usize - 1];
            if let Some(c) = crossing(&bends, e, n, sheet.thickness) {
                take(*face, c);
                any = true;
            }
        }
        if !any {
            return Err(refuse(
                words::NO_CORNER,
                words::NO_CORNER_OF_THAT_FACE_IS_WHERE,
            ));
        }
    }
    for edge in &edges {
        let e = &t.edges[*edge as usize - 1];
        // any short edge there will do: the panels at its ends, largest first
        let mut panels: Vec<(f64, u32)> = vec![];
        for vertex in [e.first_vertex, e.last_vertex] {
            for &o in t.edges_of_vertex(vertex) {
                for &f in t.faces_of_edge(o) {
                    if t.faces[f as usize - 1].surface == 0 && !panels.iter().any(|(_, p)| *p == f)
                    {
                        let area = body.shape.shape.face_props(f).map_or(0.0, |(a, _)| a);
                        panels.push((area, f));
                    }
                }
            }
        }
        panels.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut placed = None;
        for (_, panel) in panels {
            let Ok(laid) = walk(&body.shape, sheet, &lengths, panel) else {
                continue;
            };
            let bends = bends_from(&body.shape, panel, &laid, &lengths);
            let n = t_normal(&body.shape, panel);
            if let Some(found) = crossing(&bends, e, n, sheet.thickness) {
                placed = Some((panel, found));
                break;
            }
        }
        let (panel, c) = placed.ok_or_else(not_there)?;
        take(panel, c);
    }
    let mut work: Vec<(u32, Crossing, f64)> = vec![];
    for (panel, c) in at {
        let size = x.size.unwrap_or(c.reach + sheet.thickness / 2.0);
        if size >= c.room {
            return Err(refuse(
                words::TOO_BIG,
                words::a_relief_of_size_mm_is(super::trimmed(c.room * 2.0), super::trimmed(size)),
            ));
        }
        work.push((panel, c, size));
    }
    let mut outlines: Vec<Outline> = vec![];
    for (k, (panel, c, size)) in work.iter().enumerate() {
        let (inward, reach) = (&c.inward, &c.reach);
        let info = &body.shape.topology.faces[*panel as usize - 1];
        let n = info.direction;
        let plane = plane_on(c.centre, n, c.x_way);
        let curves: Vec<Cv> = match x.shape {
            ReliefShape::Circular => vec![
                Cv::Arc {
                    c: [0.0, 0.0],
                    r: *size,
                    a0: 0.0,
                    sweep: PI,
                },
                Cv::Arc {
                    c: [0.0, 0.0],
                    r: *size,
                    a0: PI,
                    sweep: PI,
                },
            ],
            ReliefShape::Square => {
                let s = *size;
                vec![
                    Cv::Line([-s, -s], [s, -s]),
                    Cv::Line([s, -s], [s, s]),
                    Cv::Line([s, s], [-s, s]),
                    Cv::Line([-s, s], [-s, -s]),
                ]
            }
            ReliefShape::Obround => {
                // from the bends' crossing in along the corner, to past the panel's
                // own corner by its radius
                let r = *size;
                let v = [dot(*inward, plane.x_axis), dot(*inward, plane.y_axis)];
                let a = (v[1]).atan2(v[0]);
                let side = [-v[1] * r, v[0] * r];
                let far = [v[0] * reach, v[1] * reach];
                vec![
                    Cv::Line([side[0], side[1]], [side[0] + far[0], side[1] + far[1]]),
                    Cv::Arc {
                        c: far,
                        r,
                        a0: a + PI / 2.0,
                        sweep: -PI,
                    },
                    Cv::Line([far[0] - side[0], far[1] - side[1]], [-side[0], -side[1]]),
                    Cv::Arc {
                        c: [0.0, 0.0],
                        r,
                        a0: a - PI / 2.0,
                        sweep: -PI,
                    },
                ]
            }
        };
        let id = IdHasher::new("sheet.relief.outline")
            .number(feature)
            .number(k as u64)
            .finish()
            .0 as u64;
        let wire = closed_wire(id, &curves, &plane, [0.0; 3])?;
        let outline = faces_of(id, &plane, &wire, cancel)?;
        outlines.push(Outline {
            panel: *panel,
            at: c.centre,
            // a square's own corner, a slot's far end
            reach: size * std::f64::consts::SQRT_2 + reach,
            shape: outline.shape,
        });
    }
    // a panel's corners in one cut, far quicker than one each; picked
    // by their edges, one each as they always were, so what refers to what a saved
    // relief left still finds it
    let (sets, cuts) = match faces.is_empty() {
        true => (outlines.into_iter().map(|o| vec![o]).collect(), Cuts::Each),
        false => (clear_of_each_other(outlines), Cuts::Together),
    };
    let mut out_body = body.clone();
    for set in sets {
        let Some(first) = set.first() else { continue };
        let info = &body.shape.topology.faces[first.panel as usize - 1];
        // the sheet as it is by now, found again from the same panel's plane
        let root = same_panel(&out_body.shape, info).ok_or_else(not_there)?;
        let all = Shape::compound(set.iter().map(|o| &o.shape))
            .map_err(occt(words::THE_CORNER_COULD_NOT_BE_CUT))?;
        let flat = match set.as_slice() {
            [one] => &one.shape,
            _ => &all,
        };
        out_body.shape = cut_flat(feature, &out_body, root, flat, &x.own, cuts, cancel)?;
    }
    Ok(cx.bodies.with(body.id, feature, out_body.shape))
}

fn t_normal(shape: &NamedShape, f: u32) -> [f64; 3] {
    shape.topology.faces[f as usize - 1].direction
}

/// A panel found again on the sheet as it now is: its plane and a place on it.
fn same_panel(shape: &NamedShape, was: &cad_occt::FaceInfo) -> Option<u32> {
    let t = &shape.topology;
    let mut best: Option<(f64, u32)> = None;
    for i in 1..=t.faces.len() as u32 {
        let f = &t.faces[i as usize - 1];
        if f.surface != 0
            || dot(f.direction, was.direction) < 1.0 - 1e-6
            || dot(sub(f.location, was.location), was.direction).abs() > 1e-6
        {
            continue;
        }
        let area = shape.shape.face_props(i).map_or(0.0, |(a, _)| a);
        if best.is_none_or(|b| area > b.0) {
            best = Some((area, i));
        }
    }
    best.map(|b| b.1)
}
