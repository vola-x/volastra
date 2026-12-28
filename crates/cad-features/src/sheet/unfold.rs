//! The flat: a sheet body laid out flat, the real solid.
//!
//! Only one side of the sheet is read. From a flat face, faces that carry on
//! tangentially are walked: flat, bend, flat. A thickness wall meets that side
//! at a sharp edge, so it is never walked, and what it does to the walked
//! faces' edges is all that matters of it. (The addon's hardest code exists
//! because a side wall merges across a panel and a bend; here it is never read.)
//!
//! A panel moves rigidly about the bends before it, so its curves stay what
//! they are. A point of a bend at angle `u` from where the walk came in lies
//! `u * scale` along the flat from that line, where `scale` is the bend's length
//! over its angle. Going on past a bend is an exact motion: turn back about the
//! axis by the angle crossed, then slide along the flat by the length crossed.
//!
//! The other side is walked the same way and must come to the same outline. A
//! wall not square to the sheet makes them differ, and is refused by place.

use super::{
    Sheet, SheetBend, add, compose, cross, direction, dot, norm, point, scaled, sub, undone, unit,
};
use crate::bodies::Body;
use cad_core::sheet_metal::BendRule;
use cad_occt::geom::{Curve, Frame};
use cad_occt::{
    Cancel, IDENTITY, Kind, Matrix, OcctError, Shape, prism, rotation_matrix, translation,
};
use cad_topo::{NamedShape, name, name_sketch};
use cad_words::features::sheet_unfold as words;
use std::collections::{HashMap, VecDeque};

/// Why a sheet does not lie flat, in words a person can act on.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum Unfold {
    /// It does not lie flat, for this reason, near this place when known.
    #[error("{message}")]
    Refused {
        message: cad_words::Text,
        at: Option<[f64; 3]>,
    },
    #[error("{}", cad_words::features::sheet_unfold::CANCELLED)]
    Cancelled,
}

impl Unfold {
    /// Its words, in the language showing wherever they are drawn.
    pub fn text(&self) -> cad_words::Text {
        match self {
            Unfold::Refused { message, .. } => message.clone(),
            Unfold::Cancelled => cad_words::features::sheet_unfold::CANCELLED.into(),
        }
    }
}

fn refused<T>(message: impl Into<cad_words::Text>, at: Option<[f64; 3]>) -> Result<T, Unfold> {
    Err(Unfold::Refused {
        message: message.into(),
        at,
    })
}

/// An OCCT failure, in words: what failed, then OCCT's own.
fn occt(what: cad_words::Msg) -> impl FnOnce(OcctError) -> Unfold {
    move |e| match e {
        OcctError::Cancelled => Unfold::Cancelled,
        OcctError::Failed(raw) => Unfold::Refused {
            message: words::what_then_occt(raw, what),
            at: None,
        },
    }
}

/// One bend as it lies in the flat.
#[derive(Clone, Debug, PartialEq)]
pub struct FlatBend {
    pub bend: u64,
    /// Its line, in the middle of its length in the flat.
    pub from: [f64; 3],
    pub to: [f64; 3],
    /// Bent towards the side the sheet is laid out from: seen from there, a
    /// valley.
    pub up: bool,
    /// Degrees, the whole bend.
    pub angle: f64,
    /// mm.
    pub radius: f64,
    /// What it comes to in the flat, mm.
    pub allowance: f64,
    /// Mm; none from 179°.
    pub deduction: Option<f64>,
    /// The K in use.
    pub k: f64,
}

/// A sheet laid flat.
#[derive(Clone, Debug)]
pub struct Flat {
    /// The flat solid, on the Top plane: its lower face in it, a panel lying level
    /// above where it was, else turned about the root face's centre (`lying_down`).
    pub shape: NamedShape,
    /// Out of the face it is laid out from; the solid goes against it.
    pub normal: [f64; 3],
    pub bends: Vec<FlatBend>,
    /// Where each outline edge of the folded body landed: what names the flat's lines by
    /// the folded edges they came from (`dxf::FlatLayout::cut_edges`).
    pub laid: Vec<LaidEdge>,
    /// The folded body's face each of its faces was laid from (1-based), where
    /// one is known: what a pick on the flat lights, and what a double-click on
    /// it opens.
    pub faces: Vec<Option<u32>>,
}

/// A sheet's outline as it lies flat, before it is a solid: what the checks read, as a
/// flat that overlaps itself never makes one.
#[derive(Clone, Debug)]
pub struct FlatOutline {
    /// The outline's edges, in the flat's place.
    pub wires: NamedShape,
    /// Out of the face it is laid out from.
    pub normal: [f64; 3],
    pub bends: Vec<FlatBend>,
    /// Where each outline edge of the folded body landed.
    pub laid: Vec<LaidEdge>,
    /// Where a bend meets what it bends from, inside the outline.
    pub seams: Vec<Seam>,
    /// The face it is laid out from; it stays where it is when it lies level.
    pub root: u32,
}

/// A line inside the flat where a bend meets a panel (or another bend): the flat's faces
/// are split along it, so a pick on a bend or a panel lights the feature that made it.
#[derive(Clone, Debug, PartialEq)]
pub struct Seam {
    pub from: [f64; 3],
    pub to: [f64; 3],
    /// The bend's face on the folded body, and a point just off the line on its side.
    pub bend: (u32, [f64; 3]),
    /// What it bends from: its face there, and a point just off the line on its side.
    pub other: (u32, [f64; 3]),
}

/// One edge of the folded sheet's outline, where it landed in the flat.
#[derive(Clone, Debug, PartialEq)]
pub struct LaidEdge {
    /// Which edge of the folded body it is (1-based): what a drawing's reference to the
    /// flat's line along it lasts by, through edits that renumber the flat.
    pub edge: u32,
    /// Its length, mm.
    pub length: f64,
    /// Its middle, in the flat.
    pub middle: [f64; 3],
    /// Its ends in the flat, and the folded body's vertex at each (1-based), what a
    /// reference to a corner of the flat lasts by.
    pub ends: [[f64; 3]; 2],
    pub vertices: [Option<u32>; 2],
    /// The faces of the folded body along it through the thickness: what lights it.
    pub walls: Vec<u32>,
}

/// Parallel enough to be one direction: a hundredth of a micrometre over a
/// millimetre. A real corner is far from it, and a bend's tangent line is
/// made exact.
const TANGENT: f64 = 1e-5;
/// Two ways round to one place agree this well, or it is a closed loop.
const SAME_PLACE: f64 = 1e-5;
/// Both sides' outlines agree this well or a wall is not square to the sheet:
/// the accuracy the flat is held to.
const SQUARE: f64 = 0.01;
/// A closed curve whose points are this near a circle is it: far under [`SQUARE`], and
/// far over what a wrapped circle's own curve strays by.
const ROUND: f64 = 1e-4;
/// An axis or radius found again this closely is that bend.
const SAME_BEND: f64 = 1e-4;

/// How a bend's face is laid out.
#[derive(Clone, Debug)]
pub(super) struct Round {
    /// A point of its axis.
    pub centre: [f64; 3],
    /// Its axis, the way that walks forward.
    pub w: [f64; 3],
    /// From the axis to where the walk came in.
    pub entry_radial: [f64; 3],
    /// A point on the line it came in by.
    pub entry: [f64; 3],
    /// The way the flat goes from that line.
    pub along: [f64; 3],
    /// Length in the flat over angle: mm per radian.
    pub scale: f64,
    concave: bool,
    pub bend: u64,
}

impl Round {
    /// How far round from where the walk came in.
    pub(super) fn angle_of(&self, p: [f64; 3]) -> f64 {
        let d = sub(p, self.centre);
        let radial = sub(d, scaled(self.w, dot(d, self.w)));
        let sin = dot(cross(self.entry_radial, radial), self.w);
        let cos = dot(self.entry_radial, radial);
        let a = sin.atan2(cos);
        // a bend reaches past a half turn (a hem): only just before the entry
        // is it behind it
        if a < -1e-6 {
            a + std::f64::consts::TAU
        } else {
            a.max(0.0)
        }
    }

    /// Where a point of it lies, before its face's motion.
    fn laid(&self, p: [f64; 3]) -> [f64; 3] {
        let u = self.angle_of(p);
        let v = dot(sub(p, self.entry), self.w);
        add(
            add(self.entry, scaled(self.w, v)),
            scaled(self.along, u * self.scale),
        )
    }

    /// The motion of what lies past angle `u`.
    fn past(&self, u: f64) -> Option<Matrix> {
        let back = rotation_matrix(self.centre, self.w, -u)?;
        Some(compose(
            &translation(scaled(self.along, u * self.scale)),
            &back,
        ))
    }
}

/// A walked face: the motion that lays it down and, for a bend, how.
#[derive(Clone, Debug)]
pub(super) struct Laid {
    pub motion: Matrix,
    pub round: Option<Round>,
}

impl Laid {
    pub(super) fn place(&self, p: [f64; 3]) -> [f64; 3] {
        let at = match &self.round {
            Some(r) => r.laid(p),
            None => p,
        };
        point(&self.motion, at)
    }
}

fn is_plane(f: &cad_occt::FaceInfo) -> bool {
    f.surface == 0
}

fn is_cylinder(f: &cad_occt::FaceInfo) -> bool {
    f.surface == 1
}

/// Which face the sheet lies flat from.
fn root_face(shape: &NamedShape, sheet: &Sheet) -> Result<u32, Unfold> {
    let t = &shape.topology;
    let flats = || (1..=t.faces.len() as u32).filter(|&i| is_plane(&t.faces[i as usize - 1]));
    for i in flats() {
        let f = &t.faces[i as usize - 1];
        if dot(sub(sheet.root, f.location), f.direction).abs() > SAME_BEND {
            continue;
        }
        let face = shape
            .shape
            .sub_shape(Kind::Face, i)
            .map_err(occt(words::A_FACE_COULD_NOT_BE_READ))?;
        let d = face
            .distances_of(&[sheet.root])
            .map_err(occt(words::A_FACE_COULD_NOT_BE_READ))?;
        if d.first().is_some_and(|d| *d < SAME_BEND) {
            return Ok(i);
        }
    }
    // a piece of a Cut without that face: its largest
    let mut best = None;
    for i in flats() {
        let (area, _) = shape
            .shape
            .face_props(i)
            .map_err(occt(words::A_FACE_COULD_NOT_BE_READ))?;
        if best.is_none_or(|(a, _)| area > a) {
            best = Some((area, i));
        }
    }
    match best {
        Some((_, i)) => Ok(i),
        None => refused(words::IT_HAS_NO_FLAT_FACE_TO, None),
    }
}

/// A face lies level with the Top plane to this (its normal's cosine off 1).
const LEVEL: f64 = 1e-9;
/// Two panels' areas are the same to this, mm².
const SAME_AREA: f64 = 1e-6;

/// The motion that lays the flat down on the Top plane, after `side` laid it out
/// from `root`: a Base Flange's first
/// panel, which `root` is, is a wall when its profile starts with one (a U drawn
/// leg first), and the flat stood up in that wall's plane. A panel lying level
/// stays where it is, the largest where there are several, the flat laid out from
/// it as from the root, on the same side of the sheet, so a bend's up and down are
/// as before. With none level, the flat turns about the root's centre until it is.
fn lying_down(shape: &NamedShape, side: &HashMap<u32, Laid>, root: u32) -> Result<Matrix, Unfold> {
    let up = cad_core::document::OriginPlane::Top.frame()[3];
    let t = &shape.topology;
    let level = |i: u32| {
        let f = &t.faces[i as usize - 1];
        is_plane(f) && 1.0 - dot(f.direction, up).abs() < LEVEL
    };
    if level(root) {
        return Ok(IDENTITY);
    }
    // the largest level panel; of the same size, the highest, then by where it is,
    // so a renumbering of the faces never picks another
    let mut best: Option<(f64, [f64; 3], u32)> = None;
    for (&i, laid) in side {
        if !level(i) || laid.round.is_some() {
            continue;
        }
        let (area, _) = shape
            .shape
            .face_props(i)
            .map_err(occt(words::A_FACE_COULD_NOT_BE_READ))?;
        let at = t.faces[i as usize - 1].centre;
        let better = match best {
            None => true,
            Some((a, _, _)) if (area - a).abs() > SAME_AREA => area > a,
            Some((_, was, _)) => {
                let key = |p: [f64; 3]| [dot(p, up), -p[0], -p[1], -p[2]];
                key(at)
                    .iter()
                    .zip(key(was))
                    .find(|(x, y)| (**x - *y).abs() > SAME_PLACE)
                    .is_some_and(|(x, y)| *x > y)
            }
        };
        if better {
            best = Some((area, at, i));
        }
    }
    if let Some((_, _, panel)) = best {
        return Ok(undone(&side[&panel].motion));
    }
    let f = &t.faces[root as usize - 1];
    let n = f.direction;
    // an upright face (a cosine of 0, or noise round it) turns its face up, never
    // over by the sign of a rounding
    let to = if dot(n, up) > -LEVEL {
        up
    } else {
        scaled(up, -1.0)
    };
    let angle = dot(n, to).clamp(-1.0, 1.0).acos();
    // at its height: sheets one above another lie flat apart, as they stand
    Ok(rotation_matrix(f.centre, cross(n, to), angle).unwrap_or(IDENTITY))
}

/// The bend this cylinder is a face of, if it is one. Two bends on one axis at
/// one radius (two flanges on one edge) are told apart by how far each runs.
pub(super) fn bend_of<'s>(sheet: &'s Sheet, f: &cad_occt::FaceInfo) -> Option<&'s SheetBend> {
    let lies_on = |b: &&SheetBend| {
        let Some(axis) = unit(b.axis) else {
            return false;
        };
        let Some(dir) = unit(f.direction) else {
            return false;
        };
        if norm(cross(axis, dir)) > SAME_BEND {
            return false;
        }
        let off = sub(f.location, b.origin);
        let across = sub(off, scaled(axis, dot(off, axis)));
        norm(across) < SAME_BEND
            && ((f.radius - b.radius).abs() < SAME_BEND
                || (f.radius - b.radius - sheet.thickness).abs() < SAME_BEND)
    };
    let within = |b: &&SheetBend| {
        let (Some([low, high]), Some(axis)) = (b.span, unit(b.axis)) else {
            return true;
        };
        let at = dot(sub(f.centre, b.origin), axis);
        at >= low - SAME_BEND && at <= high + SAME_BEND
    };
    let mut on = sheet.bends.iter().filter(lies_on);
    let first = on.next()?;
    Some(
        std::iter::once(first)
            .chain(on)
            .find(within)
            .unwrap_or(first),
    )
}

/// How far an edge's middle is from an axis, as a unit, and where on the axis
/// it is level with.
fn radial(p: [f64; 3], origin: [f64; 3], axis: [f64; 3]) -> Option<[f64; 3]> {
    let d = sub(p, origin);
    unit(sub(d, scaled(axis, dot(d, axis))))
}

/// The bend's face `f`, reached along its straight edge `edge` with the sheet's
/// outward direction `normal` there, as a walk goes on from it: none where it
/// does not carry on tangentially.
fn enter_round(
    shape: &NamedShape,
    sheet: &Sheet,
    lengths: &HashMap<u64, f64>,
    f: u32,
    edge: u32,
    motion: Matrix,
    normal: [f64; 3],
) -> Result<Option<Laid>, Unfold> {
    let t = &shape.topology;
    let info = &t.faces[f as usize - 1];
    let e = &t.edges[edge as usize - 1];
    let Some(axis) = unit(info.direction) else {
        return Ok(None);
    };
    if e.curve != 0 || norm(cross(unit(e.direction).unwrap_or([0.0; 3]), axis)) > TANGENT {
        return Ok(None);
    }
    let Some(rad) = radial(e.middle, info.location, axis) else {
        return Ok(None);
    };
    let along_normal = dot(rad, normal);
    if along_normal.abs() < 1.0 - TANGENT {
        return Ok(None);
    }
    let Some(bend) = bend_of(sheet, info) else {
        return refused(words::IT_HAS_A_ROUND_THAT_IS, Some(info.centre));
    };
    let Some(&length) = lengths.get(&bend.id) else {
        return refused(words::A_BEND_HAS_NO_LENGTH, Some(info.centre));
    };
    // which way round the face lies from this edge
    let Some(rad_mid) = radial(info.centre, info.location, axis) else {
        return Ok(None);
    };
    let turn = dot(cross(rad, rad_mid), axis);
    let w = if turn >= 0.0 {
        axis
    } else {
        scaled(axis, -1.0)
    };
    let scale = length / bend.angle.to_radians();
    Ok(Some(Laid {
        motion,
        round: Some(Round {
            centre: info.location,
            w,
            entry_radial: rad,
            entry: e.middle,
            along: cross(w, rad),
            scale,
            concave: along_normal < 0.0,
            bend: bend.id,
        }),
    }))
}

/// The side of the sheet `root` is on, every face of it laid out. A face reached
/// two ways round must land in one place, or the sheet is a closed loop.
pub(super) fn walk(
    shape: &NamedShape,
    sheet: &Sheet,
    lengths: &HashMap<u64, f64>,
    root: u32,
) -> Result<HashMap<u32, Laid>, Unfold> {
    let t = &shape.topology;
    let mut laid: HashMap<u32, Laid> = HashMap::new();
    let identity = cad_occt::IDENTITY;
    laid.insert(
        root,
        Laid {
            motion: identity,
            round: None,
        },
    );
    let mut queue = VecDeque::from([root]);
    while let Some(f) = queue.pop_front() {
        let here = laid[&f].clone();
        for &edge in t.edges_of_face(f) {
            let e = &t.edges[edge as usize - 1];
            if e.degenerated {
                continue;
            }
            for &g in t.faces_of_edge(edge) {
                if g == f {
                    continue;
                }
                let next = step(shape, sheet, lengths, &here, f, edge, g)?;
                let Some(next) = next else {
                    continue;
                };
                match laid.get(&g) {
                    None => {
                        laid.insert(g, next);
                        queue.push_back(g);
                    }
                    Some(was) => {
                        let at = t.faces[g as usize - 1].centre;
                        if norm(sub(was.place(at), next.place(at))) > SAME_PLACE {
                            return refused(words::THE_SHEET_CLOSES_ON_ITSELF_A, Some(at));
                        }
                    }
                }
            }
        }
    }
    Ok(laid)
}

/// The flat faces of a sheet's panels, on both its sides: never the end of a wall, nor
/// a side of a hole, however they lie. None where it does not lie flat, which whoever
/// lays it out says.
pub(super) fn panels(
    shape: &NamedShape,
    sheet: &Sheet,
    lengths: &HashMap<u64, f64>,
) -> Option<Vec<u32>> {
    let root = root_face(shape, sheet).ok()?;
    let mut out: Vec<u32> = vec![];
    for from in [root, opposite(shape, sheet, root).ok()?] {
        out.extend(walk(shape, sheet, lengths, from).ok()?.into_keys());
    }
    out.retain(|i| is_plane(&shape.topology.faces[*i as usize - 1]));
    out.sort_unstable();
    Some(out)
}

/// What the walk goes on to across `edge` from face `f` to face `g`, if it
/// carries on tangentially.
fn step(
    shape: &NamedShape,
    sheet: &Sheet,
    lengths: &HashMap<u64, f64>,
    here: &Laid,
    f: u32,
    edge: u32,
    g: u32,
) -> Result<Option<Laid>, Unfold> {
    let t = &shape.topology;
    let e = &t.edges[edge as usize - 1];
    let other = &t.faces[g as usize - 1];
    // the motion past this edge, and the sheet's outward direction at it
    let (motion, normal) = match &here.round {
        None => (here.motion, t.faces[f as usize - 1].direction),
        Some(r) => {
            // only a straight along the axis leads on from a bend: anything
            // else is its end or a cut through it
            let Some(dir) = unit(e.direction) else {
                return Ok(None);
            };
            if e.curve != 0 || norm(cross(dir, r.w)) > TANGENT {
                return Ok(None);
            }
            let u = r.angle_of(e.middle);
            let Some(past) = r.past(u) else {
                return Ok(None);
            };
            let Some(rad) = radial(e.middle, r.centre, r.w) else {
                return Ok(None);
            };
            let out = if r.concave { scaled(rad, -1.0) } else { rad };
            (compose(&here.motion, &past), out)
        }
    };
    if is_plane(other) {
        if dot(other.direction, normal) < 1.0 - TANGENT {
            return Ok(None);
        }
        // flat to flat they must lie in one plane; flat from a bend, the
        // bend's tangency says so
        if here.round.is_none()
            && dot(
                sub(other.location, t.faces[f as usize - 1].location),
                normal,
            )
            .abs()
                > SAME_PLACE
        {
            return Ok(None);
        }
        return Ok(Some(Laid {
            motion,
            round: None,
        }));
    }
    if is_cylinder(other) {
        return enter_round(shape, sheet, lengths, g, edge, motion, normal);
    }
    Ok(None)
}

/// Lays the sheet's other side's outline, or this one's, out as edges.
/// Where each edge `outline` lays out lands, and the faces along it through the sheet.
fn laid_edges(shape: &NamedShape, laid: &HashMap<u32, Laid>) -> Vec<LaidEdge> {
    let t = &shape.topology;
    let mut out = vec![];
    let mut faces: Vec<u32> = laid.keys().copied().collect();
    faces.sort_unstable();
    for f in faces {
        let lay = &laid[&f];
        for &edge in t.edges_of_face(f) {
            let e = &t.edges[edge as usize - 1];
            if e.degenerated {
                continue;
            }
            let walls: Vec<u32> = t
                .faces_of_edge(edge)
                .iter()
                .copied()
                .filter(|g| *g != f && !laid.contains_key(g))
                .collect();
            if walls.is_empty() {
                continue;
            }
            out.push(LaidEdge {
                edge,
                length: e.length,
                middle: lay.place(e.middle),
                ends: [lay.place(e.start), lay.place(e.end)],
                vertices: [e.first_vertex, e.last_vertex].map(|v| (v != 0).then_some(v)),
                walls,
            });
        }
    }
    out
}

/// How far off a seam its two sides' points are, mm: well clear of the line for OCCT and
/// far inside the narrowest bend.
const BESIDE: f64 = 1e-3;
/// A point this near a face of the flat is on it: far under [`BESIDE`], so a side's point
/// is on its own piece alone.
const ON_FACE: f64 = 1e-7;

/// Each line between two laid faces, laid: a bend's tangent line, where it meets the panel
/// it bends from. Straight, as a cylinder's tangent lines are.
fn seams(shape: &NamedShape, laid: &HashMap<u32, Laid>, normal: [f64; 3]) -> Vec<Seam> {
    let t = &shape.topology;
    let mut out = vec![];
    let mut faces: Vec<u32> = laid.keys().copied().collect();
    faces.sort_unstable();
    for f in faces {
        let lay = &laid[&f];
        for &edge in t.edges_of_face(f) {
            let e = &t.edges[edge as usize - 1];
            if e.degenerated || e.curve != 0 {
                continue;
            }
            for &g in t.faces_of_edge(edge) {
                if g <= f || !laid.contains_key(&g) {
                    continue;
                }
                let (a, b) = (lay.place(e.start), lay.place(e.end));
                let Some(way) = unit(sub(b, a)) else {
                    continue;
                };
                let Some(off) = unit(cross(normal, way)) else {
                    continue;
                };
                // the bend's side: its strip lies wholly to one side of its tangent line
                let (bend, other) = if laid[&f].round.is_some() {
                    (f, g)
                } else {
                    (g, f)
                };
                let middle = scaled(add(a, b), 0.5);
                let inside = laid[&bend].place(t.faces[bend as usize - 1].centre);
                let toward = if dot(sub(inside, middle), off) >= 0.0 {
                    1.0
                } else {
                    -1.0
                };
                out.push(Seam {
                    from: a,
                    to: b,
                    bend: (bend, add(middle, scaled(off, toward * BESIDE))),
                    other: (other, add(middle, scaled(off, -toward * BESIDE))),
                });
            }
        }
    }
    out
}

fn outline(shape: &NamedShape, laid: &HashMap<u32, Laid>) -> Result<Vec<Shape>, Unfold> {
    let t = &shape.topology;
    let mut edges = vec![];
    let mut faces: Vec<u32> = laid.keys().copied().collect();
    faces.sort_unstable();
    for f in faces {
        let lay = &laid[&f];
        for &edge in t.edges_of_face(f) {
            let e = &t.edges[edge as usize - 1];
            if e.degenerated {
                continue;
            }
            let others: Vec<u32> = t
                .faces_of_edge(edge)
                .iter()
                .copied()
                .filter(|g| *g != f)
                .collect();
            // inside this side of the sheet, or a closed face's own seam
            if others.is_empty() || others.iter().all(|g| laid.contains_key(g)) {
                continue;
            }
            match &lay.round {
                None => {
                    // a copy: joining edges into wires writes to their
                    // vertices, and these are the body's, which looking at
                    // its flat must never touch
                    let raw = shape
                        .shape
                        .sub_shape(Kind::Edge, edge)
                        .and_then(|e| e.deep_copy())
                        .map_err(occt(words::AN_EDGE_COULD_NOT_BE_READ))?;
                    let moved = cad_occt::transform(&raw, lay.motion, false)
                        .map_err(occt(words::AN_EDGE_COULD_NOT_BE_LAID))?;
                    edges.push(moved.shape);
                }
                Some(_) => {
                    // a line along the axis or a circle round it lies straight;
                    // anything else (a wrapped cut's helix) by its points
                    if !matches!(e.curve, 0 | 1) {
                        if let Some(flat) = curve_laid(shape, edge, e, lay)? {
                            edges.push(flat);
                        }
                        continue;
                    }
                    let (a, b) = (lay.place(e.start), lay.place(e.end));
                    let Some(curve) = Curve::segment(a, b) else {
                        continue;
                    };
                    let handle = curve.to_occt().map_err(|g| Unfold::Refused {
                        message: words::an_edge_could_not_be_laid_2(g.text()),
                        at: Some(e.middle),
                    })?;
                    let (first, last, _, _) = handle
                        .range()
                        .map_err(occt(words::AN_EDGE_COULD_NOT_BE_LAID))?;
                    edges.push(
                        handle
                            .edge(first, last)
                            .map_err(occt(words::AN_EDGE_COULD_NOT_BE_LAID))?,
                    );
                }
            }
        }
    }
    Ok(edges)
}

/// An edge across a bend that is no line or circle, laid flat by its points: a
/// straight line where it comes to one, a true arc where it comes to one, else
/// a curve through them (within 0.01 mm).
fn curve_laid(
    shape: &NamedShape,
    edge: u32,
    e: &cad_occt::EdgeInfo,
    lay: &Laid,
) -> Result<Option<Shape>, Unfold> {
    // at 33 a curve near a whole turn strayed 0.01 mm between its points, near its ends,
    // and the sheet's two sides strayed apart
    const POINTS: u32 = 129;
    let read = shape
        .shape
        .edge_points(edge, POINTS)
        .map_err(occt(words::AN_EDGE_COULD_NOT_BE_READ))?;
    let mut pts: Vec<[f64; 3]> = read.iter().map(|p| lay.place(*p)).collect();
    let (Some(first), Some(last)) = (
        pts.first_mut().map(|_| lay.place(e.start)),
        Some(lay.place(e.end)),
    ) else {
        return Ok(None);
    };
    // its ends where the edges beside it say, whichever way it was read
    let forward = read
        .first()
        .is_some_and(|p| norm(sub(*p, e.start)) <= norm(sub(*p, e.end)));
    let count = pts.len();
    if forward {
        pts[0] = first;
        pts[count - 1] = last;
    } else {
        pts[0] = last;
        pts[count - 1] = first;
    }
    let (a, b) = (pts[0], pts[count - 1]);
    // a hole wholly on the bend: one curve that closes on itself
    if norm(sub(b, a)) < SAME_PLACE {
        pts[count - 1] = a;
        return closed_laid(&pts, e).map(Some);
    }
    let Some(way) = unit(sub(b, a)) else {
        return Ok(None);
    };
    let straight = pts.iter().all(|p| {
        let d = sub(*p, a);
        norm(sub(d, scaled(way, dot(d, way)))) < 1e-6
    });
    let bad = |what: cad_words::Msg| Unfold::Refused {
        message: what.into(),
        at: Some(e.middle),
    };
    if straight {
        let Some(line) = Curve::segment(a, b) else {
            return Ok(None);
        };
        let handle = line
            .to_occt()
            .map_err(|_| bad(words::AN_EDGE_COULD_NOT_BE_LAID))?;
        let (first, last, _, _) = handle
            .range()
            .map_err(occt(words::AN_EDGE_COULD_NOT_BE_LAID))?;
        return handle
            .edge(first, last)
            .map(Some)
            .map_err(occt(words::AN_EDGE_COULD_NOT_BE_LAID));
    }
    cad_occt::solids::edge_through(&pts)
        .map(Some)
        .map_err(occt(words::AN_EDGE_COULD_NOT_BE_LAID))
}

/// A closed curve laid flat by its points, the last where the first is: a true circle
/// where it comes to one, as a round hole on a bend does, else a curve through them.
fn closed_laid(pts: &[[f64; 3]], e: &cad_occt::EdgeInfo) -> Result<Shape, Unfold> {
    let bad = |_| Unfold::Refused {
        message: words::AN_EDGE_COULD_NOT_BE_LAID.into(),
        at: Some(e.middle),
    };
    let Some((frame, radius)) = circle_through(pts) else {
        return cad_occt::solids::edge_through(pts).map_err(occt(words::AN_EDGE_COULD_NOT_BE_LAID));
    };
    let handle = Curve::Circle { frame, radius }.to_occt().map_err(bad)?;
    let (first, last, _, _) = handle
        .range()
        .map_err(occt(words::AN_EDGE_COULD_NOT_BE_LAID))?;
    handle
        .edge(first, last)
        .map_err(occt(words::AN_EDGE_COULD_NOT_BE_LAID))
}

/// The circle a closed run of points lies on, each within [`ROUND`] of it.
fn circle_through(pts: &[[f64; 3]]) -> Option<(Frame, f64)> {
    let n = pts.len() - 1;
    let (a, b, c) = (pts[0], pts[n / 3], pts[2 * n / 3]);
    let (u, v) = (sub(b, a), sub(c, a));
    let w = cross(u, v);
    let ww = dot(w, w);
    if ww < 1e-18 {
        return None;
    }
    // the centre of the three points' circle, from the first
    let to = scaled(
        add(
            scaled(cross(w, u), dot(v, v)),
            scaled(cross(v, w), dot(u, u)),
        ),
        0.5 / ww,
    );
    let centre = add(a, to);
    let radius = norm(to);
    let (x, z) = (unit(scaled(to, -1.0))?, unit(w)?);
    let on = |p: &[f64; 3]| {
        let d = sub(*p, centre);
        (norm(d) - radius).abs() < ROUND && dot(d, z).abs() < ROUND
    };
    pts.iter()
        .all(on)
        .then_some((Frame::new(centre, z, x), radius))
}

/// The face opposite `root`, a thickness away.
fn opposite(shape: &NamedShape, sheet: &Sheet, root: u32) -> Result<u32, Unfold> {
    let t = &shape.topology;
    let r = &t.faces[root as usize - 1];
    let face = shape
        .shape
        .sub_shape(Kind::Face, root)
        .map_err(occt(words::A_FACE_COULD_NOT_BE_READ))?;
    let points = face
        .sample(0, 7)
        .map_err(occt(words::A_FACE_COULD_NOT_BE_READ))?;
    let depth = scaled(r.direction, -sheet.thickness);
    let probes: Vec<[f64; 3]> = points.iter().map(|p| add(*p, depth)).collect();
    if probes.is_empty() {
        return refused(words::ITS_FLAT_FACE_COULD_NOT_BE, Some(r.centre));
    }
    for i in 1..=t.faces.len() as u32 {
        let f = &t.faces[i as usize - 1];
        if !is_plane(f) || dot(f.direction, r.direction) > -1.0 + TANGENT {
            continue;
        }
        if (dot(sub(f.location, r.location), r.direction) + sheet.thickness).abs() > SQUARE {
            continue;
        }
        let other = shape
            .shape
            .sub_shape(Kind::Face, i)
            .map_err(occt(words::A_FACE_COULD_NOT_BE_READ))?;
        let d = other
            .distances_of(&probes)
            .map_err(occt(words::A_FACE_COULD_NOT_BE_READ))?;
        if d.iter().any(|d| *d < SQUARE) {
            return Ok(i);
        }
    }
    refused(words::IT_IS_NOT_ONE_THICKNESS_HERE, Some(r.centre))
}

/// Holds both sides' outlines to each other: a difference is a wall not square
/// to the sheet.
fn same_outline(a: &[Shape], b: &[Shape], between: [f64; 3]) -> Result<(), Unfold> {
    let probe = |edges: &[Shape]| -> Result<Vec<[f64; 3]>, Unfold> {
        let mut out = vec![];
        for e in edges {
            out.extend(
                e.edge_points(1, 9)
                    .map_err(occt(words::AN_EDGE_COULD_NOT_BE_READ))?,
            );
        }
        Ok(out)
    };
    let (ca, cb) = (
        Shape::compound(a.iter()).map_err(occt(words::THE_OUTLINE_COULD_NOT_BE_READ))?,
        Shape::compound(b.iter()).map_err(occt(words::THE_OUTLINE_COULD_NOT_BE_READ))?,
    );
    // `b` is a thickness below: lifted onto `a` to compare
    let lifted: Vec<[f64; 3]> = probe(b)?.into_iter().map(|p| add(p, between)).collect();
    let dropped: Vec<[f64; 3]> = probe(a)?
        .into_iter()
        .map(|p| add(p, scaled(between, -1.0)))
        .collect();
    let check = |shape: &Shape, points: &[[f64; 3]], back: [f64; 3]| -> Result<(), Unfold> {
        let d = shape
            .distances_of(points)
            .map_err(occt(words::THE_OUTLINE_COULD_NOT_BE_READ))?;
        for (p, d) in points.iter().zip(&d) {
            if *d > SQUARE {
                return refused(words::A_WALL_HERE_IS_NOT_SQUARE, Some(add(*p, back)));
            }
        }
        Ok(())
    };
    check(&ca, &lifted, [0.0; 3])?;
    check(&cb, &dropped, between)
}

/// Each bend's round faces on `body`, by the bend's id: what lights it in the view.
pub fn bend_faces(body: &Body) -> HashMap<u64, Vec<u32>> {
    let mut out: HashMap<u64, Vec<u32>> = HashMap::new();
    let Some(sheet) = body.sheet.as_deref() else {
        return out;
    };
    for (i, f) in body.shape.topology.faces.iter().enumerate() {
        if f.surface != 0
            && let Some(b) = bend_of(sheet, f)
        {
            out.entry(b.id).or_default().push(i as u32 + 1);
        }
    }
    out
}

/// A sheet's outline laid flat on the Top plane (`lying_down`), with its bends' lines:
/// where the flat shows, is drawn and is checked. `own` gives a bend's own rule where
/// it has one. Refused as `unfold` refuses, but for what only a solid can say.
pub fn flat_outline(
    body: &Body,
    own: &dyn Fn(u64) -> Option<BendRule>,
    cancel: &Cancel,
) -> Result<FlatOutline, Unfold> {
    outline_laid(body, own, cancel, true)
}

/// The same, laid out where its root face is: what a cut placed in the flat is drawn
/// in, as `cut_flat` walks from that face where it stands (Bend Notch).
pub(super) fn root_outline(
    body: &Body,
    own: &dyn Fn(u64) -> Option<BendRule>,
    cancel: &Cancel,
) -> Result<FlatOutline, Unfold> {
    outline_laid(body, own, cancel, false)
}

fn outline_laid(
    body: &Body,
    own: &dyn Fn(u64) -> Option<BendRule>,
    cancel: &Cancel,
    down: bool,
) -> Result<FlatOutline, Unfold> {
    let Some(sheet) = body.sheet.as_deref() else {
        return refused(words::IT_IS_NOT_A_SHEET_METAL, None);
    };
    let shape = &body.shape;
    if shape.shape.solids() != 1 {
        return refused(words::IT_IS_NOT_ONE_SOLID, None);
    }
    let mut lengths = HashMap::new();
    let mut facts = HashMap::new();
    for b in &sheet.bends {
        let rule = own(b.id);
        let l = sheet
            .length_of(b, rule.as_ref())
            .map_err(|e| Unfold::Refused {
                message: e.text(),
                at: Some(b.origin),
            })?;
        lengths.insert(b.id, l.allowance);
        facts.insert(b.id, (l, b.clone()));
    }
    let root = root_face(shape, sheet)?;
    let mut side = walk(shape, sheet, &lengths, root)?;
    if cancel.is_cancelled() {
        return Err(Unfold::Cancelled);
    }
    // on the Top plane: every face laid out moves with it
    let lay = if down {
        let lay = lying_down(shape, &side, root)?;
        // and down onto the Top plane, its lower face in it: the root face lies level at `h`, the sheet a thickness
        // against its normal from there
        let up = cad_core::document::OriginPlane::Top.frame()[3];
        let root_at = point(&lay, shape.topology.faces[root as usize - 1].centre);
        let n = direction(&lay, shape.topology.faces[root as usize - 1].direction);
        let h = dot(root_at, up);
        let lowest = h + (-sheet.thickness * dot(n, up)).min(0.0);
        compose(&translation(scaled(up, -lowest)), &lay)
    } else {
        IDENTITY
    };
    for l in side.values_mut() {
        l.motion = compose(&lay, &l.motion);
    }
    let normal = direction(&lay, shape.topology.faces[root as usize - 1].direction);
    let edges = outline(shape, &side)?;
    if edges.is_empty() {
        return refused(words::IT_HAS_NO_OUTLINE_TO_LAY, None);
    }
    let back = opposite(shape, sheet, root)?;
    let mut other_side = walk(shape, sheet, &lengths, back)?;
    for l in other_side.values_mut() {
        l.motion = compose(&lay, &l.motion);
    }
    let other = outline(shape, &other_side)?;
    same_outline(&edges, &other, scaled(normal, sheet.thickness))?;
    if cancel.is_cancelled() {
        return Err(Unfold::Cancelled);
    }

    // the outline a face, the face the thickness deep
    let feature = body.changed_by.0;
    let joined =
        cad_occt::join_wires(&edges).map_err(occt(words::ITS_FLAT_OUTLINE_DOES_NOT_CLOSE))?;
    let tags: Vec<u64> = (1..=joined.shape.count(Kind::Edge) as u64).collect();
    let wires = name_sketch(feature, joined.shape, &tags).map_err(|e| Unfold::Refused {
        message: words::its_flat_could_not_be_named(e.text()),
        at: None,
    })?;
    Ok(FlatOutline {
        wires,
        normal,
        bends: bend_lines(shape, &side, &facts),
        laid: laid_edges(shape, &side),
        seams: seams(shape, &side, normal),
        root,
    })
}

/// The sheet body laid flat. `own` gives a bend's own rule where it has one.
pub fn unfold(
    body: &Body,
    own: &dyn Fn(u64) -> Option<BendRule>,
    cancel: &Cancel,
) -> Result<Flat, Unfold> {
    let Some(sheet) = body.sheet.as_deref() else {
        return refused(words::IT_IS_NOT_A_SHEET_METAL, None);
    };
    let feature = body.changed_by.0;
    let outline = flat_outline(body, own, cancel)?;
    let named = |e: cad_topo::NamingError| Unfold::Refused {
        message: words::its_flat_could_not_be_named(e.text()),
        at: None,
    };
    // asked before a face is made of it: one may come out whole and wrong
    if super::checks::crosses_itself(&outline, cancel)
        .map_err(occt(words::ITS_FLAT_OUTLINE_DOES_NOT_MAKE))?
    {
        return refused(words::ITS_FLAT_OVERLAPS_ITSELF_SO_IT, None);
    }
    let made = cad_occt::make_faces(&outline.wires.shape)
        .map_err(occt(words::ITS_FLAT_OUTLINE_DOES_NOT_MAKE))?;
    let faces = name(feature, "sheet.flat.face", &[&outline.wires], made).map_err(named)?;
    if faces.faces.len() != 1 {
        return refused(words::ITS_FLAT_OUTLINE_DOES_NOT_MAKE_2, None);
    }
    let FlatOutline {
        normal,
        bends,
        laid,
        seams,
        root,
        ..
    } = outline;
    let depth = scaled(normal, -sheet.thickness);
    // split along its seams, so each bend and panel is a face of its own; a flat that
    // will not split is the whole one, its walls still lighting their features
    let split = match split_at_seams(feature, &faces, &seams, depth, cancel) {
        Err(Unfold::Cancelled) => return Err(Unfold::Cancelled),
        Err(Unfold::Refused { .. }) => None,
        Ok(split) => split,
    };
    let flat = match split {
        Some(flat) => flat,
        None => {
            let swept = prism(&faces.shape, depth, cancel)
                .map_err(occt(words::ITS_FLAT_COULD_NOT_BE_BUILT))?;
            let solid = name(feature, "sheet.flat.prism", &[&faces], swept).map_err(named)?;
            crate::bodies::refined(feature, "sheet.flat.refine", &solid, words::FLAT_PATTERN)
                .map_err(|e| Unfold::Refused {
                    message: e.message,
                    at: None,
                })?
        }
    };
    let (flat, faces) = with_makers(flat, &body.shape, normal, depth, &laid, &seams, root)?;

    Ok(Flat {
        bends,
        normal,
        shape: flat,
        laid,
        faces,
    })
}

/// Room left between two flats laid apart (`arrange`), mm.
const APART: f64 = 10.0;

impl Flat {
    /// The flat moved by `by` (mm), its names kept: where it goes to lie apart from
    /// the part's other flats (`arrange`).
    pub fn shifted(&self, by: [f64; 3]) -> Result<Flat, Unfold> {
        if by == [0.0; 3] {
            return Ok(self.clone());
        }
        let shape = cad_topo::moved(0, "sheet.flat.apart", &self.shape, translation(by), false)
            .map_err(|e| Unfold::Refused {
                message: words::its_flat_could_not_be_moved(e.text()),
                at: None,
            })?;
        let mut out = self.clone();
        out.shape = shape;
        for b in &mut out.bends {
            b.from = add(b.from, by);
            b.to = add(b.to, by);
        }
        for l in &mut out.laid {
            l.middle = add(l.middle, by);
            l.ends = [add(l.ends[0], by), add(l.ends[1], by)];
        }
        Ok(out)
    }
}

/// Where each of a part's flats goes so that none lies over another, given each
/// one's box as it lies: in turn, a flat clear of those
/// before it stays where it is, and one over another moves along x past it, so
/// the bodies of a part that stood apart lie flat where they stood, and those one
/// above another lie side by side. What each moves by.
pub fn arrange(boxes: &[([f64; 3], [f64; 3])]) -> Vec<[f64; 3]> {
    let mut placed: Vec<([f64; 3], [f64; 3])> = Vec::with_capacity(boxes.len());
    let mut out = Vec::with_capacity(boxes.len());
    for &(lo, hi) in boxes {
        let mut dx = 0.0;
        // each move clears one box for good: at most one move per box placed
        for _ in 0..=placed.len() {
            let over = placed.iter().find(|(plo, phi)| {
                lo[0] + dx < phi[0] + APART
                    && plo[0] < hi[0] + dx + APART
                    && lo[1] < phi[1] + APART
                    && plo[1] < hi[1] + APART
            });
            match over {
                Some((_, phi)) => dx = phi[0] + APART - lo[0],
                None => break,
            }
        }
        placed.push(([lo[0] + dx, lo[1], lo[2]], [hi[0] + dx, hi[1], hi[2]]));
        out.push([dx, 0.0, 0.0]);
    }
    out
}

/// The flat's one face split along `seams` and swept a thickness deep, the pieces one
/// solid: each bend and panel a face of its own on both sides. None with no seams.
fn split_at_seams(
    feature: u64,
    face: &NamedShape,
    seams: &[Seam],
    depth: [f64; 3],
    cancel: &Cancel,
) -> Result<Option<NamedShape>, Unfold> {
    if seams.is_empty() {
        return Ok(None);
    }
    let not = |what: cad_words::Msg| Unfold::Refused {
        message: what.into(),
        at: None,
    };
    let mut lines = vec![];
    for s in seams {
        let line = Curve::segment(s.from, s.to).ok_or_else(|| not(words::NO_SEAM))?;
        let handle = line.to_occt().map_err(|_| not(words::NO_SEAM))?;
        let (first, last, _, _) = handle.range().map_err(occt(words::NO_SEAM))?;
        lines.push(handle.edge(first, last).map_err(occt(words::NO_SEAM))?);
    }
    let lines = Shape::compound(lines.iter()).map_err(occt(words::NO_SEAM))?;
    let keep: Vec<[f64; 3]> = seams.iter().flat_map(|s| [s.bend.1, s.other.1]).collect();
    let pieces = cad_occt::solids::split_face_by_edges(&face.shape, &lines, &keep, cancel)
        .map_err(occt(words::THE_FLAT_DOES_NOT_SPLIT))?
        .shape;
    let count = pieces.count(Kind::Face);
    if count < 2 {
        return Ok(None);
    }
    let mut solids = vec![];
    for i in 1..=count {
        let piece = pieces
            .sub_shape(Kind::Face, i)
            .map_err(occt(words::NO_PIECE))?;
        solids.push(
            prism(&piece, depth, cancel)
                .map_err(occt(words::NO_PIECE))?
                .shape,
        );
    }
    let (first, rest) = solids.split_first().ok_or_else(|| not(words::NO_PIECE))?;
    let rest: Vec<&Shape> = rest.iter().collect();
    let fused = cad_occt::boolean(cad_occt::Boolean::Fuse, &[first], &rest, cancel)
        .map_err(occt(words::THE_PIECES_DO_NOT_JOIN))?
        .shape;
    if fused.solids() != 1 {
        return Ok(None);
    }
    let id = cad_topo::IdHasher::new("sheet.flat.split")
        .number(feature)
        .finish()
        .0 as u64;
    let named = NamedShape::roots(id, fused)
        .map_err(|e| Unfold::Refused {
            message: e.text(),
            at: None,
        })?
        .owned_by(feature);
    Ok(crate::bodies::valid(&named).then_some(named))
}

/// Each face and edge of the flat said to be made by the feature that made what it was
/// folded: a panel's or a bend's face by its own, a wall by the wall's,
/// an edge by the wall beside it, a seam by its bend. So a pick on the flat lights in the
/// tree what a pick on the folded part does. And the `folded` body's face each of its
/// faces was laid from.
#[allow(clippy::type_complexity)]
fn with_makers(
    mut flat: NamedShape,
    folded: &NamedShape,
    normal: [f64; 3],
    depth: [f64; 3],
    laid: &[LaidEdge],
    seams: &[Seam],
    root: u32,
) -> Result<(NamedShape, Vec<Option<u32>>), Unfold> {
    let t = flat.topology.clone();
    // the sides' points, each with its face and whether it is a bend's
    let sides: Vec<([f64; 3], u32, bool)> = seams
        .iter()
        .flat_map(|s| [(s.bend.1, s.bend.0, true), (s.other.1, s.other.0, false)])
        .collect();
    let on_plane = sides
        .first()
        .map(|s| s.0)
        .or_else(|| laid.first().map(|l| l.middle));
    let mut face_from: Vec<Option<u32>> = vec![None; t.faces.len()];
    let mut bends = vec![false; t.faces.len()];
    for (i, f) in t.faces.iter().enumerate() {
        let shape = flat
            .shape
            .sub_shape(Kind::Face, i as u32 + 1)
            .map_err(occt(words::A_FACE_OF_THE_FLAT_COULD))?;
        let across = dot(f.direction, normal).abs();
        if f.surface == 0 && across > 1.0 - TANGENT {
            // one of the two sides: which piece, by the points beside the seams, which lie
            // on the side it was laid out on
            let top = on_plane.is_none_or(|p| dot(sub(f.location, p), normal).abs() < SQUARE);
            let points: Vec<[f64; 3]> = sides
                .iter()
                .map(|s| if top { s.0 } else { add(s.0, depth) })
                .collect();
            let d = if points.is_empty() {
                vec![]
            } else {
                shape
                    .distances_of(&points)
                    .map_err(occt(words::A_FACE_OF_THE_FLAT_COULD))?
            };
            let found = d.iter().position(|d| *d < ON_FACE);
            face_from[i] = Some(found.map_or(root, |k| sides[k].1));
            bends[i] = found.is_some_and(|k| sides[k].2);
        } else if !laid.is_empty() {
            let middles: Vec<[f64; 3]> = laid.iter().map(|l| l.middle).collect();
            let d = shape
                .distances_of(&middles)
                .map_err(occt(words::A_FACE_OF_THE_FLAT_COULD))?;
            face_from[i] = d
                .iter()
                .position(|d| *d < ON_FACE)
                .and_then(|k| laid[k].walls.first().copied());
        }
    }
    let maker = |f: u32| folded.faces.get(f as usize - 1).map(|x| x.made_by);
    let face_makers: Vec<Option<u64>> = face_from.iter().map(|f| f.and_then(maker)).collect();
    let mut edge_makers = vec![None; t.edges.len()];
    for (i, _) in t.edges.iter().enumerate() {
        let around: Vec<usize> = t
            .faces_of_edge(i as u32 + 1)
            .iter()
            .map(|f| *f as usize - 1)
            .collect();
        let wall = around
            .iter()
            .find(|f| {
                let info = &t.faces[**f];
                !(info.surface == 0 && dot(info.direction, normal).abs() > 1.0 - TANGENT)
            })
            .and_then(|f| face_makers[*f]);
        let bend = around
            .iter()
            .find(|f| bends[**f])
            .and_then(|f| face_makers[*f]);
        edge_makers[i] = wall
            .or(bend)
            .or_else(|| around.first().and_then(|f| face_makers[*f]));
    }
    for (list, makers) in [
        (&mut flat.faces, &face_makers),
        (&mut flat.edges, &edge_makers),
    ] {
        for (e, m) in std::sync::Arc::make_mut(list).iter_mut().zip(makers.iter()) {
            if let Some(m) = m {
                e.made_by = *m;
            }
        }
    }
    Ok((flat, face_from))
}

/// Each bend's line where it lies in the flat, one bend piece at a time.
fn bend_lines(
    shape: &NamedShape,
    side: &HashMap<u32, Laid>,
    facts: &HashMap<u64, (cad_core::sheet_metal::BendLength, SheetBend)>,
) -> Vec<FlatBend> {
    let t = &shape.topology;
    let mut out = vec![];
    let mut faces: Vec<u32> = side.keys().copied().collect();
    faces.sort_unstable();
    for f in faces {
        let lay = &side[&f];
        let Some(r) = &lay.round else {
            continue;
        };
        let Some((length, bend)) = facts.get(&r.bend) else {
            continue;
        };
        // how far round it runs, and where its edges cross the middle of that:
        // a cut can leave it wider at its ends than half way round, or take a
        // hole out of its middle, and the line stops where the metal does
        let mut reach = 0.0f64;
        for &edge in t.edges_of_face(f) {
            let e = &t.edges[edge as usize - 1];
            for p in [e.start, e.end, e.middle] {
                reach = reach.max(r.angle_of(p));
            }
        }
        let mid = reach / 2.0;
        // how many crossings there are, and which pair up, read just beside half way: a cut
        // centred on the bend (a corner relief's circle is) has a vertex right on it, which
        // rounding reads as two crossings or none, and pairing them then loses the line.
        // Where each lies is read on half way itself, where a crossing is there: beside it a
        // slanted side (a notch's) would be read a hair along
        let beside = mid * (1.0 + 1e-5);
        let mut points_of: Vec<Vec<[f64; 3]>> = vec![];
        for &edge in t.edges_of_face(f) {
            let e = &t.edges[edge as usize - 1];
            if e.degenerated {
                continue;
            }
            points_of.push(if e.curve == 0 {
                vec![e.start, e.end]
            } else {
                shape.shape.edge_points(edge, 33).unwrap_or_default()
            });
        }
        let crossings_at = |u: f64| -> Vec<f64> {
            let mut out = vec![];
            for points in &points_of {
                for w in points.windows(2) {
                    let (u0, u1) = (r.angle_of(w[0]), r.angle_of(w[1]));
                    if (u0 <= u) != (u1 <= u) {
                        let (v0, v1) = (dot(sub(w[0], r.entry), r.w), dot(sub(w[1], r.entry), r.w));
                        out.push(v0 + (v1 - v0) * (u - u0) / (u1 - u0));
                    }
                }
            }
            out
        };
        // and a point lying on half way is where a line ends on it (a notch's tip)
        let mut on_mid = crossings_at(mid);
        for points in &points_of {
            for p in points {
                if (r.angle_of(*p) - mid).abs() <= 1e-9 * mid.max(1.0) {
                    on_mid.push(dot(sub(*p, r.entry), r.w));
                }
            }
        }
        let mut crossings: Vec<f64> = crossings_at(beside)
            .into_iter()
            .map(|v| {
                on_mid
                    .iter()
                    .copied()
                    .filter(|m| (m - v).abs() < 1e-3)
                    .min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs()))
                    .unwrap_or(v)
            })
            .collect();
        crossings.sort_by(f64::total_cmp);
        let at = |v: f64| {
            point(
                &lay.motion,
                add(add(r.entry, scaled(r.w, v)), scaled(r.along, mid * r.scale)),
            )
        };
        for pair in crossings.chunks_exact(2) {
            if pair[1] - pair[0] <= 1e-9 {
                continue;
            }
            out.push(FlatBend {
                bend: r.bend,
                from: at(pair[0]),
                to: at(pair[1]),
                up: r.concave,
                angle: bend.angle,
                radius: bend.radius,
                allowance: length.allowance,
                deduction: length.deduction,
                k: length.k,
            });
        }
    }
    out
}
