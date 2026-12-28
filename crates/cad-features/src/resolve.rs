//! What a pick means, written once:
//! the helpers every feature reads its picks through, so Revolve's axis and
//! Circular Pattern's take and mean the same. Each takes a pick ([`Pick`],
//! what a feature keeps of a click, made lasting) and gives what a build
//! uses (a round face its axis, a flat face its plane), or a [`Refusal`]
//! whose reason is a sentence in the app's voice. Features never resolve
//! a pick themselves.
//!
//! An element of a body is found again by its name ([`Target::pick`]): kept,
//! followed, found by geometry; lost or ambiguous it is refused, never
//! guessed. What each pick found is logged as its verdict ([`Cx::verdicts`]).

use crate::bodies::{Bodies, box_of};
use crate::sketch::{Plane, Sketch};
use crate::target::{PickVerdict, Target};
use cad_model::{BuildError, ObjectId};
use cad_occt::{Kind, Shape};
use cad_protocol::sketch::{Geometry, SpaceShape};
use cad_topo::{NamedShape, Verdict};
use cad_words::Text;
use cad_words::features::resolve as words;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;

/// A pick, as a feature keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "pick", rename_all = "snake_case")]
pub enum Pick {
    /// A face, edge or vertex of a body, by its reference.
    Element { target: Target },
    /// A body, by its id (picked by a face of it, or its row).
    Body { body: ObjectId },
    /// A whole sketch.
    Sketch { sketch: ObjectId },
    /// A sketch's curve, by its lasting tag (construction ones too).
    Curve { sketch: ObjectId, tag: u64 },
    /// A sketch's point: a curve's start (0), end (1) or centre (2).
    SketchPoint { sketch: ObjectId, tag: u64, at: u8 },
    /// A plane that does not move (a standard plane; a reference plane as
    /// it was picked).
    Plane { origin: [f64; 3], normal: [f64; 3] },
    /// An axis that does not move.
    Axis {
        point: [f64; 3],
        direction: [f64; 3],
    },
    /// A point that does not move (the origin; a reference point).
    Point { at: [f64; 3] },
    /// A reference plane, axis or point, where it is now: it is
    /// followed as it moves.
    Datum { datum: ObjectId },
    /// A Projected Curve's edge (`EdgeN` of the curve), by its reference,
    /// or the whole curve (none): a curve in 3D that no body holds, followed as its sketches change.
    Curve3d {
        curve: ObjectId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        edge: Option<cad_topo::Reference>,
    },
}

impl Pick {
    /// The objects this pick reads besides the bodies (its sketch): what a
    /// feature holding it is built from.
    pub fn links(&self) -> Option<ObjectId> {
        match self {
            Pick::Sketch { sketch }
            | Pick::Curve { sketch, .. }
            | Pick::SketchPoint { sketch, .. } => Some(*sketch),
            Pick::Datum { datum } => Some(*datum),
            Pick::Curve3d { curve, .. } => Some(*curve),
            _ => None,
        }
    }

    /// An element of a body.
    pub fn element(target: Target) -> Pick {
        Pick::Element { target }
    }
}

/// Why a pick cannot be used: the pick, and a sentence saying so. The pick
/// is boxed: a refusal travels in every helper's `Err`, and a target is
/// large.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub pick: Box<Pick>,
    pub reason: cad_words::Text,
    /// Which of a profile's regions it is of, by place, each a pick of its own
    /// in the tool's box (none: the profile whole).
    pub regions: Vec<usize>,
}

/// `pick` refused, and why.
pub(crate) fn refusal(pick: &Pick, reason: impl Into<cad_words::Text>) -> Refusal {
    Refusal {
        pick: Box::new(pick.clone()),
        reason: reason.into(),
        regions: vec![],
    }
}

fn refuse<T>(pick: &Pick, reason: impl Into<cad_words::Text>) -> Result<T, Refusal> {
    Err(refusal(pick, reason))
}

/// What each of a feature's references resolved to in a build, by the
/// reference as the model keeps it (a verdict is a
/// pick's), in the order the build read them.
pub type Resolved = Vec<(Target, Verdict)>;

/// What the helpers read picks against: the bodies before the feature, the
/// document's sketches and their wires as built; and what each element
/// pick found, logged.
///
/// A reference keeps its last geometry: an element
/// the feature found is, for its next build, that element as it was found
/// (its id, and where it is now), so an element gone and drawn again where
/// it last was is found there, not where it was when it was picked. The
/// copies live in the feature's result ([`crate::Built::Solid`]'s `refs`),
/// never in the model: nothing changes unless the user changed it. Each is
/// keyed by the reference as the model keeps it.
pub struct Cx<'a> {
    pub bodies: &'a Bodies,
    pub sketch: &'a dyn Fn(ObjectId) -> Option<Sketch>,
    pub wires: &'a dyn Fn(ObjectId) -> Option<NamedShape>,
    /// What each reference resolved to, by the reference as the model
    /// keeps it (which pick a verdict is of).
    pub verdicts: RefCell<Resolved>,
    /// The feature's references as its last build found them: (as the
    /// model keeps it, as found).
    pub last: &'a [(Target, Target)],
    /// The same, as this build finds them.
    pub found: RefCell<Vec<(Target, Target)>>,
    /// Where each reference plane, axis or point is now: none for one that
    /// failed or is gone.
    pub datum: &'a dyn Fn(ObjectId) -> Option<crate::datum::Placed>,
    /// Each Projected Curve's own shape as built:
    /// none for one that failed or is gone.
    pub curves: &'a dyn Fn(ObjectId) -> Option<NamedShape>,
    /// Whether the feature keeps each body a merge of its takes in
    /// (`crate::keeps_bodies`): off, it builds as it was saved.
    pub keeps: bool,
    /// What its last build made of each of its bodies, where all else it
    /// reads is what it was.
    pub(crate) again: Option<&'a crate::kept::Again>,
}

fn no_sketch(_: ObjectId) -> Option<Sketch> {
    None
}

fn no_wires(_: ObjectId) -> Option<NamedShape> {
    None
}

fn no_datum(_: ObjectId) -> Option<crate::datum::Placed> {
    None
}

fn no_curves(_: ObjectId) -> Option<NamedShape> {
    None
}

impl<'a> Cx<'a> {
    /// Picks read against `bodies` alone (no sketch picked).
    pub fn of(bodies: &'a Bodies) -> Cx<'a> {
        Cx::new(bodies, &no_sketch, &no_wires)
    }

    /// Picks read against `bodies` and the document's sketches.
    pub fn new(
        bodies: &'a Bodies,
        sketch: &'a dyn Fn(ObjectId) -> Option<Sketch>,
        wires: &'a dyn Fn(ObjectId) -> Option<NamedShape>,
    ) -> Cx<'a> {
        Cx {
            bodies,
            sketch,
            wires,
            verdicts: RefCell::new(vec![]),
            last: &[],
            found: RefCell::new(vec![]),
            datum: &no_datum,
            curves: &no_curves,
            keeps: false,
            again: None,
        }
    }

    /// The same, keeping each body a merge takes in where `keeps`.
    pub fn keeping(mut self, keeps: bool) -> Cx<'a> {
        self.keeps = keeps;
        self
    }

    /// The same, taking from what its last build made (`Cx::again`).
    pub(crate) fn with_again(mut self, again: Option<&'a crate::kept::Again>) -> Cx<'a> {
        self.again = again;
        self
    }

    /// `tool`, just made, or its last build's where the two are the same to
    /// the bit ([`crate::kept::Again::tool`]).
    pub(crate) fn tool(&self, tool: NamedShape) -> NamedShape {
        match self.again {
            Some(again) => again.tool(tool),
            None => tool,
        }
    }

    /// How what it adds takes in the bodies it touches, Merge result `on`.
    pub fn merge(&self, on: bool) -> crate::bodies::Merge {
        crate::bodies::Merge::of(on, self.keeps)
    }

    /// The same, its picks of reference planes, axes and points read where
    /// `datum` says they are.
    pub fn with_datums(
        mut self,
        datum: &'a dyn Fn(ObjectId) -> Option<crate::datum::Placed>,
    ) -> Cx<'a> {
        self.datum = datum;
        self
    }

    /// The same, its picks of Projected Curves read as `curves` says they
    /// are built.
    pub fn with_curves(mut self, curves: &'a dyn Fn(ObjectId) -> Option<NamedShape>) -> Cx<'a> {
        self.curves = curves;
        self
    }

    /// The same, its references read as `last` found them.
    pub fn with_last(mut self, last: &'a [(Target, Target)]) -> Cx<'a> {
        self.last = last;
        self
    }

    pub fn take_verdicts(&self) -> Resolved {
        std::mem::take(&mut self.verdicts.borrow_mut())
    }

    /// The references as this build found them, for its result.
    pub fn take_found(&self) -> Vec<(Target, Target)> {
        std::mem::take(&mut self.found.borrow_mut())
    }

    /// `target` as the last build found it, or as it is when that found
    /// nothing of it.
    pub fn as_last<'t>(&'t self, target: &'t Target) -> &'t Target {
        self.last
            .iter()
            .find(|(made, _)| made == target)
            .map_or(target, |(_, found)| found)
    }

    /// Keeps what `target` (as the model keeps it) found this build: where
    /// it resolved to one element, that element as it is now (a piece it
    /// was followed into keeps the reference's own id and lineage, so the
    /// whole comes back by it when the split goes, and takes the piece's
    /// geometry); an edge found as several end to end, told their ids;
    /// otherwise the copy it was read as, unchanged.
    pub fn refresh(&self, target: &Target, body: Option<&crate::Body>, verdict: &Verdict) {
        let read = self.as_last(target).clone();
        let now = body.and_then(|b| {
            if matches!(verdict, Verdict::Followed(v) if v.len() > 1) {
                return Some(Target {
                    body: b.id,
                    reference: read.reference.told_its_pieces(&b.shape)?,
                });
            }
            let i = verdict.one()?;
            let now = cad_topo::Reference::to(&b.shape, read.reference.kind, i)?;
            let reference = if matches!(verdict, Verdict::Followed(_)) {
                cad_topo::Reference {
                    id: read.reference.id,
                    lineage: read.reference.lineage.clone(),
                    turn: read.reference.turn,
                    beside: read.reference.beside.clone(),
                    ..now
                }
            } else {
                now
            };
            Some(Target {
                body: b.id,
                reference,
            })
        });
        let mut found = self.found.borrow_mut();
        if found.iter().any(|(made, _)| made == target) {
            return;
        }
        found.push((target.clone(), now.unwrap_or(read)));
    }
}

/// An axis: a point on it and its unit direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axis {
    pub point: [f64; 3],
    pub direction: [f64; 3],
}

/// A plane: a point on it and its unit normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaneAt {
    pub origin: [f64; 3],
    pub normal: [f64; 3],
}

/// What cuts or ends something: a plane, a face as it is (curved), or a
/// body's shape whole.
#[derive(Clone, Debug)]
pub enum Cutter {
    Plane(PlaneAt),
    /// A curved face, and its box.
    Face(Shape, ([f64; 3], [f64; 3])),
    Body(NamedShape),
    /// A sketch's wires and its plane.
    Sketch(NamedShape, Plane),
}

fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (n.is_finite() && n > 1e-12).then(|| [v[0] / n, v[1] / n, v[2] / n])
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// A body's element a pick holds, one (a split one refused), its verdict
/// logged.
pub(crate) fn element<'b>(
    cx: &Cx<'b>,
    pick: &Pick,
    target: &Target,
    what: impl Into<Text>,
) -> Result<(&'b crate::Body, u32), Refusal> {
    let what: Text = what.into();
    let (found, at) = cx
        .as_last(target)
        .pick(cx.bodies, "pick", 0, what.clone(), false);
    cx.verdicts
        .borrow_mut()
        .push((target.clone(), found.verdict.clone()));
    cx.refresh(target, at.as_ref().map(|(b, _)| *b), &found.verdict);
    match at {
        Some((body, v)) if v.len() == 1 => Ok((body, v[0])),
        _ => refuse(
            pick,
            found
                .problem
                .unwrap_or_else(|| words::what_is_gone_pick_it_again(what)),
        ),
    }
}

/// A body's element a pick holds, one, its verdict logged (`element`, for
/// the features that read a list of picks themselves: a sweep's path).
pub(crate) fn element_of<'b>(
    cx: &Cx<'b>,
    pick: &Pick,
    target: &Target,
    what: impl Into<Text>,
) -> Result<(&'b crate::Body, u32), Refusal> {
    element(cx, pick, target, what)
}

fn kind_word(k: Kind) -> cad_words::Msg {
    match k {
        Kind::Face => words::THAT_FACE,
        Kind::Edge => words::THAT_EDGE,
        Kind::Vertex => words::THAT_VERTEX,
    }
}

/// A reference plane, axis or point picked, where it is now, of `kind`;
/// refused where it is another kind (`other` says what to pick), failed or
/// gone.
fn datum_of(
    cx: &Cx<'_>,
    pick: &Pick,
    datum: ObjectId,
    kind: crate::datum::DatumKind,
    other: cad_words::Msg,
) -> Result<crate::datum::Placed, Refusal> {
    let Some(p) = (cx.datum)(datum) else {
        return refuse(pick, words::THAT_REFERENCE_DID_NOT_BUILD_OR);
    };
    if p.kind != kind {
        return refuse(pick, other);
    }
    if !p.frame.is_finite() {
        return refuse(pick, NOT_A_PLACE);
    }
    Ok(p)
}

/// A sketch's curve, placed in the model.
fn curve_of(
    cx: &Cx<'_>,
    pick: &Pick,
    sketch: ObjectId,
    tag: u64,
) -> Result<(Sketch, Geometry), Refusal> {
    let Some(s) = (cx.sketch)(sketch) else {
        return refuse(pick, words::THAT_SKETCH_IS_GONE_PICK_IT);
    };
    let Some(i) = s.tags.iter().position(|t| *t == tag) else {
        return refuse(pick, words::THAT_CURVE_IS_NO_LONGER_IN);
    };
    let g = s.state.geometry[i].geometry.clone();
    Ok((s, g))
}

/// The axis of a cone's, a sphere's or a turned surface's face, as
/// FreeCAD's `Face.Surface` gives it (`Center`, `Axis`; `Location`,
/// `Direction`): its frame's origin and z, not the apex a cone's
/// description keeps.
fn surface_axis(body: &crate::Body, face: u32) -> Option<([f64; 3], [f64; 3])> {
    use cad_occt::geom::{Surface, SurfaceHandle};
    let mut s = SurfaceHandle::of_face(&body.shape.shape, face)
        .and_then(|h| h.describe())
        .ok()?;
    while let Surface::Trimmed { basis, .. } = s {
        s = *basis;
    }
    match s {
        Surface::Cone { frame, .. } | Surface::Sphere { frame, .. } => {
            Some((frame.origin, frame.z))
        }
        Surface::Revolution {
            point, direction, ..
        } => Some((point, direction)),
        _ => None,
    }
}

const NOT_A_LINE_EDGE: cad_words::Msg = words::THAT_EDGE_IS_NOT_STRAIGHT_OR;

/// The line element `index` (of `kind`) of `body` gives: a straight edge's
/// own, a circle's or arc's axis through its centre, a flat face's normal
/// out of the material through its centre of area, a cylinder's, cone's,
/// sphere's, torus's or turned surface's axis. A point on it and its
/// direction (not made unit), or why it gives none, in the kernel's words.
///
/// The one reading of a line on a body: every axis and
/// direction a feature takes ([`axis_of`], [`direction_of`]) and
/// `shape.locate`, which Move/Copy's preview goes by, so a tool builds by
/// the line it showed.
pub fn element_line(
    body: &crate::Body,
    kind: Kind,
    index: u32,
) -> Result<([f64; 3], [f64; 3]), Text> {
    let t = &body.shape.topology;
    let i = index as usize - 1;
    match kind {
        Kind::Edge => edge_line(&body.shape, index),
        Kind::Face => {
            let f = &t.faces[i];
            let no_axis = || cad_words::Text::from(words::THAT_FACE_HAS_NO_AXIS_PICK);
            match f.surface {
                // a plane's normal out of the material, from its centre of
                // area (FreeCAD's `CenterOfMass`)
                0 => {
                    let (_, centre) = body.shape.shape.face_props(index).map_err(|_| no_axis())?;
                    Ok((centre, f.direction))
                }
                // a cylinder's or a torus's centre and axis
                1 | 4 => Ok((f.location, f.direction)),
                // a cone, a sphere, a turned surface
                2 | 3 | 7 => surface_axis(body, index).ok_or_else(no_axis),
                _ => Err(no_axis()),
            }
        }
        Kind::Vertex => Err(words::THAT_IS_A_POINT_PICK_A.into()),
    }
}

/// The line edge `index` (1-based) of `shape` gives: a straight edge's
/// own, a circle's or arc's axis through its centre (`axes.line_of`).
fn edge_line(shape: &NamedShape, index: u32) -> Result<([f64; 3], [f64; 3]), Text> {
    let e = &shape.topology.edges[index as usize - 1];
    match e.curve {
        _ if e.degenerated => Err(NOT_A_LINE_EDGE.into()),
        0 => Ok((e.start, sub(e.end, e.start))),
        1 => Ok((e.location, e.direction)),
        _ => Err(NOT_A_LINE_EDGE.into()),
    }
}

/// The line a sketch's curve `g` on `plane` gives, in the model: a line's
/// own, a circle's or arc's axis through its centre (the kernel's
/// `axes._curve_line`); a point on it and its direction (not made unit).
pub fn curve_line(plane: &Plane, g: &Geometry) -> Result<([f64; 3], [f64; 3]), Text> {
    match g {
        Geometry::Line { start, end } => {
            let a = plane.place(*start);
            Ok((a, sub(plane.place(*end), a)))
        }
        Geometry::Circle { center, .. } | Geometry::Arc { center, .. } => {
            Ok((plane.place(*center), plane.normal))
        }
        _ => Err(words::THAT_CURVE_IS_NOT_STRAIGHT_OR.into()),
    }
}

const A_POINT: cad_words::Msg = words::THAT_IS_A_POINT_PICK_A_2;

/// Where a 3D sketch keeps its geometry `i` (Freeform's Curves, a 3D
/// Sketch): its flat geometry is only what a view saw, so a point or a line
/// read from it and placed on its plane loses its depth (Move/Copy's Points and Along off the Curves went wrong). `None` for a
/// sketch on a plane.
pub fn space_shape(s: &Sketch, i: usize) -> Option<&SpaceShape> {
    let id = s.state.geometry.get(i)?.id;
    s.state
        .space
        .as_deref()?
        .geometry
        .get(usize::try_from(id.0).ok()?)
}

/// Point `which` (0 its start, 1 its end, 2 its centre) of a 3D sketch's
/// geometry `i`, where it is in space; `None` for a sketch on a plane.
pub fn space_point(s: &Sketch, i: usize, which: u8) -> Option<[f64; 3]> {
    Some(match (space_shape(s, i)?, which) {
        (SpaceShape::Point { at }, _) => *at,
        (SpaceShape::Line { start, .. } | SpaceShape::Arc { start, .. }, 0) => *start,
        (SpaceShape::Line { end, .. } | SpaceShape::Arc { end, .. }, 1) => *end,
        // a whole circle's ends are its seam
        (SpaceShape::WholeCircle { start, .. }, 0 | 1) => *start,
        (SpaceShape::Arc { center, .. }, _)
        | (SpaceShape::Circle { center, .. }, _)
        | (SpaceShape::WholeCircle { center, .. }, _) => *center,
        (SpaceShape::Line { start, end }, _) => [0, 1, 2].map(|k| (start[k] + end[k]) / 2.0),
        (SpaceShape::BSpline { poles, .. }, 0) => *poles.first()?,
        (SpaceShape::BSpline { poles, .. }, 1) => *poles.last()?,
        _ => return None,
    })
}

/// The tags of the curves of sketch `s` joined with the one `tag` names
/// (Freeform's Join, `Space::joined`), it first and the
/// rest in the sketch's order: a pick of any of them is all of them, one
/// curve, in every tool. Just `tag` where it is joined to nothing, on a
/// sketch with no joins, or is gone (its reader says so).
pub fn joined_tags_of(s: &Sketch, tag: u64) -> Vec<u64> {
    let joined = (|| {
        let i = s.tags.iter().position(|t| *t == tag)?;
        let space = s.state.space.as_deref()?;
        let members = space.joined_with(s.state.geometry.get(i)?.id);
        let mut out = vec![tag];
        for geo in members {
            let Some(k) = s.state.geometry.iter().position(|g| g.id == geo) else {
                continue;
            };
            if s.state.geometry[k].construction {
                continue;
            }
            if let Some(t) = s.tags.get(k).filter(|t| **t != tag) {
                out.push(*t);
            }
        }
        Some(out)
    })();
    joined.unwrap_or_else(|| vec![tag])
}

/// [`joined_tags_of`] of a pick: a curve joined to others, a pick of each,
/// the one given first; anything else, itself.
pub fn joined_picks(cx: &Cx<'_>, pick: &Pick) -> Vec<Pick> {
    let Pick::Curve { sketch, tag } = pick else {
        return vec![pick.clone()];
    };
    let Some(s) = (cx.sketch)(*sketch) else {
        return vec![pick.clone()];
    };
    joined_tags_of(&s, *tag)
        .into_iter()
        .map(|tag| Pick::Curve {
            sketch: *sketch,
            tag,
        })
        .collect()
}

/// The edges of a sketch's wires a curve pick stands for, it and those
/// joined with it ([`joined_tags_of`]), as `wires` numbers them; none for a
/// curve not among them (a point, a construction curve, one gone).
pub fn joined_edges(s: &Sketch, sketch: ObjectId, tag: u64, wires: &NamedShape) -> Vec<u32> {
    joined_tags_of(s, tag)
        .into_iter()
        .filter_map(|t| wires.index_of(Kind::Edge, crate::sketch::curve_edge_id(sketch.0, t)))
        .collect()
}

/// Sketch `s`'s geometry `i` as a line, a point on it and its way: where a
/// 3D sketch keeps it in space, else on the sketch's plane (`curve_line`).
pub fn sketch_line(s: &Sketch, i: usize) -> Result<([f64; 3], [f64; 3]), Text> {
    match space_shape(s, i) {
        Some(SpaceShape::Line { start, end }) => Ok((*start, sub(*end, *start))),
        Some(
            SpaceShape::Arc { center, normal, .. } | SpaceShape::WholeCircle { center, normal, .. },
        ) => Ok((*center, *normal)),
        Some(_) => Err(words::THAT_CURVE_IS_NOT_STRAIGHT_OR.into()),
        None => curve_line(&s.plane, &s.state.geometry[i].geometry),
    }
}

/// What an axis pick means: a straight edge or sketch line (construction too), a circle's or arc's
/// axis (an edge, a sketch's), a round face's axis (a cylinder, cone, sphere, torus or turned
/// surface), a flat face's or a plane's normal, an axis. Revolve, Circular Pattern and Move/Copy
/// turn about it.
pub fn axis_of(cx: &Cx<'_>, pick: &Pick) -> Result<Axis, Refusal> {
    let (point, direction) = match pick {
        Pick::Axis { point, direction } => (*point, *direction),
        // a plane faces along its normal
        Pick::Plane { origin, normal } => {
            if unit(*normal).is_none() {
                return refuse(pick, words::THAT_PLANE_HAS_NO_NORMAL);
            }
            (*origin, *normal)
        }
        // a reference axis's line, a reference plane's normal
        Pick::Datum { datum } => {
            let Some(p) = (cx.datum)(*datum) else {
                return refuse(pick, words::THAT_REFERENCE_DID_NOT_BUILD_OR);
            };
            if p.kind == crate::datum::DatumKind::Point {
                return refuse(pick, A_POINT);
            }
            if !p.frame.is_finite() {
                return refuse(pick, NOT_A_PLACE);
            }
            (p.frame.origin, p.frame.z)
        }
        Pick::Curve { sketch, tag } => {
            let (s, _) = curve_of(cx, pick, *sketch, *tag)?;
            let i = s.tags.iter().position(|t| t == tag).unwrap_or_default();
            let line = sketch_line(&s, i).map_err(|why| refusal(pick, why))?;
            // a joined curve is an axis where it is one
            // straight line, its pieces lines along one another
            if !joined_straight(&s, *tag, line) {
                return refuse(pick, words::THAT_JOINED_CURVE_IS_NOT_ONE);
            }
            line
        }
        Pick::Element { target } => {
            let what = kind_word(target.kind());
            let (body, i) = element(cx, pick, target, what)?;
            element_line(body, target.kind(), i).map_err(|why| refusal(pick, why))?
        }
        // a Projected Curve's edge, or the whole curve where it is one
        // edge: its line, as a body's edge's
        Pick::Curve3d { curve, edge } => {
            let Some(shape) = (cx.curves)(*curve) else {
                return refuse(pick, words::THAT_CURVE_DID_NOT_BUILD_OR);
            };
            let index = match edge {
                Some(r) => cad_topo::resolve(r, &shape).one(),
                None => (shape.topology.edges.len() == 1).then_some(1),
            };
            let Some(i) = index else {
                return refuse(pick, words::THAT_EDGE_IS_NO_LONGER_ON);
            };
            edge_line(&shape, i).map_err(|why| refusal(pick, why))?
        }
        Pick::SketchPoint { .. } | Pick::Point { .. } => return refuse(pick, A_POINT),
        Pick::Body { .. } | Pick::Sketch { .. } => {
            return refuse(pick, words::THAT_IS_NOT_AN_AXIS_OR);
        }
    };
    let Some(direction) = unit(direction) else {
        return refuse(pick, words::THAT_LINE_HAS_NO_LENGTH_PICK);
    };
    if !finite(point) {
        return refuse(pick, NOT_A_PLACE);
    }
    Ok(Axis { point, direction })
}

/// What a pick whose numbers are not finite is refused with: a variable
/// that evaluates to no number, or a damaged file, makes one; geometry made of it never builds or never
/// returns.
const NOT_A_PLACE: cad_words::Msg = words::THAT_IS_NOT_A_PLACE_ONE;

fn finite(p: [f64; 3]) -> bool {
    p.iter().all(|x| x.is_finite())
}

/// What a direction pick means: the direction of the line [`axis_of`] reads: a straight edge or
/// sketch line, a circle's or a round face's axis, an axis, a plane's or a flat face's normal.
pub fn direction_of(cx: &Cx<'_>, pick: &Pick) -> Result<[f64; 3], Refusal> {
    axis_of(cx, pick).map(|a| a.direction)
}

/// What a plane pick means: a plane, a flat face (its plane, its normal
/// out of the material).
pub fn plane_of(cx: &Cx<'_>, pick: &Pick) -> Result<PlaneAt, Refusal> {
    match pick {
        Pick::Plane { origin, .. } if !finite(*origin) => refuse(pick, NOT_A_PLACE),
        Pick::Plane { origin, normal } => match unit(*normal) {
            Some(n) => Ok(PlaneAt {
                origin: *origin,
                normal: n,
            }),
            None => refuse(pick, words::THAT_PLANE_HAS_NO_NORMAL),
        },
        Pick::Datum { datum } => {
            let p = datum_of(
                cx,
                pick,
                *datum,
                crate::datum::DatumKind::Plane,
                words::THAT_IS_NOT_A_PLANE_PICK,
            )?;
            Ok(PlaneAt {
                origin: p.frame.origin,
                normal: unit(p.frame.z).unwrap_or(p.frame.z),
            })
        }
        Pick::Element { target } if target.kind() == Kind::Face => {
            let (body, i) = element(cx, pick, target, words::THAT_FACE)?;
            let f = body.shape.topology.faces[i as usize - 1];
            if f.surface != 0 {
                return refuse(pick, words::THAT_FACE_IS_NOT_FLAT_PICK);
            }
            Ok(PlaneAt {
                origin: f.location,
                normal: f.direction,
            })
        }
        _ => refuse(pick, words::THAT_IS_NOT_A_PLANE_PICK),
    }
}

/// The X a plane facing `normal` takes when it says none (a standard plane,
/// a flat face): the part's X, but for a plane facing X, whose X is the
/// part's Y, as the standard planes' are (Top and Front X, Right Y). The
/// app's too, for its preview.
pub use cad_core::frame::plane_x;

/// A plane pick's X, Y and normal: a reference plane's own, else X by
/// [`plane_x`] and Y square to both (what Move/Copy Bodies and Scale go
/// along with Orientation Plane).
pub fn plane_axes_of(cx: &Cx<'_>, pick: &Pick) -> Result<[[f64; 3]; 3], Refusal> {
    if let Pick::Datum { datum } = pick {
        let p = datum_of(
            cx,
            pick,
            *datum,
            crate::datum::DatumKind::Plane,
            words::THAT_IS_NOT_A_PLANE_PICK,
        )?;
        let f = p.frame;
        if let (Some(x), Some(y), Some(z)) = (unit(f.x), unit(f.y), unit(f.z)) {
            return Ok([x, y, z]);
        }
    }
    let n = plane_of(cx, pick)?.normal;
    let x = plane_x(n);
    let y = [
        n[1] * x[2] - n[2] * x[1],
        n[2] * x[0] - n[0] * x[2],
        n[0] * x[1] - n[1] * x[0],
    ];
    Ok([x, y, n])
}

/// A draft's neutral plane: a point on it, its unit normal, and the face
/// it is when it is one (its body and index).
pub type Neutral = ([f64; 3], [f64; 3], Option<(ObjectId, u32)>);

/// What a draft's neutral plane pick means, as FreeCAD's Draft reads it
/// (FeatureDraft.cpp): a plane as it is; a flat face its surface's plane,
/// `BRepAdaptor_Surface::Plane`, whose normal is the surface's own, not
/// turned out of the material (a box's bottom pulls up, as its top does).
/// (point, unit normal, the face when it is one: its body and index).
pub fn neutral_of(cx: &Cx<'_>, pick: &Pick) -> Result<Neutral, Refusal> {
    match pick {
        Pick::Plane { .. } | Pick::Datum { .. } => {
            plane_of(cx, pick).map(|p| (p.origin, p.normal, None))
        }
        Pick::Element { target } if target.kind() == Kind::Face => {
            let (body, i) = element(cx, pick, target, words::THAT_FACE)?;
            let f = body.shape.topology.faces[i as usize - 1];
            if f.surface != 0 {
                return refuse(pick, words::THAT_FACE_IS_NOT_FLAT_PICK);
            }
            let surface = cad_occt::geom::SurfaceHandle::of_face(&body.shape.shape, i)
                .and_then(|h| h.describe())
                .map_err(|_| refusal(pick, words::THAT_FACE_CANNOT_BE_USED))?;
            let cad_occt::geom::Surface::Plane { frame } = surface else {
                return refuse(pick, words::THAT_FACE_IS_NOT_FLAT_PICK);
            };
            let Some(n) = unit(frame.z) else {
                return refuse(pick, words::THAT_FACE_HAS_NO_NORMAL);
            };
            if !finite(frame.origin) {
                return refuse(pick, NOT_A_PLACE);
            }
            Ok((frame.origin, n, Some((body.id, i))))
        }
        _ => refuse(pick, words::THAT_IS_NOT_A_PLANE_PICK),
    }
}

/// What a pick of a flat face to put something on means (a hole's
/// points): the body it is on and its index there.
pub fn flat_face<'b>(cx: &Cx<'b>, pick: &Pick) -> Result<(&'b crate::Body, u32), Refusal> {
    match pick {
        Pick::Element { target } if target.kind() == Kind::Face => {
            let (body, i) = element(cx, pick, target, words::THE_FACE_THE_HOLES_GO_ON)?;
            if body.shape.topology.faces[i as usize - 1].surface != 0 {
                return refuse(pick, words::HOLES_GO_ON_A_FLAT_FACE);
            }
            Ok((body, i))
        }
        _ => refuse(pick, words::PICK_THE_FACE_THE_HOLES_GO),
    }
}

/// What a point pick means: a vertex, a sketch point (construction too), a
/// point.
pub fn point_of(cx: &Cx<'_>, pick: &Pick) -> Result<[f64; 3], Refusal> {
    let p = point_at(cx, pick)?;
    if !finite(p) {
        return refuse(pick, NOT_A_PLACE);
    }
    Ok(p)
}

/// Where a point of a sketch's curve is on its plane: its start (0), its end
/// (1) or its centre (2). Refused where the curve has none.
fn on_curve(pick: &Pick, g: &Geometry, at: u8) -> Result<[f64; 2], Refusal> {
    let of = |t0: f64, t1: f64| if at == 0 { t0 } else { t1 };
    let p = match (g, at) {
        (Geometry::Point { at: p }, _) => Some(*p),
        (Geometry::Line { start, .. }, 0) => Some(*start),
        (Geometry::Line { end, .. }, 1) => Some(*end),
        (Geometry::Circle { center, .. } | Geometry::Ellipse { center, .. }, _)
        | (Geometry::Arc { center, .. } | Geometry::EllipticalArc { center, .. }, 2) => {
            Some(*center)
        }
        (
            Geometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            },
            0 | 1,
        ) => {
            let a = of(*start_angle, *end_angle);
            Some([center[0] + radius * a.cos(), center[1] + radius * a.sin()])
        }
        (
            Geometry::EllipticalArc {
                center,
                major_radius,
                minor_radius,
                angle,
                start_angle,
                end_angle,
            },
            0 | 1,
        ) => {
            let t = of(*start_angle, *end_angle);
            let (x, y) = (major_radius * t.cos(), minor_radius * t.sin());
            let (sin, cos) = angle.sin_cos();
            Some([center[0] + x * cos - y * sin, center[1] + x * sin + y * cos])
        }
        // clamped at its ends, as every one drawn is, it starts and ends on
        // its control points
        (
            Geometry::BSpline {
                poles,
                multiplicities,
                degree,
                periodic: false,
                ..
            },
            0 | 1,
        ) => {
            let clamped = [multiplicities.first(), multiplicities.last()]
                .iter()
                .all(|m| m.is_some_and(|m| m > degree));
            let end = if at == 0 { poles.first() } else { poles.last() };
            end.filter(|_| clamped).copied()
        }
        _ => None,
    };
    match p {
        Some(p) => Ok(p),
        None if at < 2 => refuse(pick, words::THAT_CURVE_HAS_NO_ENDS_TO),
        None => refuse(pick, words::THAT_CURVE_HAS_NO_CENTRE_PICK),
    }
}

fn point_at(cx: &Cx<'_>, pick: &Pick) -> Result<[f64; 3], Refusal> {
    match pick {
        Pick::Point { at } => Ok(*at),
        Pick::Datum { datum } => datum_of(
            cx,
            pick,
            *datum,
            crate::datum::DatumKind::Point,
            words::THAT_IS_NOT_A_POINT_PICK,
        )
        .map(|p| p.frame.origin),
        Pick::SketchPoint { sketch, tag, at } => {
            let (s, g) = curve_of(cx, pick, *sketch, *tag)?;
            // a 3D sketch's point where it is in space
            if let Some(i) = s.tags.iter().position(|t| t == tag)
                && let Some(p) = space_point(&s, i, *at)
            {
                return Ok(p);
            }
            let p = on_curve(pick, &g, *at)?;
            Ok(s.plane.place(p))
        }
        Pick::Element { target } if target.kind() == Kind::Vertex => {
            let (body, i) = element(cx, pick, target, words::THAT_VERTEX)?;
            Ok(body.shape.topology.vertices[i as usize - 1])
        }
        _ => refuse(pick, words::THAT_IS_NOT_A_POINT_PICK),
    }
}

/// What a profile pick means: a whole sketch (its closed regions), as its
/// plane and its wires as built.
pub fn profile_of(cx: &Cx<'_>, pick: &Pick) -> Result<(Plane, NamedShape), Refusal> {
    match pick {
        Pick::Sketch { sketch } => {
            let Some(s) = (cx.sketch)(*sketch) else {
                return refuse(pick, words::THAT_SKETCH_IS_GONE_PICK_IT);
            };
            match (cx.wires)(*sketch) {
                Some(w) => Ok((s.plane, w)),
                None => refuse(pick, words::THAT_SKETCH_HAS_NOTHING_TO_SWEEP),
            }
        }
        _ => refuse(pick, words::THAT_IS_NO_PROFILE_PICK_A),
    }
}

/// What a feature's profile is now (`Profile`), named as feature
/// `feature`'s: a whole sketch's wires (its faces made later, as the
/// Bull's-eye face maker makes them), the faces of some of its regions (an
/// area the curves enclose, split wherever they meet or cross: OCCT's
/// splitter of the plane by its curves, as the kernel's `regions.py`
/// finds them), or a body's flat face whole, its ids kept. With its plane:
/// a sketch's, or the face's (its normal out of the material).
///
/// Regions are made again only when the sketch changed since `cached`
/// was made of it (its wires another shape) or other points pick them;
/// the regions made are given back to be kept for the next build.
pub fn profile_shape(
    cx: &Cx<'_>,
    profile: &crate::Profile,
    feature: u64,
    cached: Option<std::sync::Arc<crate::Regions>>,
    cancel: &cad_occt::Cancel,
) -> Result<(Plane, NamedShape, Option<std::sync::Arc<crate::Regions>>), Refusal> {
    match profile {
        crate::Profile::Sketch(sketch) => {
            let (plane, wires) = profile_of(cx, &Pick::Sketch { sketch: *sketch })?;
            Ok((plane, wires, None))
        }
        crate::Profile::Regions {
            sketch,
            regions,
            bounds,
        } => {
            let pick = Pick::Sketch { sketch: *sketch };
            let (plane, wires) = profile_of(cx, &pick)?;
            if regions.is_empty() {
                return Ok((plane, wires, None));
            }
            if regions.iter().flatten().any(|x| !x.is_finite()) {
                return refuse(&pick, NOT_A_PLACE);
            }
            // each where it is now, found again by the curves round it; one they find no more is lost, as a point
            // on no region is
            let now = match (cx.sketch)(*sketch) {
                Some(s) => crate::profile::regions_now(&s, regions, bounds),
                None => regions.iter().copied().map(Some).collect(),
            };
            let lost: Vec<usize> = (0..now.len()).filter(|k| now[*k].is_none()).collect();
            if !lost.is_empty() {
                return Err(Refusal {
                    regions: lost,
                    ..refusal(&pick, words::A_REGION_PICKED_IS_NO_LONGER)
                });
            }
            let regions: &Vec<[f64; 2]> = &now.into_iter().flatten().collect();
            // kept as made; each build sweeps a copy of its own (OCCT writes
            // into a profile it sweeps)
            if let Some(c) = cached.filter(|c| {
                c.points == *regions
                    && c.wires.shape.is_same(&wires.shape)
                    && c.wires.ids() == wires.ids()
            }) && let Some(faces) = crate::profile::private_copy(&c.faces)
            {
                return Ok((plane, faces, Some(c)));
            }
            match crate::profile::regions_of(feature, &plane, &wires, regions, cancel) {
                Ok(faces) => Ok((
                    plane,
                    crate::profile::private_copy(&faces).unwrap_or_else(|| faces.clone()),
                    Some(std::sync::Arc::new(crate::Regions {
                        wires,
                        points: regions.clone(),
                        faces,
                    })),
                )),
                Err(e) => Err(Refusal {
                    regions: e.points,
                    ..refusal(&pick, e.why.message)
                }),
            }
        }
        crate::Profile::Curve(m) => refuse(&m.curve, words::THAT_IS_A_CURVE_NOT_A),
        // read as chains by the tool that takes them (`curves_profile`)
        crate::Profile::Curves { rows, .. } => match rows.first() {
            Some(m) => refuse(&m.curve, words::CURVES_ARE_READ_WITH_THEIR_CHAINS),
            None => refuse(
                &Pick::Sketch {
                    sketch: ObjectId(0),
                },
                words::THERE_ARE_NO_CURVES,
            ),
        },
        crate::Profile::Face { face } => {
            let Pick::Element { target } = face else {
                return refuse(face, words::THAT_IS_NO_PROFILE_PICK_A);
            };
            if target.kind() != Kind::Face {
                return refuse(face, words::THAT_IS_NO_PROFILE_PICK_A);
            }
            let (body, i) = element(cx, face, target, words::THAT_FACE)?;
            let f = body.shape.topology.faces[i as usize - 1];
            if f.surface != 0 {
                return refuse(face, words::THAT_FACE_IS_NOT_FLAT_PICK_2);
            }
            // a copy, as FreeCAD's binder holds: an edge of the face shared
            // with the body carries the body's other faces' curves, and
            // the check of a revolve of it read them all (a millisecond a
            // face)
            let made = cad_occt::solids::sub_shape_made(&body.shape.shape, Kind::Face, i, true)
                .map_err(|_| refusal(face, words::THAT_FACE_CANNOT_BE_USED))?;
            let named = cad_topo::name(feature, "profile.face", &[&body.shape], made)
                .map_err(|_| refusal(face, words::THAT_FACE_CANNOT_BE_USED))?;
            let Some(normal) = unit(f.direction) else {
                return refuse(face, words::THAT_FACE_HAS_NO_NORMAL);
            };
            if !finite(f.centre) {
                return refuse(face, NOT_A_PLACE);
            }
            // any two directions square to the normal
            let seed = if normal[0].abs() < 0.9 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            };
            let cross = |a: [f64; 3], b: [f64; 3]| {
                [
                    a[1] * b[2] - a[2] * b[1],
                    a[2] * b[0] - a[0] * b[2],
                    a[0] * b[1] - a[1] * b[0],
                ]
            };
            let x_axis = unit(cross(normal, cross(seed, normal))).unwrap_or(seed);
            let y_axis = cross(normal, x_axis);
            Ok((
                Plane {
                    origin: f.centre,
                    x_axis,
                    y_axis,
                    normal,
                },
                named,
                None,
            ))
        }
    }
}

/// What a surface feature's profile is (a surface extrude's, revolve's or
/// sweep's: the kernel's `_surface_extrude` and `sweeps._profile`): a whole
/// sketch's curves, open ones too, its plane its own; or a face's edges as
/// the face lists them, any face (a binder of them that makes no face),
/// its plane through the face's middle square to its normal there. Some of
/// a sketch's regions are refused: a surface takes the whole sketch.
/// `refused`: the feature's own sentence for regions picked, which a
/// surface refuses.
pub fn surface_profile_shape(
    cx: &Cx<'_>,
    profile: &crate::Profile,
    feature: u64,
    refused: cad_words::Msg,
) -> Result<(Plane, NamedShape), Refusal> {
    match profile {
        crate::Profile::Sketch(sketch) => profile_of(cx, &Pick::Sketch { sketch: *sketch }),
        crate::Profile::Regions {
            sketch, regions, ..
        } => {
            let pick = Pick::Sketch { sketch: *sketch };
            if !regions.is_empty() {
                return refuse(&pick, refused);
            }
            profile_of(cx, &pick)
        }
        crate::Profile::Curve(m) => refuse(&m.curve, words::THAT_IS_A_CURVE_NOT_A_2),
        crate::Profile::Curves { rows, .. } => match rows.first() {
            Some(m) => refuse(&m.curve, words::CURVES_ARE_READ_WITH_THEIR_CHAINS),
            None => refuse(
                &Pick::Sketch {
                    sketch: ObjectId(0),
                },
                words::THERE_ARE_NO_CURVES,
            ),
        },
        crate::Profile::Face { face } => {
            let Pick::Element { target } = face else {
                return refuse(face, words::THAT_IS_NO_PROFILE_PICK_A_2);
            };
            if target.kind() != Kind::Face {
                return refuse(face, words::THAT_IS_NO_PROFILE_PICK_A_2);
            }
            let (body, i) = element(cx, face, target, words::THAT_FACE)?;
            let f = body.shape.topology.faces[i as usize - 1];
            let edges: Vec<u32> = body.shape.topology.edges_of_face(i).to_vec();
            let made = cad_occt::sweeps::sub_shapes(&body.shape.shape, Kind::Edge, &edges)
                .map_err(|_| refusal(face, words::THAT_FACE_CANNOT_BE_USED))?;
            let named = cad_topo::name(feature, "profile.edges", &[&body.shape], made)
                .map_err(|_| refusal(face, words::THAT_FACE_CANNOT_BE_USED))?;
            // a plane's normal out of the material, a round face's axis
            // (`FaceInfo::direction`); a face with neither (a freeform one,
            // an extrusion's side) its normal at its middle
            // (the view offered it, this refused it)
            let normal = unit(f.direction).or_else(|| {
                let shape = body.shape.shape.sub_shape(Kind::Face, i).ok()?;
                let (n, _) = cad_occt::fills::face_frame(&shape, f.centre).ok()?;
                unit(n)
            });
            let Some(normal) = normal else {
                return refuse(face, words::THAT_FACE_HAS_NO_NORMAL);
            };
            if !finite(f.centre) {
                return refuse(face, NOT_A_PLACE);
            }
            let seed = if normal[0].abs() < 0.9 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            };
            let cross = |a: [f64; 3], b: [f64; 3]| {
                [
                    a[1] * b[2] - a[2] * b[1],
                    a[2] * b[0] - a[0] * b[2],
                    a[0] * b[1] - a[1] * b[0],
                ]
            };
            let x_axis = unit(cross(normal, cross(seed, normal))).unwrap_or(seed);
            let y_axis = cross(normal, x_axis);
            Ok((
                Plane {
                    origin: f.centre,
                    x_axis,
                    y_axis,
                    normal,
                },
                named,
            ))
        }
    }
}

/// Whether the curves joined with `tag` ([`joined_tags_of`]) lie on `line`
/// (a point on it, its way) as lines: true where it is joined to nothing.
pub(crate) fn joined_straight(s: &Sketch, tag: u64, line: ([f64; 3], [f64; 3])) -> bool {
    let joined = joined_tags_of(s, tag);
    if joined.len() < 2 {
        return true;
    }
    let Some(way) = unit(line.1) else {
        return false;
    };
    let off = |p: [f64; 3]| {
        let d = sub(p, line.0);
        let along = d[0] * way[0] + d[1] * way[1] + d[2] * way[2];
        let o = [0, 1, 2].map(|k| d[k] - along * way[k]);
        (o[0] * o[0] + o[1] * o[1] + o[2] * o[2]).sqrt()
    };
    joined.iter().all(|t| {
        let Some(i) = s.tags.iter().position(|x| x == t) else {
            return false;
        };
        match space_shape(s, i) {
            Some(SpaceShape::Line { start, end }) => off(*start) < 1e-6 && off(*end) < 1e-6,
            _ => false,
        }
    })
}

/// What a path pick means: a model edge or a sketch curve (never
/// construction), as an edge; a curve joined to others
/// all of them, their edges as the sketch's wires hold them.
pub fn path_of(cx: &Cx<'_>, pick: &Pick) -> Result<Shape, Refusal> {
    if let Pick::Curve { sketch, tag } = pick
        && let Some(s) = (cx.sketch)(*sketch)
        && joined_tags_of(&s, *tag).len() > 1
    {
        let Some(wires) = (cx.wires)(*sketch) else {
            return refuse(pick, words::THAT_SKETCH_IS_GONE_PICK_IT);
        };
        let edges = joined_edges(&s, *sketch, *tag, &wires);
        let made = cad_occt::sweeps::sub_shapes(&wires.shape, Kind::Edge, &edges)
            .map_err(|_| refusal(pick, words::THAT_CURVE_CANNOT_BE_USED))?;
        if !crate::skinned::one_chain(&made.shape) {
            return refuse(pick, crate::surface::JOINED_APART);
        }
        return Ok(made.shape);
    }
    match pick {
        Pick::Element { target } if target.kind() == Kind::Edge => {
            let (body, i) = element(cx, pick, target, words::THAT_EDGE)?;
            // a rim a seam splits is picked whole by one of its edges
            let rim = cad_occt::sketch::rim_of(&body.shape.shape, i);
            if rim.len() > 1 {
                return cad_occt::sweeps::sub_shapes(&body.shape.shape, Kind::Edge, &rim)
                    .map(|made| made.shape)
                    .or_else(|_| refuse(pick, words::THAT_EDGE_CANNOT_BE_USED));
            }
            body.shape
                .shape
                .sub_shape(Kind::Edge, i)
                .map_or_else(|_| refuse(pick, words::THAT_EDGE_CANNOT_BE_USED), Ok)
        }
        Pick::Curve { sketch, tag } => {
            let (s, g) = curve_of(cx, pick, *sketch, *tag)?;
            if s.tags
                .iter()
                .position(|t| t == tag)
                .is_some_and(|i| s.state.geometry[i].construction)
            {
                return refuse(pick, words::A_CONSTRUCTION_CURVE_IS_FOR_REFERENCE);
            }
            // a 3D sketch's curve where it is in space, as its wires hold it:
            // its geometry is only the Top Plane's view of it
            if s.state.space.is_some() {
                let Some(wires) = (cx.wires)(*sketch) else {
                    return refuse(pick, words::THAT_SKETCH_IS_GONE_PICK_IT);
                };
                let id = crate::sketch::curve_edge_id(sketch.0, *tag);
                let Some(i) = wires.index_of(Kind::Edge, id) else {
                    return refuse(pick, words::THAT_IS_A_POINT_NOT_A);
                };
                return wires
                    .shape
                    .sub_shape(Kind::Edge, i)
                    .map_or_else(|_| refuse(pick, words::THAT_CURVE_CANNOT_BE_USED), Ok);
            }
            let Some((curve, _, _)) = crate::sketch::placed_curve(&s.plane, &g) else {
                return refuse(pick, words::THAT_IS_A_POINT_NOT_A);
            };
            let h = curve
                .to_occt()
                .map_err(|_| refusal(pick, words::THAT_CURVE_CANNOT_BE_USED))?;
            let (f, l, _, _) = h
                .range()
                .map_err(|_| refusal(pick, words::THAT_CURVE_CANNOT_BE_USED))?;
            h.edge(f, l)
                .map_err(|_| refusal(pick, words::THAT_CURVE_CANNOT_BE_USED))
        }
        // a Projected Curve's edge, or the whole curve
        Pick::Curve3d { curve, edge } => {
            let Some(shape) = (cx.curves)(*curve) else {
                return refuse(pick, words::THAT_CURVE_DID_NOT_BUILD_OR);
            };
            match edge {
                Some(r) => {
                    let Some(i) = cad_topo::resolve(r, &shape).one() else {
                        return refuse(pick, words::THAT_EDGE_IS_NO_LONGER_ON);
                    };
                    shape
                        .shape
                        .sub_shape(Kind::Edge, i)
                        .map_or_else(|_| refuse(pick, words::THAT_EDGE_CANNOT_BE_USED), Ok)
                }
                None => Ok(shape.shape),
            }
        }
        _ => refuse(pick, words::THAT_IS_NO_PATH_PICK_EDGES),
    }
}

/// What a body pick means: the body's id (picked by a face of it, or its
/// row), the body there before the feature.
pub fn bodies_of(cx: &Cx<'_>, pick: &Pick) -> Result<ObjectId, Refusal> {
    let id = match pick {
        Pick::Body { body } => *body,
        // the body the element picked is on now, else the one it was on
        Pick::Element { target } => match cx.as_last(target).on(cx.bodies) {
            (Some(b), _) => b.id,
            (None, _) => target.body,
        },
        _ => return refuse(pick, words::THAT_IS_NOT_A_BODY_PICK),
    };
    if crate::bodies::made_by_of(id).is_some() {
        return refuse(pick, words::THAT_IS_EVERY_BODY_A_PATTERN);
    }
    if cx.bodies.get(id).is_none() {
        return refuse(pick, words::THAT_BODY_IS_NOT_HERE_BEFORE);
    }
    Ok(id)
}

/// The bodies a pick in a box of bodies means: the one picked, or every
/// body a pattern made where the pick stands for them
/// ([`crate::bodies::made_by`]), as many as it made
/// before this feature, in the part's order.
pub fn bodies_each(cx: &Cx<'_>, pick: &Pick) -> Result<Vec<ObjectId>, Refusal> {
    let Pick::Body { body } = pick else {
        return bodies_of(cx, pick).map(|id| vec![id]);
    };
    let Some(pattern) = crate::bodies::made_by_of(*body) else {
        return bodies_of(cx, pick).map(|id| vec![id]);
    };
    let made: Vec<ObjectId> = cx
        .bodies
        .0
        .iter()
        .map(|b| b.id)
        .filter(|id| *id != pattern && crate::bodies::maker_of(*id) == pattern)
        .collect();
    if made.is_empty() {
        return refuse(pick, words::THAT_PATTERN_MADE_NO_BODIES_BEFORE);
    }
    Ok(made)
}

/// What a cutter (or where an end stops) means: a plane, a flat face (its
/// whole plane), a curved face (as it is), a body (a surface's or a
/// solid's shape whole), a sketch.
pub fn cutter_of(cx: &Cx<'_>, pick: &Pick) -> Result<Cutter, Refusal> {
    match pick {
        Pick::Plane { .. } | Pick::Datum { .. } => plane_of(cx, pick).map(Cutter::Plane),
        Pick::Element { target } if target.kind() == Kind::Face => {
            let (body, i) = element(cx, pick, target, words::THAT_FACE)?;
            let f = body.shape.topology.faces[i as usize - 1];
            if f.surface == 0 {
                return Ok(Cutter::Plane(PlaneAt {
                    origin: f.location,
                    normal: f.direction,
                }));
            }
            let shape = body
                .shape
                .shape
                .sub_shape(Kind::Face, i)
                .map_err(|_| refusal(pick, words::THAT_FACE_CANNOT_BE_USED))?;
            Ok(Cutter::Face(shape, (f.low, f.high)))
        }
        Pick::Body { .. } => {
            let id = bodies_of(cx, pick)?;
            let b = cx.bodies.get(id).expect("checked by bodies_of");
            Ok(Cutter::Body(b.shape.clone()))
        }
        Pick::Sketch { sketch } => {
            let (plane, wires) = profile_of(cx, pick)?;
            let _ = sketch;
            Ok(Cutter::Sketch(wires, plane))
        }
        _ => refuse(pick, words::THAT_CANNOT_CUT_OR_END_ANYTHING),
    }
}

/// What an edges input means (Fillet's, Chamfer's): model edges, all on one
/// body, each found again (a split one as all its pieces); each pick's
/// verdict, and, where it cannot be used, why.
/// `what` names a pick in a reason ("The edge it rounds").
pub fn edges_of<'b>(
    cx: &Cx<'b>,
    edges: &[Target],
    what: impl Into<Text>,
) -> (Vec<PickVerdict>, Option<&'b crate::Body>, Vec<(usize, u32)>) {
    let (picks, body, found) = elements_of(
        cx,
        edges,
        "edges",
        what.into(),
        words::ITS_EDGES_ARE_ALL_ON_ONE,
    );
    // a face stands for all its edges but its seams (a fillet's or a
    // chamfer's face): each, once
    let Some(b) = body.filter(|_| edges.iter().any(|t| t.kind() == Kind::Face)) else {
        return (picks, body, found);
    };
    let t = &b.shape.topology;
    let mut out: Vec<(usize, u32)> = vec![];
    for (k, i) in found {
        if edges[k].kind() != Kind::Face {
            out.push((k, i));
            continue;
        }
        for &e in t.edges_of_face(i) {
            // a seam bounds the one face on both sides
            let seam = t.faces_of_edge(e).iter().all(|f| *f == i);
            if !seam {
                out.push((k, e));
            }
        }
    }
    out.sort_by_key(|(k, i)| (*i, *k));
    out.dedup_by_key(|(_, i)| *i);
    (picks, body, out)
}

/// What a faces input means (Shell's, Draft's): model faces, all on one
/// body, each found again (a split one as all its pieces). `what` names a
/// pick in a reason ("The face it drafts").
pub fn faces_of_body<'b>(
    cx: &Cx<'b>,
    faces: &[Target],
    what: impl Into<Text>,
) -> (Vec<PickVerdict>, Option<&'b crate::Body>, Vec<(usize, u32)>) {
    elements_of(
        cx,
        faces,
        "faces",
        what.into(),
        words::ITS_FACES_ARE_ALL_ON_ONE,
    )
}

/// The same for an input of another name than "faces" (a shell's faces kept
/// solid).
pub fn faces_of_body_in<'b>(
    cx: &Cx<'b>,
    faces: &[Target],
    role: &'static str,
    what: impl Into<Text>,
) -> (Vec<PickVerdict>, Option<&'b crate::Body>, Vec<(usize, u32)>) {
    elements_of(
        cx,
        faces,
        role,
        what.into(),
        words::ITS_FACES_ARE_ALL_ON_ONE,
    )
}

/// `apart`: the reason of a pick on another body than the first's.
fn elements_of<'b>(
    cx: &Cx<'b>,
    targets: &[Target],
    role: &'static str,
    what: Text,
    apart: cad_words::Msg,
) -> (Vec<PickVerdict>, Option<&'b crate::Body>, Vec<(usize, u32)>) {
    let mut picks = vec![];
    let mut found: Vec<(usize, u32)> = vec![];
    let mut body: Option<&'b crate::Body> = None;
    for (k, e) in targets.iter().enumerate() {
        let (mut pick, at) = cx.as_last(e).pick(cx.bodies, role, k, what.clone(), true);
        cx.refresh(e, at.as_ref().map(|(b, _)| *b), &pick.verdict);
        // the body each is on now, whichever it was picked on
        if let Some((b, indices)) = at
            && {
                let one = body.is_none_or(|first| first.id == b.id);
                if !one {
                    pick.problem = Some(apart.into());
                }
                one
            }
        {
            body = Some(b);
            found.extend(indices.into_iter().map(|i| (k, i)));
        }
        cx.verdicts
            .borrow_mut()
            .push((e.clone(), pick.verdict.clone()));
        picks.push(pick);
    }
    found.sort_by_key(|(k, i)| (*i, *k));
    found.dedup_by_key(|(_, i)| *i);
    (picks, body, found)
}

/// A feature's refusal of its picks: the first reason, and every refused
/// pick's in the details (`input index: reason`, a line each) and as the
/// build's refused picks, by input (the tool contract's id) and place, for
/// the boxes' verdicts; a profile's, by its first
/// pick's place, as those of its regions it is of.
pub fn refusals(refused: &[(&str, usize, Refusal)]) -> BuildError {
    let mut picks: Vec<(&str, usize, &cad_words::Text)> = vec![];
    for (input, k, r) in refused {
        match r.regions.as_slice() {
            [] => picks.push((input, *k, &r.reason)),
            regions => picks.extend(regions.iter().map(|i| (*input, k + i, &r.reason))),
        }
    }
    let lines: Vec<String> = picks
        .iter()
        // the details, the engine's own words: English
        .map(|(input, k, reason)| format!("{input} {}: {}", k + 1, reason.english()))
        .collect();
    BuildError::new(
        words::CANNOT_USE_A_PICK,
        refused
            .first()
            .map_or_else(cad_words::Text::default, |r| r.2.reason.clone()),
    )
    .detail(lines.join("\n"))
    .refused(
        picks
            .into_iter()
            .map(|(input, index, reason)| cad_model::Refused {
                input: input.to_owned(),
                index,
                reason: (*reason).clone(),
            })
            .collect(),
    )
}

/// One input's single pick read by a helper, refused as that input's.
pub fn one<T>(input: &str, r: Result<T, Refusal>) -> Result<T, BuildError> {
    r.map_err(|e| refusals(&[(input, 0, e)]))
}

/// The box of a cutter that has one.
pub fn cutter_box(c: &Cutter) -> Option<([f64; 3], [f64; 3])> {
    match c {
        Cutter::Plane(_) => None,
        Cutter::Face(_, b) => Some(*b),
        Cutter::Body(s) | Cutter::Sketch(s, _) => Some(box_of(s)),
    }
}
