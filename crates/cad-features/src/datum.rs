//! Reference geometry: a reference plane, axis or point (Plane, Axis and
//! Point), no body, placed by the attacher's table (`attach`) from what it
//! is placed by, and following it: each reference is kept as what it is (a
//! standard plane, axis or the origin; another plane, axis or point; a
//! body's face, edge or vertex by its reference; a sketch's curve or point
//! by its lasting tag), found again at every build where it is now, and the
//! datum placed again.
//!
//! What a datum loses it says, never keeps an old placement silently
//! (FreeCAD's attacher keeps it on a failure, positionBySupport, and
//! before the app's patch 0014 called a datum whose references were all
//! gone attached): a reference gone fails it ("missing geometry", the
//! older engine's words), one that no longer fits its method fails it in
//! the method's words, a plane or axis it is placed by that failed fails
//! it too; what uses it then fails or keeps its own last good, saying so.
//! The datum's last good frame stays in its last good result, for the
//! tree to show it where it was, its card saying why it is not following.

use crate::attach::PlaneMethod;
use crate::attach::{self, Frame, Given, Input, Kind, Method, ParallelAxes};
use crate::bodies::Bodies;
use crate::sketch::{Sketch, placed_curve};
use crate::target::Target;
use crate::{Built, Cx};
use cad_model::{BuildError, ObjectId};
use cad_occt::Kind as Element;
use cad_protocol::sketch::Geometry;
use cad_words::features::datum as words;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// What a reference geometry feature is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatumKind {
    Plane,
    Axis,
    Point,
}

/// One of the part's own planes, axes or its origin: never moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Standard {
    XyPlane,
    XzPlane,
    YzPlane,
    XAxis,
    YAxis,
    ZAxis,
    Origin,
}

impl Standard {
    /// The placement FreeCAD gives its origin's feature
    /// (App/Datums.cpp:262-270): the XZ plane turned a quarter about X (its
    /// normal -Y), the YZ plane and the Y axis a third about (1, 1, 1), the
    /// Z axis a third about (1, -1, 1). A plane's normal is its z; an
    /// origin axis runs along its x.
    pub fn frame(self) -> Frame {
        let f = |x: [f64; 3], y: [f64; 3], z: [f64; 3]| Frame {
            origin: [0.0; 3],
            x,
            y,
            z,
        };
        match self {
            Standard::XyPlane | Standard::XAxis | Standard::Origin => Frame::WORLD,
            Standard::XzPlane => f([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]),
            Standard::YzPlane | Standard::YAxis => {
                f([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0])
            }
            Standard::ZAxis => f([0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
        }
    }

    pub fn kind(self) -> DatumKind {
        match self {
            Standard::XyPlane | Standard::XzPlane | Standard::YzPlane => DatumKind::Plane,
            Standard::XAxis | Standard::YAxis | Standard::ZAxis => DatumKind::Axis,
            Standard::Origin => DatumKind::Point,
        }
    }

    /// The line an angle to it turns from, a standard plane's (the kernel's
    /// `_angle_support`): its origin axis, along that axis's own +.
    fn turns_from(self) -> [f64; 3] {
        match self {
            Standard::XzPlane => [0.0, 1.0, 0.0],
            Standard::YzPlane => [1.0, 0.0, 0.0],
            _ => [0.0, 0.0, 1.0],
        }
    }
}

/// What a datum is placed by, as it keeps it.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "ref", rename_all = "snake_case")]
pub enum DatumRef {
    /// A standard plane, axis or the origin.
    Standard { which: Standard },
    /// Another reference plane, axis or point: followed where it goes.
    Datum { datum: ObjectId },
    /// A body's face, edge or vertex, by its reference, read on the
    /// bodies feature `base` leaves (the last before the datum to change
    /// the body: kept so by the engine's rechain).
    Element {
        target: Target,
        base: Option<ObjectId>,
    },
    /// A sketch's curve (construction too) by its lasting tag: a point's
    /// own curve is its point.
    Curve { sketch: ObjectId, tag: u64 },
    /// A sketch's point: a curve's start (0), end (1) or centre (2).
    Point { sketch: ObjectId, tag: u64, at: u8 },
    /// An edge of a curve in space (a Projected Curve, a Bridge Curve): of no
    /// body.
    Curve3d {
        curve: ObjectId,
        edge: cad_topo::Reference,
    },
}

impl DatumRef {
    /// The object it reads, besides the bodies.
    pub fn reads(&self) -> Option<ObjectId> {
        match self {
            DatumRef::Standard { .. } => None,
            DatumRef::Datum { datum } => Some(*datum),
            DatumRef::Element { base, .. } => *base,
            DatumRef::Curve { sketch, .. } | DatumRef::Point { sketch, .. } => Some(*sketch),
            DatumRef::Curve3d { curve, .. } => Some(*curve),
        }
    }
}

/// A reference plane, axis or point: how it is placed, by what, and its
/// offset's mm or its angle's degrees.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Datum {
    pub method: Method,
    pub refs: Vec<DatumRef>,
    #[serde(default)]
    pub value: f64,
    /// Held where it is, by nothing: a datum a Collapse
    /// kept, its references gone with the features they were on. Its
    /// method says only what it is (a plane, an axis or a point).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed: Option<Frame>,
    /// The axes a plane Parallel Through a Point has. None is
    /// [`ParallelAxes::Against`], on one made before it was kept: it builds as
    /// it did, whatever is edited of it, and what is drawn on it stays where
    /// it is. On a plane placed another way it changes nothing, and is there
    /// only where one of those was, for it to go back to ([`Datum::axes_after`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axes: Option<ParallelAxes>,
}

impl Datum {
    /// The `axes` a datum placed by `method` keeps, put in the place of
    /// `before` (none: a new one). A plane made Parallel Through a Point, or
    /// made so of one placed another way, is set out as the plane it is
    /// parallel to; one that was so already stays as it is, its method changed
    /// and changed back too.
    pub fn axes_after(method: Method, before: Option<&Datum>) -> Option<ParallelAxes> {
        let through = |m: Method| m == Method::Plane(PlaneMethod::ParallelThrough);
        let axes = match before {
            Some(d) => d.axes.unwrap_or(if through(d.method) {
                ParallelAxes::Against
            } else {
                ParallelAxes::Along
            }),
            None => ParallelAxes::Along,
        };
        // said only where it is not what none says there
        match (through(method), axes) {
            (true, ParallelAxes::Along) | (false, ParallelAxes::Against) => Some(axes),
            _ => None,
        }
    }

    pub fn kind(&self) -> DatumKind {
        match self.method {
            Method::Plane(_) => DatumKind::Plane,
            Method::Axis(_) => DatumKind::Axis,
            Method::Point(_) => DatumKind::Point,
        }
    }

    /// The same datum held at `frame`, by nothing: what a Collapse keeps of
    /// it (its frame where it built, its kind; references, offset and angle
    /// gone with what they named).
    pub fn fixed_at(&self, frame: Frame) -> Datum {
        Datum {
            method: self.method,
            refs: vec![],
            value: 0.0,
            fixed: Some(frame),
            axes: None,
        }
    }

    /// The objects it is built from, each once, in order.
    pub fn links(&self) -> Vec<ObjectId> {
        let mut out: Vec<ObjectId> = vec![];
        for id in self.refs.iter().filter_map(DatumRef::reads) {
            if !out.contains(&id) {
                out.push(id);
            }
        }
        out
    }

    /// A feature deleted: its elements read on what it built on (`new`);
    /// another datum or a sketch deleted keeps its id, and the datum fails
    /// saying something it was given is gone.
    pub fn relink(&mut self, old: ObjectId, new: Option<ObjectId>) -> bool {
        let mut changed = false;
        for r in &mut self.refs {
            if let DatumRef::Element { base, .. } = r
                && *base == Some(old)
            {
                *base = new;
                changed = true;
            }
        }
        changed
    }

    /// Whether `value` is something it takes: an offset (mm) or an angle
    /// (degrees).
    pub fn has_value(&self) -> bool {
        matches!(
            self.method,
            Method::Plane(PlaneMethod::Offset | PlaneMethod::Angle)
        )
    }
}

/// Where a datum is, as its build placed it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    pub kind: DatumKind,
    pub frame: Frame,
    /// Its references as this build found them (as the model keeps each,
    /// as found: what its next build reads it as).
    #[serde(default)]
    pub refs: Vec<(Target, Target)>,
}

impl Placed {
    /// An axis's direction, a plane's normal: its z.
    pub fn direction(&self) -> [f64; 3] {
        self.frame.z
    }
}

/// A datum as its references take it: a plane its endless face, an axis
/// its line along its z, a point its origin; each held at its frame.
pub fn input_of(kind: DatumKind, frame: Frame) -> Input {
    match kind {
        DatumKind::Plane => Input {
            kind: Kind::PlaneObject { axis: frame.z },
            given: Given::Plane,
            placement: frame,
            body: None,
        },
        DatumKind::Axis => Input {
            kind: Kind::LineObject {
                point: frame.origin,
                direction: frame.z,
            },
            given: Given::Line {
                base: [0.0, 0.0, 1.0],
            },
            placement: frame,
            body: None,
        },
        DatumKind::Point => Input {
            kind: Kind::PointObject { at: frame.origin },
            given: Given::Point,
            placement: frame,
            body: None,
        },
    }
}

/// A standard plane, axis or the origin as references take it (an origin
/// axis an `App::Line`, along its x).
pub fn standard_input(which: Standard) -> Input {
    let frame = which.frame();
    match which.kind() {
        DatumKind::Plane => Input {
            kind: Kind::PlaneObject {
                axis: which.turns_from(),
            },
            given: Given::Plane,
            placement: frame,
            body: None,
        },
        DatumKind::Axis => Input {
            kind: Kind::LineObject {
                point: frame.origin,
                direction: frame.x,
            },
            given: Given::Line {
                base: [1.0, 0.0, 0.0],
            },
            placement: frame,
            body: None,
        },
        DatumKind::Point => input_of(DatumKind::Point, frame),
    }
}

/// Why a reference gives nothing now.
#[derive(Clone, Debug)]
pub enum Lost {
    /// It is gone from the model (its object deleted, its element no
    /// longer found): the kernel's "missing geometry".
    Gone(cad_words::Text),
    /// What it is placed by did not build.
    Failed(cad_words::Text),
}

/// What a body's element is as a reference: its kind read off its body's
/// topology, its shape, and the body it is on.
pub fn element_input(
    body: &crate::Body,
    kind: Element,
    index: u32,
) -> Result<Input, cad_words::Text> {
    let shape = body
        .shape
        .shape
        .sub_shape(kind, index)
        .map_err(|e| words::that_cannot_place_it_e(e.text()))?;
    let t = &body.shape.topology;
    let kind = match kind {
        Element::Face => {
            let f = t.faces[index as usize - 1];
            if f.surface == 0 {
                Kind::FlatFace {
                    normal: f.direction,
                }
            } else {
                Kind::CurvedFace {
                    round: matches!(f.surface, 1 | 2),
                }
            }
        }
        Element::Edge => {
            let e = t.edges[index as usize - 1];
            match e.curve {
                0 => Kind::Straight {
                    ends: cad_occt::attach::edge_ends(&shape)
                        .map_err(|e| words::that_edge_cannot_place_it_e(e.text()))?,
                },
                1 => Kind::Curve { circle: true },
                _ => Kind::Curve { circle: false },
            }
        }
        Element::Vertex => Kind::Vertex {
            at: t.vertices[index as usize - 1],
        },
    };
    Ok(Input {
        kind,
        given: Given::Shape(shape),
        placement: body_placement(body),
        body: Some(body.id),
    })
}

/// The placement FreeCAD's attacher reads for a reference on `body` (its
/// object's, `Place`): the world's, but for a body moved or copied as a
/// whole, whose shape the move placed by a locations `Part::Compound`
/// (`cad_occt::attach::shape_placement`). A body moved twice over has
/// both motions where the kernel's compound has the last one's alone.
pub fn body_placement(body: &crate::Body) -> Frame {
    cad_occt::attach::shape_placement(&body.shape.shape)
        .map(|p| Frame {
            origin: [p[0], p[1], p[2]],
            x: [p[3], p[4], p[5]],
            y: [p[6], p[7], p[8]],
            z: [p[9], p[10], p[11]],
        })
        .unwrap_or(Frame::WORLD)
}

/// A sketch's point in its own coordinates: a curve's start (0), end (1)
/// or centre (2, a line's middle); a point itself.
fn sketch_point_2d(g: &Geometry, at: u8) -> Option<[f64; 2]> {
    Some(match (g, at) {
        (Geometry::Point { at: p }, _) => *p,
        (Geometry::Line { start, .. }, 0) => *start,
        (Geometry::Line { end, .. }, 1) => *end,
        (Geometry::Line { start, end }, _) => {
            [0.5 * (start[0] + end[0]), 0.5 * (start[1] + end[1])]
        }
        (Geometry::Circle { center, .. }, _)
        | (Geometry::Ellipse { center, .. }, _)
        | (Geometry::Arc { center, .. }, 2)
        | (Geometry::EllipticalArc { center, .. }, 2) => *center,
        (
            Geometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            },
            k,
        ) => {
            let a = if k == 0 { *start_angle } else { *end_angle };
            [center[0] + radius * a.cos(), center[1] + radius * a.sin()]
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
            k,
        ) => {
            let t = if k == 0 { *start_angle } else { *end_angle };
            let (u, v) = (major_radius * t.cos(), minor_radius * t.sin());
            let (c, s) = (angle.cos(), angle.sin());
            [center[0] + u * c - v * s, center[1] + u * s + v * c]
        }
        (Geometry::BSpline { poles, .. }, 0) => *poles.first()?,
        (Geometry::BSpline { poles, .. }, _) => *poles.last()?,
    })
}

/// A sketch's curve or point as a reference: a curve's edge as the sketch
/// places it, held by the sketch (FreeCAD's `edge<n>`, construction too), a point's vertex.
pub fn sketch_input(s: &Sketch, tag: u64, point: Option<u8>) -> Result<Input, Lost> {
    let gone = || Lost::Gone(words::THAT_IS_NO_LONGER_IN_ITS.into());
    let i = s.tags.iter().position(|t| *t == tag).ok_or_else(gone)?;
    let g = &s.state.geometry[i].geometry;
    let placement = Frame {
        origin: s.plane.origin,
        x: s.plane.x_axis,
        y: s.plane.y_axis,
        z: s.plane.normal,
    };
    let vertex_at = |at: [f64; 3]| -> Result<Input, Lost> {
        let shape = cad_occt::sketch::vertex(at).map_err(|e| Lost::Gone(e.text()))?;
        Ok(Input {
            kind: Kind::Vertex { at },
            given: Given::Shape(shape),
            placement,
            body: None,
        })
    };
    // a 3D sketch's point where it is in space, never where its plane has it
    // (a Plane through a Curves point went through the point under it)
    let vertex = |which: u8| -> Result<Input, Lost> {
        match crate::resolve::space_point(s, i, which) {
            Some(at) => vertex_at(at),
            None => vertex_at(s.plane.place(sketch_point_2d(g, which).ok_or_else(gone)?)),
        }
    };
    if let Some(at) = point {
        return vertex(at);
    }
    let curve = match s.state.space.as_deref() {
        Some(_) => crate::resolve::space_shape(s, i).and_then(crate::sketch::space_curve),
        None => placed_curve(&s.plane, g),
    };
    let Some((curve, _, _)) = curve else {
        // a point's own curve is its point
        return vertex(0);
    };
    let bad = |e: cad_words::Text| Lost::Gone(words::that_curve_cannot_place_it_e(e));
    let h = curve.to_occt().map_err(|e| bad(e.text()))?;
    let (first, last, _, _) = h.range().map_err(|e| bad(e.text()))?;
    let edge = h.edge(first, last).map_err(|e| bad(e.text()))?;
    let kind = match g {
        Geometry::Line { start, end } => Kind::Straight {
            ends: match (
                crate::resolve::space_point(s, i, 0),
                crate::resolve::space_point(s, i, 1),
            ) {
                (Some(a), Some(b)) => [a, b],
                _ => [s.plane.place(*start), s.plane.place(*end)],
            },
        },
        Geometry::Circle { .. } | Geometry::Arc { .. } => Kind::Curve { circle: true },
        _ => Kind::Curve { circle: false },
    };
    Ok(Input {
        kind,
        given: Given::Shape(edge),
        placement,
        body: None,
    })
}

/// What a datum reads to build: the results of what it links (`read`,
/// `failed` why one did not build), and the sketches as built.
pub struct Reads<'a> {
    pub read: &'a dyn Fn(ObjectId) -> Option<Arc<Built>>,
    pub failed: &'a dyn Fn(ObjectId) -> Option<cad_words::Text>,
    pub sketch: &'a dyn Fn(ObjectId) -> Option<Sketch>,
    /// Its references as its last build found them.
    pub last: &'a [(Target, Target)],
}

/// Each reference of `datum` as the table takes it, or why it gives
/// nothing now (what a request is checked by, and the lost ones named).
pub fn inputs_of(datum: &Datum, reads: &Reads<'_>) -> Vec<Result<Input, Lost>> {
    inputs(datum, reads).0
}

/// `inputs`' answer: each reference taken, or why not, and those found.
type Taken = (Vec<Result<Input, Lost>>, Vec<(Target, Target)>);

/// Each reference as the table takes it, or why it gives nothing now; and
/// the references found, for the result.
fn inputs(datum: &Datum, reads: &Reads<'_>) -> Taken {
    let mut found = vec![];
    let mut out = datum
        .refs
        .iter()
        .map(|r| match r {
            DatumRef::Standard { which } => Ok(standard_input(*which)),
            DatumRef::Datum { datum } => match (reads.read)(*datum) {
                Some(b) => match &*b {
                    Built::Datum(p) => Ok(input_of(p.kind, p.frame)),
                    _ => Err(Lost::Gone(words::THAT_IS_NOT_A_PLANE_AN.into())),
                },
                None => match (reads.failed)(*datum) {
                    Some(why) => Err(Lost::Failed(why)),
                    None => Err(Lost::Gone(words::A_REFERENCE_IT_IS_PLACED_BY.into())),
                },
            },
            DatumRef::Element { target, base } => {
                let built = (*base).and_then(reads.read);
                let Some(bodies) = built.as_deref().and_then(Built::bodies) else {
                    return Err(Lost::Gone(words::THE_BODY_IT_IS_PLACED_ON.into()));
                };
                let cx = Cx::of(bodies).with_last(reads.last);
                element_found(&cx, bodies, target, &mut found)
            }
            DatumRef::Curve { sketch, tag } | DatumRef::Point { sketch, tag, .. } => {
                let point = match r {
                    DatumRef::Point { at, .. } => Some(*at),
                    _ => None,
                };
                match (reads.sketch)(*sketch) {
                    Some(s) => sketch_input(&s, *tag, point),
                    None => Err(Lost::Gone(words::ITS_SKETCH_IS_GONE.into())),
                }
            }
            DatumRef::Curve3d { curve, edge } => {
                let built = (reads.read)(*curve);
                let Some(Built::Solid { tool: Some(t), .. }) = built.as_deref() else {
                    return Err(match (reads.failed)(*curve) {
                        Some(why) => Lost::Failed(why),
                        None => Lost::Gone(words::THE_CURVE_IT_IS_PLACED_BY.into()),
                    });
                };
                let gone = || Lost::Gone(words::THAT_EDGE_IS_NO_LONGER_ON.into());
                let at = cad_topo::resolve(edge, t).one().ok_or_else(gone)?;
                let own = crate::Body {
                    id: *curve,
                    changed_by: *curve,
                    from: None,
                    shape: t.clone(),
                    sheet: None,
                };
                element_input(&own, Element::Edge, at)
                    .map(|i| Input { body: None, ..i })
                    .map_err(Lost::Gone)
            }
        })
        .collect::<Vec<_>>();
    // a curve joined to others (Freeform's Join) is one
    // curve: placed by a point too, by the piece of it the point is on
    let at = out.iter().find_map(|i| match i {
        Ok(Input {
            kind: Kind::Vertex { at },
            ..
        }) => Some(*at),
        _ => None,
    });
    for (k, r) in datum.refs.iter().enumerate() {
        if let DatumRef::Curve { sketch, tag } = r
            && let Some(s) = (reads.sketch)(*sketch)
            && crate::resolve::joined_tags_of(&s, *tag).len() > 1
        {
            out[k] = joined_input(&s, *tag, at);
        }
    }
    (out, found)
}

/// A curve of a 3D sketch joined to others (Freeform's Join) as a reference, one curve: straight only where they all
/// lie on one line; read where a point places it too as the piece of it
/// nearest that point, else as the piece whose start meets none of the
/// others (where the curve starts), else as the one picked.
fn joined_input(s: &Sketch, tag: u64, at: Option<[f64; 3]>) -> Result<Input, Lost> {
    let tags = crate::resolve::joined_tags_of(s, tag);
    let mut pieces = vec![];
    for t in &tags {
        pieces.push((*t, sketch_input(s, *t, None)?));
    }
    let far = |i: &Input, p: [f64; 3]| match &i.given {
        Given::Shape(edge) => edge
            .distances_of(&[p])
            .ok()
            .and_then(|d| d.first().copied())
            .unwrap_or(f64::INFINITY),
        _ => f64::INFINITY,
    };
    let index = |t: u64| s.tags.iter().position(|x| *x == t);
    let end = |t: u64, which: u8| index(t).and_then(|i| crate::resolve::space_point(s, i, which));
    let starts_free = |t: u64| {
        let Some(start) = end(t, 0) else {
            return false;
        };
        let meets = |p: [f64; 3]| (0..3).map(|k| (p[k] - start[k]).powi(2)).sum::<f64>() < 1e-12;
        !tags
            .iter()
            .filter(|o| **o != t)
            .any(|o| end(*o, 0).is_some_and(meets) || end(*o, 1).is_some_and(meets))
    };
    let chosen = match at {
        Some(p) => pieces
            .iter()
            .min_by(|a, b| far(&a.1, p).total_cmp(&far(&b.1, p))),
        None => pieces.iter().find(|(t, _)| starts_free(*t)),
    };
    let Some((_, input)) = chosen.or(pieces.first()) else {
        return Err(Lost::Gone(words::THAT_IS_NO_LONGER_IN_ITS.into()));
    };
    let mut input = input.clone();
    let straight = index(tag)
        .and_then(|i| crate::resolve::sketch_line(s, i).ok())
        .is_some_and(|line| crate::resolve::joined_straight(s, tag, line));
    if !straight {
        input.kind = Kind::Curve { circle: false };
    }
    Ok(input)
}

/// A body's element as the last build found it, found again on `bodies`
/// (kept, followed, found by geometry; lost or ambiguous it is gone,
/// never guessed); what it found is kept for the next build.
fn element_found(
    cx: &Cx<'_>,
    bodies: &Bodies,
    target: &Target,
    found: &mut Vec<(Target, Target)>,
) -> Result<Input, Lost> {
    let (pick, at) =
        cx.as_last(target)
            .pick(bodies, "reference", 0, words::WHAT_IT_IS_PLACED_BY, false);
    cx.refresh(target, at.as_ref().map(|(b, _)| *b), &pick.verdict);
    found.extend(cx.take_found());
    match at {
        Some((body, v)) if v.len() == 1 => {
            element_input(body, target.kind(), v[0]).map_err(Lost::Gone)
        }
        _ => Err(Lost::Gone(
            pick.problem
                .unwrap_or_else(|| words::WHAT_IT_IS_PLACED_BY_IS.into()),
        )),
    }
}

/// Builds a datum: its references found where they are now and the table
/// placing it, or why it cannot be (each loss said, the first in its card).
pub fn build(datum: &Datum, reads: &Reads<'_>) -> Result<Built, BuildError> {
    if let Some(frame) = datum.fixed {
        return Ok(Built::Datum(Arc::new(Placed {
            kind: datum.kind(),
            frame,
            refs: vec![],
        })));
    }
    let (inputs, refs) = inputs(datum, reads);
    let mut ready = vec![];
    let mut lost = vec![];
    for (k, i) in inputs.into_iter().enumerate() {
        match i {
            Ok(i) => ready.push(i),
            Err(why) => lost.push((k, why)),
        }
    }
    if let Some((_, first)) = lost.first() {
        let lines: Vec<String> = lost
            .iter()
            .map(|(k, why)| match why {
                Lost::Gone(w) | Lost::Failed(w) => words::reference_k_w(k + 1, w.clone()).english(),
            })
            .collect();
        let e = match first {
            Lost::Gone(_) => BuildError::new(
                words::MISSING_GEOMETRY,
                words::SOMETHING_IT_WAS_GIVEN_IS_GONE,
            ),
            Lost::Failed(_) => {
                BuildError::new(words::SOMETHING_IT_USES_FAILED, words::A_PLANE_AN_AXIS_OR_A)
            }
        };
        return Err(e.detail(lines.join("\n")));
    }
    // in the app's words, the attacher's own behind them
    let mut frame = attach::place(datum.method, &ready, datum.value);
    if datum.method == Method::Plane(PlaneMethod::ParallelThrough)
        && datum.axes == Some(ParallelAxes::Along)
    {
        frame = frame.and_then(|f| attach::along_its_plane(f, &ready));
    }
    let frame = frame.map_err(|why| {
        BuildError::new(
            words::THE_GEOMETRY_WOULD_NOT_BUILD,
            words::IT_COULD_NOT_BE_BUILT,
        )
        .detail(why.english())
    })?;
    Ok(Built::Datum(Arc::new(Placed {
        kind: datum.kind(),
        frame,
        refs,
    })))
}
