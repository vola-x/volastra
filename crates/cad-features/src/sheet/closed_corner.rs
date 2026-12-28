//! Closed Corner: two flanges' walls that stop short of each other
//! at a corner made to meet. A wall is picked by its flat side, for every corner it has,
//! or by its end at one, the narrow face across the sheet (in a gap a millimetre wide,
//! hard to reach); the wall it meets is found: the nearest end of another wall.
//!
//! Every end stays square to its own wall, which is what a laser cuts and what the flat
//! holds a body to. So an end is one line across its wall, worked out from where the
//! other wall's faces cross it, and the wall is grown or cut to it:
//!
//! - Butt: both stop at the line where the walls' inner faces meet, the gap apart there.
//! - Overlap: the wall picked runs on to the other's outer face, and the other stops the
//!   gap short of it.
//! - Underlap: the wall picked stops the gap short of the other, which runs on past it.

use super::normal_cut::polygon_face;
use super::{add, cross, dot, norm, scaled, sub, unit};
use crate::bodies::{Bodies, boolean_unchecked, naming_failure, occt_failure, refined};
use crate::resolve::{Cx, faces_of_body};
use crate::target::{Target, refused};
use cad_model::{BuildError, ObjectId};
use cad_occt::{Boolean, Cancel, Kind, prism};
use cad_topo::{IdHasher, NamedShape};
use cad_words::features::sheet_closed_corner as words;
use serde::{Deserialize, Serialize};

/// How two walls meet at a corner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CornerMeet {
    Butt,
    #[default]
    Overlap,
    Underlap,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClosedCorner {
    pub base: ObjectId,
    /// The ends of the walls to close, one or both of a corner's.
    pub faces: Vec<Target>,
    #[serde(default)]
    pub meet: CornerMeet,
    /// Between the two walls, mm.
    pub gap: f64,
}

/// Smaller than anything a part means, larger than arithmetic's noise.
const TINY: f64 = 1e-7;
/// Parallel, or at right angles, to this.
const SQUARE: f64 = 1e-5;
const CLASH: f64 = 1e-3;
/// The other wall's end is looked for this many thicknesses away: past it, two walls
/// are not one corner's.
const NEAR: f64 = 12.0;
/// How far from parallel a wall runs to another it meets, as a sine.
const ACROSS: f64 = 0.1;

fn refuse(summary: impl Into<cad_words::Text>, message: impl Into<cad_words::Text>) -> BuildError {
    BuildError::new(summary, message)
}

fn occt(e: cad_occt::OcctError) -> BuildError {
    occt_failure(
        e,
        words::DOES_NOT_BUILD,
        words::THE_CORNER_COULD_NOT_BE_CLOSED,
    )
}

/// A wall's end: the face, and each of the wall's two sides with the edge it shares
/// with it.
#[derive(Clone, Debug)]
struct WallEnd {
    face: u32,
    /// Out of the end, along the wall.
    out: [f64; 3],
    sides: [Side; 2],
}

impl WallEnd {
    /// The way it runs, up the corner.
    fn run(&self) -> [f64; 3] {
        unit(cross(self.out, self.sides[0].normal)).unwrap_or([0.0; 3])
    }
}

#[derive(Clone, Copy, Debug)]
struct Side {
    face: u32,
    normal: [f64; 3],
    at: [f64; 3],
    /// The edge's two ends, and which way the wall's own edge runs on from each.
    ends: [([f64; 3], [f64; 3]); 2],
}

/// The end of a wall face `f` is, if it is one: flat, between two parallel faces of a
/// sheet `thickness` apart.
fn wall_end(shape: &NamedShape, f: u32, thickness: f64) -> Option<WallEnd> {
    let t = &shape.topology;
    let info = &t.faces[f as usize - 1];
    if info.surface != 0 {
        return None;
    }
    let out = info.direction;
    let mut sides: Vec<Side> = vec![];
    for &edge in t.edges_of_face(f) {
        let e = &t.edges[edge as usize - 1];
        if e.degenerated || e.curve != 0 {
            continue;
        }
        for &g in t.faces_of_edge(edge) {
            let s = &t.faces[g as usize - 1];
            if g == f || s.surface != 0 || dot(s.direction, out).abs() > SQUARE {
                continue;
            }
            // which way the side's outline carries on from the edge's end
            let on_from = |vertex: u32, p: [f64; 3]| -> [f64; 3] {
                t.edges_of_face(g)
                    .iter()
                    .filter(|o| **o != edge)
                    .map(|o| &t.edges[*o as usize - 1])
                    .find(|o| o.curve == 0 && (o.first_vertex == vertex || o.last_vertex == vertex))
                    .and_then(|o| {
                        let far = if o.first_vertex == vertex {
                            o.end
                        } else {
                            o.start
                        };
                        unit(sub(p, far))
                    })
                    .filter(|d| dot(*d, out) > 0.5)
                    .unwrap_or(out)
            };
            sides.push(Side {
                face: g,
                normal: s.direction,
                at: s.location,
                ends: [
                    (e.start, on_from(e.first_vertex, e.start)),
                    (e.end, on_from(e.last_vertex, e.end)),
                ],
            });
        }
    }
    for (i, a) in sides.iter().enumerate() {
        for b in &sides[i + 1..] {
            if dot(a.normal, b.normal) < -1.0 + SQUARE
                && (dot(sub(a.at, b.at), a.normal) - thickness).abs() < 1e-4
            {
                return Some(WallEnd {
                    face: f,
                    out,
                    sides: [*a, *b],
                });
            }
        }
    }
    None
}

/// Two ends run up one corner this nearly side by side, as a cosine: the tops of two
/// walls that lean are not a corner.
const ONE_CORNER: f64 = 0.2;

/// How far `a`'s wall runs on, out of its end, to the plane of `b`'s: negative where it
/// is past it, or going away from it.
fn runs_on(a: &WallEnd, b: &WallEnd) -> f64 {
    let s = &b.sides[0];
    let across = dot(a.out, s.normal);
    dot(sub(s.at, a.sides[0].ends[0].0), s.normal) / across
}

/// Whether one bend joins the two walls themselves: a wall and the panel it is bent up
/// from are no corner.
fn bent_from(shape: &NamedShape, a: &WallEnd, b: &WallEnd) -> bool {
    let t = &shape.topology;
    a.sides
        .iter()
        .flat_map(|s| t.edges_of_face(s.face))
        .flat_map(|e| t.faces_of_edge(*e))
        .filter(|g| t.faces[**g as usize - 1].surface == 1)
        .flat_map(|g| t.edges_of_face(*g))
        .flat_map(|e| t.faces_of_edge(*e))
        .any(|f| b.sides.iter().any(|s| s.face == *f))
}

/// The end of another wall that `end`'s would meet: running on, each reaches the other.
/// Of several, the one running up the corner most nearly beside it, then the nearest: a
/// leaning wall's top is near too.
fn other_end(shape: &NamedShape, end: &WallEnd, thickness: f64) -> Option<WallEnd> {
    let t = &shape.topology;
    let near = NEAR * thickness;
    let mine = shape.shape.sub_shape(Kind::Face, end.face).ok()?;
    let mut best: Option<(f64, WallEnd)> = None;
    for f in 1..=t.faces.len() as u32 {
        if f == end.face {
            continue;
        }
        let Some(w) = wall_end(shape, f, thickness) else {
            continue;
        };
        if dot(w.sides[0].normal, end.sides[0].normal).abs() > 1.0 - 1e-3
            || dot(w.out, end.sides[0].normal).abs() < ACROSS
            || dot(end.out, w.sides[0].normal).abs() < ACROSS
            || dot(end.run(), w.run()).abs() < ONE_CORNER
            || runs_on(end, &w).abs() > near
            || runs_on(&w, end).abs() > near
            || bent_from(shape, end, &w)
        {
            continue;
        }
        let edges: Vec<[f64; 3]> = t
            .edges_of_face(f)
            .iter()
            .flat_map(|e| {
                let e = &t.edges[*e as usize - 1];
                [e.start, e.middle, e.end]
            })
            .collect();
        let Some(away) = mine
            .distances_of(&edges)
            .ok()
            .and_then(|d| d.into_iter().reduce(f64::min))
        else {
            continue;
        };
        let fits = dot(end.run(), w.run()).abs() - away / near;
        if away < near && best.as_ref().is_none_or(|(b, _)| fits > *b) {
            best = Some((fits, w));
        }
    }
    best.map(|(_, w)| w)
}

/// The ends of the wall `side` is a flat side of that have another wall's to meet.
fn ends_of(shape: &NamedShape, side: u32, thickness: f64) -> Vec<WallEnd> {
    let t = &shape.topology;
    let mut out: Vec<WallEnd> = vec![];
    for &edge in t.edges_of_face(side) {
        for &f in t.faces_of_edge(edge) {
            if f == side || out.iter().any(|w| w.face == f) {
                continue;
            }
            let Some(end) = wall_end(shape, f, thickness) else {
                continue;
            };
            let info = &t.faces[side as usize - 1];
            let of_it = end
                .sides
                .iter()
                .any(|s| dot(s.normal, info.direction) > 1.0 - SQUARE);
            // each the other's: a leaning wall's top may find an end, never be its best
            let meets = || {
                other_end(shape, &end, thickness)
                    .and_then(|w| other_end(shape, &w, thickness))
                    .is_some_and(|w| w.face == f)
            };
            if of_it && meets() {
                out.push(end);
            }
        }
    }
    out
}

/// A place a wall stops at: a plane, its normal the way the wall goes.
#[derive(Clone, Copy, Debug)]
struct Stop {
    at: [f64; 3],
    normal: [f64; 3],
}

/// The wall `end` ends, made to stop at `stop`: what to add and what to take away.
fn to_stop(
    end: &WallEnd,
    stop: Stop,
    thickness: f64,
    cancel: &Cancel,
) -> Result<[Vec<cad_occt::Shape>; 2], BuildError> {
    // how far each side's edge has to go, at both its ends, to reach the stop
    let reach = |s: &Side| -> Option<[f64; 2]> {
        let mut out = [0.0; 2];
        for (k, (p, way)) in s.ends.iter().enumerate() {
            let across = dot(*way, stop.normal);
            if across.abs() < 1e-3 {
                return None;
            }
            out[k] = dot(sub(stop.at, *p), stop.normal) / across;
        }
        Some(out)
    };
    let cannot = || refuse(words::DOES_NOT_MEET, words::THOSE_WALLS_DO_NOT_MEET_AT);
    let [a, b] = &end.sides;
    let (ra, rb) = (reach(a).ok_or_else(cannot)?, reach(b).ok_or_else(cannot)?);
    // square to the wall: both sides stop where the first of them has to
    let (side, by) = if ra[0] + ra[1] <= rb[0] + rb[1] {
        (a, ra)
    } else {
        (b, rb)
    };
    let solid = |corners: &[[f64; 3]]| -> Result<cad_occt::Shape, BuildError> {
        let mut apart: Vec<[f64; 3]> = vec![];
        for p in corners {
            if apart.last().is_none_or(|q| norm(sub(*q, *p)) > TINY) {
                apart.push(*p);
            }
        }
        Ok(prism(
            &polygon_face(&apart)?,
            scaled(side.normal, -thickness),
            cancel,
        )
        .map_err(occt)?
        .shape)
    };
    let [(p0, w0), (p1, w1)] = side.ends;
    let (to0, to1) = (add(p0, scaled(w0, by[0])), add(p1, scaled(w1, by[1])));
    let grows = by.iter().any(|d| *d > TINY);
    let shrinks = by.iter().any(|d| *d < -TINY);
    Ok(match (grows, shrinks) {
        (false, false) => [vec![], vec![]],
        (true, false) => [vec![solid(&[p0, to0, to1, p1])?], vec![]],
        (false, true) => [vec![], vec![solid(&[p0, to0, to1, p1])?]],
        // the stop crosses the end (walls that lean out or in): grown one side of
        // where, cut the other
        (true, true) => {
            let off = |p: [f64; 3]| dot(sub(stop.at, p), stop.normal);
            let (d0, d1) = (off(p0), off(p1));
            let at = add(p0, scaled(sub(p1, p0), d0 / (d0 - d1)));
            let first = solid(&[p0, to0, at])?;
            let second = solid(&[at, to1, p1])?;
            if by[0] > 0.0 {
                [vec![first], vec![second]]
            } else {
                [vec![second], vec![first]]
            }
        }
    })
}

/// Closes each corner a wall's end is picked at.
pub fn closed_corner(
    feature: u64,
    x: &ClosedCorner,
    cx: &Cx<'_>,
    cancel: &Cancel,
) -> Result<Bodies, BuildError> {
    if !x.gap.is_finite() || x.gap <= 0.0 {
        return Err(refuse(words::NO_GAP, words::WALLS_AT_A_CORNER_NEED_A));
    }
    if x.faces.is_empty() {
        return Err(refuse(words::NO_FACES, words::PICK_THE_END_OF_A_FLANGES));
    }
    let (picks, body, found) = faces_of_body(cx, &x.faces, words::THE_FACE_IT_EXTENDS);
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
            words::CLOSED_CORNER_WORKS_ON_A_SHEET,
        ));
    };
    let t = sheet.thickness;
    let shape = &body.shape;
    let (mut adds, mut cuts) = (vec![], vec![]);
    let mut done: Vec<u32> = vec![];
    let mut ends: Vec<WallEnd> = vec![];
    for (_, face) in &found {
        match wall_end(shape, *face, t) {
            Some(end) => ends.push(end),
            None => {
                let of_wall = ends_of(shape, *face, t);
                if of_wall.is_empty() {
                    return Err(refuse(
                        words::NOT_AN_END,
                        words::PICK_THE_NARROW_FACE_AT_THE,
                    ));
                }
                ends.extend(of_wall);
            }
        }
    }
    for a in ends {
        // a corner's other end picked too: closed already
        if done.contains(&a.face) {
            continue;
        }
        let b = other_end(shape, &a, t)
            .ok_or_else(|| refuse(words::DOES_NOT_MEET, words::NO_OTHER_WALL_ENDS_NEAR_THAT))?;
        if done.contains(&b.face) {
            return Err(refuse(
                words::DOES_NOT_MEET,
                words::THOSE_WALLS_DO_NOT_MEET_AT,
            ));
        }
        done.extend([a.face, b.face]);
        // a wall's inner side faces the way the other wall runs back from the corner
        let inner_first = |w: &WallEnd, other: &WallEnd| -> [Side; 2] {
            if dot(w.sides[0].normal, other.out) < 0.0 {
                w.sides
            } else {
                [w.sides[1], w.sides[0]]
            }
        };
        let ([a_in, a_out], [b_in, b_out]) = (inner_first(&a, &b), inner_first(&b, &a));
        // each wall's stop, its normal out of the wall it belongs to
        let short = |s: &Side, by: f64| Stop {
            at: add(s.at, scaled(s.normal, by)),
            normal: scaled(s.normal, -1.0),
        };
        let flush = |s: &Side| Stop {
            at: s.at,
            normal: s.normal,
        };
        let (stop_a, stop_b) = match x.meet {
            CornerMeet::Overlap => (flush(&b_out), short(&a_in, x.gap)),
            CornerMeet::Underlap => (short(&b_in, x.gap), flush(&a_out)),
            CornerMeet::Butt => {
                // back from the line the inner faces meet at, half the gap to each
                let between = norm(cross(a_in.normal, b_in.normal));
                let cos = -dot(a_in.normal, b_in.normal);
                let half = (between.atan2(cos) / 2.0).sin();
                if half < 1e-6 {
                    return Err(refuse(
                        words::DOES_NOT_MEET,
                        words::THOSE_WALLS_DO_NOT_MEET_AT,
                    ));
                }
                let back = x.gap / (2.0 * half) * between;
                (short(&b_in, back), short(&a_in, back))
            }
        };
        for (wall, stop) in [(&a, stop_a), (&b, stop_b)] {
            let [add_it, cut_it] = to_stop(wall, stop, t, cancel)?;
            adds.extend(add_it);
            cuts.extend(cut_it);
        }
    }
    if adds.is_empty() && cuts.is_empty() {
        return Err(refuse(
            words::NOTHING_TO_DO,
            words::THOSE_WALLS_MEET_THAT_WAY_ALREADY,
        ));
    }
    let named = |what: &str, shapes: Vec<cad_occt::Shape>| -> Result<Vec<NamedShape>, BuildError> {
        shapes
            .into_iter()
            .enumerate()
            .map(|(k, s)| {
                let id = IdHasher::new(what)
                    .number(feature)
                    .number(k as u64)
                    .finish()
                    .0 as u64;
                Ok(NamedShape::roots(id, s)
                    .map_err(naming_failure)?
                    .owned_by(feature))
            })
            .collect()
    };
    let adds = named("sheet.corner.add", adds)?;
    let cuts = named("sheet.corner.cut", cuts)?;
    let volume = |s: &NamedShape| s.shape.volume().unwrap_or(0.0);
    let mut out = shape.clone();
    for (op, label, tools) in [
        (Boolean::Cut, "corner.cut", &cuts),
        (Boolean::Fuse, "corner.add", &adds),
    ] {
        if tools.is_empty() {
            continue;
        }
        let was = volume(&out);
        out = boolean_unchecked(
            feature,
            op,
            label,
            words::CORNER,
            &[&out],
            &tools.iter().collect::<Vec<_>>(),
            cancel,
        )?;
        if op == Boolean::Fuse && was + tools.iter().map(volume).sum::<f64>() - volume(&out) > CLASH
        {
            return Err(refuse(
                words::RUNS_INTO_THE_SHEET,
                words::THE_WALL_WOULD_RUN_INTO_THE,
            ));
        }
    }
    let out = refined(feature, "corner.refine", &out, words::CORNER)?;
    if out.shape.solids() != 1 {
        return Err(refuse(
            words::DOES_NOT_BUILD,
            words::THE_CORNER_COULD_NOT_BE_CLOSED,
        ));
    }
    Ok(cx.bodies.with(body.id, feature, out))
}
