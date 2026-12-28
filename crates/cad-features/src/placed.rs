//! A sketch that reads the model: one on a body's flat face, placed as
//! FreeCAD's attacher places it (FlatFace) and found again at every
//! build through cad-topo's references, so it follows its face through
//! the edits before it; and one with external geometry, kept as one link
//! table (what each link takes of the model, how, and how many externals
//! it gave), each link found again at every build and brought in as
//! FreeCAD's Sketcher brings the model in (projected onto the plane, or
//! where it crosses it). The sketch is then solved again where the model
//! moved, so what is held to the model follows it.
//!
//! What a sketch loses it says, and never guesses: a face gone leaves the
//! sketch where it was when it was last placed or edited (its last good
//! placement, kept in its data), a link gone keeps the geometry it last
//! gave, and the sketch's card says which (FreeCAD keeps an attachment's
//! old placement silently, Attacher.cpp:1465-1467).

use crate::Built;
use crate::bodies::Bodies;
use crate::sketch::{Plane, Sketch, sketch_curve, sketch_wires};
use crate::target::Target;
use cad_model::{BuildError, ObjectId};
use cad_occt::Kind;
use cad_occt::sketch::{self as occt, Geom2, SketchFrame};
use cad_protocol::sketch::{ExternalMode, GeoId, Geometry, GeometryItem, SpaceShape};
use cad_words::features::placed as words;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// The face a sketch is on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OnFace {
    /// The face, by its reference.
    pub face: Target,
    /// The feature whose result holds the face's body as the sketch reads
    /// it: the last before the sketch to change that body (kept so by the
    /// engine's `rechain`); none when nothing before the sketch makes it.
    pub base: Option<ObjectId>,
}

/// What a link takes of the model. A sketch holds a few: an element's
/// reference is kept by value, as a feature's is.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case")]
pub enum LinkSource {
    /// A body's vertex, edge or face, by its reference, read on the
    /// bodies feature `base` leaves (as [`OnFace::base`]).
    Element {
        target: Target,
        base: Option<ObjectId>,
    },
    /// Another sketch's curve, construction too, by its lasting tag: it
    /// follows the curve as that sketch renumbers its geometry.
    Curve { sketch: ObjectId, tag: u64 },
    /// Another sketch's point: a curve's start (0) or end (1), a point
    /// itself (0).
    Point { sketch: ObjectId, tag: u64, at: u8 },
    /// One of the part's own planes, axes or its origin: a
    /// plane by the line where it crosses the sketch, an axis and the
    /// origin as they project into it (`cad_sketch::datum`).
    Standard { which: crate::datum::Standard },
    /// A reference plane, axis or point made in the part, followed where
    /// it goes, as [`LinkSource::Standard`] reads one of the part's own.
    Datum { datum: ObjectId },
}

/// One link of a sketch's external geometry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelLink {
    pub source: LinkSource,
    /// Projected (Project Geometry) or where it crosses the plane
    /// (Intersection Curve, Pierce).
    #[serde(default)]
    pub mode: ExternalMode,
    /// How many externals it gave when it was made: its share of the
    /// sketch's externals, in order. A link that gives another number now
    /// is not followed (its externals' ids would move under the relations
    /// that hold to them): it is missing until it gives as many again.
    pub outputs: u32,
}

impl LinkSource {
    /// Whether it takes the same element as `other`.
    pub fn same(&self, other: &LinkSource) -> bool {
        match (self, other) {
            (LinkSource::Element { target: a, .. }, LinkSource::Element { target: b, .. }) => {
                a.body == b.body && a.reference.id == b.reference.id && a.kind() == b.kind()
            }
            (
                LinkSource::Curve {
                    sketch: s1,
                    tag: t1,
                },
                LinkSource::Curve {
                    sketch: s2,
                    tag: t2,
                },
            ) => s1 == s2 && t1 == t2,
            (
                LinkSource::Point {
                    sketch: s1,
                    tag: t1,
                    at: a1,
                },
                LinkSource::Point {
                    sketch: s2,
                    tag: t2,
                    at: a2,
                },
            ) => s1 == s2 && t1 == t2 && a1 == a2,
            (LinkSource::Standard { which: a }, LinkSource::Standard { which: b }) => a == b,
            (LinkSource::Datum { datum: a }, LinkSource::Datum { datum: b }) => a == b,
            _ => false,
        }
    }

    /// The plane, axis or point it links, where it is now: one of the
    /// part's own where it always is, a made one as it last built; `None`
    /// for any other source, and for a datum that did not build.
    pub fn datum(
        &self,
        read: &dyn Fn(ObjectId) -> Option<Arc<Built>>,
    ) -> Option<Option<cad_sketch::datum::Datum>> {
        use crate::datum::DatumKind;
        use cad_sketch::datum::Datum;
        let (kind, frame, standard) = match self {
            LinkSource::Standard { which } => (which.kind(), which.frame(), true),
            LinkSource::Datum { datum } => {
                let built = read(*datum);
                let Some(p) = built.as_deref().and_then(Built::datum) else {
                    return Some(None);
                };
                (p.kind, p.frame, false)
            }
            _ => return None,
        };
        Some(Some(match kind {
            DatumKind::Plane => Datum::Plane {
                origin: frame.origin,
                normal: frame.z,
            },
            // one of the part's own axes runs along its frame's x
            // (`datum::standard_input`), a made one along its z
            // (`Placed::direction`)
            DatumKind::Axis => Datum::Axis {
                origin: frame.origin,
                direction: if standard { frame.x } else { frame.z },
            },
            DatumKind::Point => Datum::Point { at: frame.origin },
        }))
    }
}

impl ModelLink {
    /// The objects it reads.
    pub fn reads(&self) -> Option<ObjectId> {
        match &self.source {
            LinkSource::Element { base, .. } => *base,
            LinkSource::Curve { sketch, .. } | LinkSource::Point { sketch, .. } => Some(*sketch),
            LinkSource::Datum { datum } => Some(*datum),
            LinkSource::Standard { .. } => None,
        }
    }
}

impl Sketch {
    /// The objects it is built from: its face's body as the feature before
    /// it left it, and what each link reads; each once, in order.
    pub fn model_links(&self) -> Vec<ObjectId> {
        let mut out: Vec<ObjectId> = vec![];
        let on = self.on.as_ref().and_then(|o| o.base);
        for id in on
            .into_iter()
            .chain(self.on_plane)
            .chain(self.links.iter().filter_map(ModelLink::reads))
        {
            if !out.contains(&id) {
                out.push(id);
            }
        }
        out
    }

    /// Points its links to `old` at `new` (none: the link has nothing to
    /// read, and is missing); whether any changed. Another sketch deleted
    /// keeps its id: what linked it is missing.
    pub fn relink_model(&mut self, old: ObjectId, new: Option<ObjectId>) -> bool {
        let mut changed = false;
        let mut swap = |base: &mut Option<ObjectId>| {
            if *base == Some(old) {
                *base = new;
                changed = true;
            }
        };
        if let Some(on) = &mut self.on {
            swap(&mut on.base);
        }
        for l in &mut self.links {
            if let LinkSource::Element { base, .. } = &mut l.source {
                swap(base);
            }
        }
        changed
    }
}

/// What a sketch that reads the model was built with: kept with its
/// result (and in `.vola`, so a part opens as it was), and read by its
/// next build for its last good placement and geometry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placed {
    /// The plane it was built on: its face's, found again; the last good
    /// where the face is lost.
    pub plane: Plane,
    /// Its state with the model's geometry where the model is now, solved
    /// again where that moved.
    pub state: cad_protocol::sketch::SketchState,
    /// Per link, in order: whether it is missing (its element gone, no
    /// longer crossing the plane, or giving another number of externals).
    pub missing: Vec<bool>,
    /// The face it is on is gone: it stayed where it was.
    pub face_lost: bool,
    /// What its card says of what it lost.
    #[serde(with = "problem_serde", default)]
    pub problem: Option<BuildError>,
    /// What each link gave in this build (its last good where it was
    /// missing), by its source: what a link missing at a later build keeps.
    #[serde(default)]
    pub given: Vec<(LinkSource, Vec<Geometry>)>,
    /// What each link was read on, beside `given`: this run's alone.
    #[serde(skip)]
    pub reads: Reads,
}

/// What each link of a sketch was read on: how, and the result its element
/// is of. A build after it that finds the same takes what the link gave
/// then: an edit of a sketch holding a whole model projected every edge of it
/// again, most of its time.
#[derive(Clone, Debug, Default)]
pub struct Reads(Vec<Option<(ExternalMode, std::sync::Weak<Built>)>>);

/// Where a result came from, never what it is.
impl PartialEq for Reads {
    fn eq(&self, _: &Reads) -> bool {
        true
    }
}

impl Placed {
    /// What `link` gave this build, if it reads the same now: its element, on
    /// `base`, the same result, seen on the same `plane`. `i`: its place in
    /// `given`.
    fn again(
        &self,
        i: usize,
        link: &ModelLink,
        base: &Arc<Built>,
        plane: &Plane,
    ) -> Option<&[Geometry]> {
        let (source, geos) = self.given.get(i)?;
        let (mode, was) = self.reads.0.get(i)?.as_ref()?;
        (*mode == link.mode
            && std::ptr::eq(was.as_ptr(), Arc::as_ptr(base))
            && self.plane == *plane
            && self.missing.get(i) == Some(&false)
            && *source == link.source)
            .then_some(geos)
    }
}

/// A problem in a file: its words, in English, the same in any language.
mod problem_serde {
    use cad_model::BuildError;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use cad_words::Text;

    /// Its sentences in English, which every build reads, and beside them by
    /// their ids where they have them, which a build with the catalogue
    /// reads instead.
    #[derive(Serialize, Deserialize)]
    struct Words {
        summary: String,
        message: String,
        #[serde(default)]
        detail: String,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "cad_words::wire::option"
        )]
        summary_id: Option<Text>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            with = "cad_words::wire::option"
        )]
        message_id: Option<Text>,
    }

    pub fn serialize<S: Serializer>(p: &Option<BuildError>, s: S) -> Result<S::Ok, S::Error> {
        let with_id = |t: &Text| t.id().is_some().then(|| t.clone());
        p.as_ref()
            .map(|e| Words {
                summary: e.summary.english(),
                message: e.message.english(),
                detail: e.detail.clone(),
                summary_id: with_id(&e.summary),
                message_id: with_id(&e.message),
            })
            .serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<BuildError>, D::Error> {
        Ok(Option::<Words>::deserialize(d)?.map(|w| {
            let summary = w.summary_id.unwrap_or_else(|| Text::verbatim(w.summary));
            let message = w.message_id.unwrap_or_else(|| Text::verbatim(w.message));
            BuildError::new(summary, message).detail(w.detail)
        }))
    }
}

/// A frame as a sketch's plane.
pub fn plane_of(f: &SketchFrame) -> Plane {
    Plane {
        origin: f.origin,
        x_axis: f.x,
        y_axis: f.y,
        normal: f.normal,
    }
}

/// A sketch's plane as the bridge's frame.
pub fn frame_of(p: &Plane) -> SketchFrame {
    SketchFrame {
        origin: p.origin,
        x: p.x_axis,
        y: p.y_axis,
        normal: p.normal,
    }
}

/// Where a sketch on face `index` of a body goes (FreeCAD's FlatFace, by
/// the body's own placement: the world's, but for a body moved or copied
/// as a whole, `datum::body_placement`).
pub fn face_frame(shape: &cad_topo::NamedShape, index: u32) -> Result<Plane, cad_words::Text> {
    let placed = cad_occt::attach::shape_placement(&shape.shape).unwrap_or(occt::WORLD);
    occt::flat_face_frame(&shape.shape, index, placed)
        .map(|f| plane_of(&f))
        .map_err(|e| {
            if e.to_string().contains("not flat") {
                cad_words::Text::from(words::THAT_FACE_IS_NOT_FLAT_PICK)
            } else {
                words::that_face_cannot_take_a_sketch(e.text())
            }
        })
}

fn same_plane(a: &Plane, b: &Plane) -> bool {
    let near = |p: [f64; 3], q: [f64; 3], tol: f64| (0..3).all(|k| (p[k] - q[k]).abs() <= tol);
    near(a.origin, b.origin, 1e-9)
        && near(a.x_axis, b.x_axis, 1e-12)
        && near(a.y_axis, b.y_axis, 1e-12)
        && near(a.normal, b.normal, 1e-12)
}

/// The plane a sketch on face `on` has on `bodies` (its base's result), or
/// why it has none: a face split by an edit before it gives its pieces'
/// plane, which they share; one gone, turned into another kind of face or
/// that could be more than one face is said.
pub fn face_plane(on: &OnFace, bodies: &Bodies) -> Result<Plane, cad_words::Text> {
    let (pick, found) = on
        .face
        .pick(bodies, "face", 0, words::THE_FACE_IT_IS_ON, true);
    let Some((body, pieces)) = found else {
        return Err(pick
            .problem
            .unwrap_or_else(|| words::THE_FACE_IT_IS_ON_IS.into()));
    };
    let mut plane: Option<Plane> = None;
    for i in pieces {
        let p = face_frame(&body.shape, i)?;
        match &plane {
            None => plane = Some(p),
            Some(q) if same_plane(q, &p) => {}
            Some(_) => {
                return Err(words::THE_FACE_IT_IS_ON_WAS.into());
            }
        }
    }
    plane.ok_or_else(|| words::THE_FACE_IT_IS_ON_IS.into())
}

/// Why a link gives nothing now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Loss {
    /// What it links is gone from the model.
    Gone,
    /// It is there and no longer crosses the plane (an intersection).
    NotCrossing,
    /// It is there and projects into the sketch as another kind of curve
    /// than it did: an edge now seen end-on (a line become a point), a
    /// circle edge-on or aslant. What held a copy to it holds nothing of
    /// what it gives now (FreeCAD keeps the copy
    /// where it was and the sketch fails).
    Turned,
}

/// The bridge's geometry as the protocol's: an arc counter-clockwise from
/// its start to its end, the ends swapped where its axis faces away from
/// the sketch's normal; an elliptical arc by its own parameters, turned
/// the same way.
pub fn geometry_of(g: &Geom2) -> Option<Geometry> {
    let tau = std::f64::consts::TAU;
    let xy = |p: [f64; 3]| [p[0], p[1]];
    Some(match g.kind {
        0 => Geometry::Point { at: xy(g.start) },
        1 => Geometry::Line {
            start: xy(g.start),
            end: xy(g.end),
        },
        2 => Geometry::Circle {
            center: xy(g.centre),
            radius: g.r1,
        },
        3 => {
            let c = g.centre;
            let mut a0 = (g.start[1] - c[1]).atan2(g.start[0] - c[0]);
            let mut a1 = (g.end[1] - c[1]).atan2(g.end[0] - c[0]);
            if g.axis[2] < 0.0 {
                std::mem::swap(&mut a0, &mut a1);
            }
            while a1 <= a0 {
                a1 += tau;
            }
            Geometry::Arc {
                center: xy(c),
                radius: g.r1,
                start_angle: a0,
                end_angle: a1,
            }
        }
        4 => Geometry::Ellipse {
            center: xy(g.centre),
            major_radius: g.r1,
            minor_radius: g.r2,
            angle: g.x_dir[1].atan2(g.x_dir[0]),
        },
        5 => {
            let (mut t0, mut t1) = (g.first, g.last);
            if g.axis[2] < 0.0 {
                (t0, t1) = (-t1, -t0);
            }
            while t1 <= t0 {
                t1 += tau;
            }
            Geometry::EllipticalArc {
                center: xy(g.centre),
                major_radius: g.r1,
                minor_radius: g.r2,
                angle: g.x_dir[1].atan2(g.x_dir[0]),
                start_angle: t0,
                end_angle: t1,
            }
        }
        6 => Geometry::BSpline {
            poles: g.poles.chunks_exact(3).map(|p| [p[0], p[1]]).collect(),
            weights: g.weights.clone(),
            knots: g.knots.clone(),
            multiplicities: g.multiplicities.iter().map(|m| *m as u32).collect(),
            degree: g.degree as u32,
            periodic: g.periodic,
        },
        _ => return None,
    })
}

/// A sketch's own point in the model: a curve's start (0) or end (1), a
/// point itself; none for what has no such point (a circle).
pub fn sketch_point(s: &Sketch, tag: u64, at: u8) -> Option<[f64; 3]> {
    let i = s.tags.iter().position(|t| *t == tag)?;
    if let Some(space) = s.state.space.as_deref() {
        let shape = space.geometry.get(i)?;
        // a whole circle's start and end are its seam, its edge's vertex
        if let SpaceShape::WholeCircle { start, .. } = shape {
            return Some(*start);
        }
        let points = shape.points();
        return if at == 0 {
            points.first()
        } else {
            points.last()
        }
        .copied();
    }
    let p = match (&s.state.geometry.get(i)?.geometry, at) {
        (Geometry::Point { at }, _) => *at,
        (Geometry::Line { start, .. }, 0) => *start,
        (Geometry::Line { end, .. }, _) => *end,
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
            let (u, v) = ((*major_radius) * t.cos(), (*minor_radius) * t.sin());
            let (c, s) = (angle.cos(), angle.sin());
            [center[0] + u * c - v * s, center[1] + u * s + v * c]
        }
        (Geometry::BSpline { poles, .. }, k) => {
            if k == 0 {
                *poles.first()?
            } else {
                *poles.last()?
            }
        }
        _ => return None,
    };
    Some(s.plane.place(p))
}

/// What the model brings into a sketch on `plane` through `link`: its
/// geometry in the sketch's coordinates, or why it brings nothing now.
/// `read` gives a linked object's result, `sketch` another sketch as
/// built.
pub fn link_geometry(
    link: &ModelLink,
    plane: &Plane,
    read: &dyn Fn(ObjectId) -> Option<Arc<Built>>,
    sketch: &dyn Fn(ObjectId) -> Option<Sketch>,
) -> Result<Vec<Geometry>, Loss> {
    let frame = frame_of(plane);
    let modes: &[bool] = match link.mode {
        ExternalMode::Projection => &[false],
        ExternalMode::Intersection => &[true],
        ExternalMode::Both => &[false, true],
    };
    // a plane, an axis or a point: worked out as the app sees it, never
    // through OCCT
    if let Some(datum) = link.source.datum(read) {
        let datum = datum.ok_or(Loss::Gone)?;
        let to = cad_sketch::datum::Frame {
            origin: plane.origin,
            x: plane.x_axis,
            y: plane.y_axis,
            normal: plane.normal,
        };
        let mut out = vec![];
        for &crossing in modes {
            let g = if crossing {
                cad_sketch::datum::crossing(datum, &to).map_err(|_| Loss::NotCrossing)?
            } else {
                cad_sketch::datum::seen(datum, &to).map_err(|_| Loss::Gone)?
            };
            out.push(g);
        }
        return Ok(out);
    }
    let mut out = vec![];
    for &crossing in modes {
        let geos = match &link.source {
            LinkSource::Element { target, base } => {
                let built = base.and_then(read).ok_or(Loss::Gone)?;
                let bodies = built.bodies().ok_or(Loss::Gone)?;
                let (_, found) = target.pick(bodies, "link", 0, words::IT, false);
                let (body, at) = found.ok_or(Loss::Gone)?;
                let [index] = at[..] else {
                    return Err(Loss::Gone);
                };
                occt::external_geometry(&body.shape.shape, target.kind(), index, &frame, crossing)
            }
            LinkSource::Curve { sketch: of, tag } => {
                let s = sketch(*of).ok_or(Loss::Gone)?;
                let i = s.tags.iter().position(|t| t == tag).ok_or(Loss::Gone)?;
                // absorbed into a corner, it has no edge for now
                if s.state.geometry.get(i).is_some_and(|g| g.geometry.is_dot()) {
                    return Err(Loss::Gone);
                }
                match sketch_curve(&s, i) {
                    Some((curve, _, _)) => {
                        let h = curve.to_occt().map_err(|_| Loss::Gone)?;
                        let (f, l, _, _) = h.range().map_err(|_| Loss::Gone)?;
                        let edge = h.edge(f, l).map_err(|_| Loss::Gone)?;
                        occt::external_geometry(&edge, Kind::Edge, 1, &frame, crossing)
                    }
                    None => {
                        // a point of the sketch, taken whole
                        let p = sketch_point(&s, *tag, 0).ok_or(Loss::Gone)?;
                        let v = occt::vertex(p).map_err(|_| Loss::Gone)?;
                        occt::external_geometry(&v, Kind::Vertex, 1, &frame, false)
                    }
                }
            }
            LinkSource::Point {
                sketch: of,
                tag,
                at,
            } => {
                let s = sketch(*of).ok_or(Loss::Gone)?;
                let p = sketch_point(&s, *tag, *at).ok_or(Loss::Gone)?;
                let v = occt::vertex(p).map_err(|_| Loss::Gone)?;
                occt::external_geometry(&v, Kind::Vertex, 1, &frame, false)
            }
            // read above
            LinkSource::Standard { .. } | LinkSource::Datum { .. } => return Err(Loss::Gone),
        };
        let geos = geos.map_err(|_| {
            if crossing {
                Loss::NotCrossing
            } else {
                Loss::Gone
            }
        })?;
        if crossing && geos.is_empty() {
            return Err(Loss::NotCrossing);
        }
        out.extend(geos.iter().filter_map(geometry_of));
    }
    Ok(out)
}

/// A curve as a 3D sketch holds it, from the edge it is.
fn shape_of_edge(shape: &cad_occt::Shape, edge: u32) -> Option<SpaceShape> {
    let n = cad_occt::fills::edge_nurbs(shape, edge).ok()?;
    if n.degree == 1 && n.poles.len() == 2 {
        return Some(SpaceShape::Line {
            start: n.poles[0],
            end: n.poles[1],
        });
    }
    Some(SpaceShape::BSpline {
        poles: n.poles,
        weights: n.weights,
        knots: n.knots,
        multiplicities: n.multiplicities,
        degree: n.degree,
    })
}

/// An edge of `shape` as a 3D sketch holds a curve, for what snaps to it.
pub fn space_of_edge(shape: &cad_occt::Shape, edge: u32) -> Option<SpaceShape> {
    shape_of_edge(shape, edge)
}

/// A curve of a sketch as a 3D sketch holds one.
pub fn space_of_curve(s: &Sketch, i: usize) -> Option<SpaceShape> {
    if let Some(space) = s.state.space.as_deref() {
        return space.geometry.get(i).cloned();
    }
    let (curve, _, _) = sketch_curve(s, i)?;
    let h = curve.to_occt().ok()?;
    let (f, l, _, _) = h.range().ok()?;
    shape_of_edge(&h.edge(f, l).ok()?, 1)
}

/// What the model brings into a 3D sketch through `link`, where it is: a vertex
/// a point, an edge its curve, a face itself, read when the sketch is solved.
/// Nothing is projected, as there is no plane to project on.
pub fn link_space(
    link: &ModelLink,
    read: &dyn Fn(ObjectId) -> Option<Arc<Built>>,
    sketch: &dyn Fn(ObjectId) -> Option<Sketch>,
) -> Result<Vec<SpaceShape>, Loss> {
    match &link.source {
        LinkSource::Element { target, base } => {
            let built = base.and_then(read).ok_or(Loss::Gone)?;
            let bodies = built.bodies().ok_or(Loss::Gone)?;
            let (_, found) = target.pick(bodies, "link", 0, words::IT, false);
            let (body, at) = found.ok_or(Loss::Gone)?;
            let [index] = at[..] else {
                return Err(Loss::Gone);
            };
            Ok(vec![match target.kind() {
                Kind::Face => SpaceShape::Face,
                Kind::Vertex => SpaceShape::Point {
                    at: *body
                        .shape
                        .topology
                        .vertices
                        .get(index as usize - 1)
                        .ok_or(Loss::Gone)?,
                },
                Kind::Edge => shape_of_edge(&body.shape.shape, index).ok_or(Loss::Gone)?,
            }])
        }
        LinkSource::Curve { sketch: of, tag } => {
            let s = sketch(*of).ok_or(Loss::Gone)?;
            let i = s.tags.iter().position(|t| t == tag).ok_or(Loss::Gone)?;
            match space_of_curve(&s, i) {
                Some(shape) => Ok(vec![shape]),
                None => Ok(vec![SpaceShape::Point {
                    at: sketch_point(&s, *tag, 0).ok_or(Loss::Gone)?,
                }]),
            }
        }
        LinkSource::Point {
            sketch: of,
            tag,
            at,
        } => {
            let s = sketch(*of).ok_or(Loss::Gone)?;
            Ok(vec![SpaceShape::Point {
                at: sketch_point(&s, *tag, *at).ok_or(Loss::Gone)?,
            }])
        }
        // an axis and a point where they are; a plane is no curve to draw
        // to
        LinkSource::Standard { .. } | LinkSource::Datum { .. } => {
            use cad_sketch::datum::{Datum, HALF_LENGTH};
            match link.source.datum(read).flatten().ok_or(Loss::Gone)? {
                Datum::Point { at } => Ok(vec![SpaceShape::Point { at }]),
                Datum::Axis { origin, direction } => {
                    let n =
                        (direction[0].powi(2) + direction[1].powi(2) + direction[2].powi(2)).sqrt();
                    let along = |s: f64| {
                        [
                            origin[0] + direction[0] / n * s,
                            origin[1] + direction[1] / n * s,
                            origin[2] + direction[2] / n * s,
                        ]
                    };
                    Ok(vec![SpaceShape::Line {
                        start: along(-HALF_LENGTH),
                        end: along(HALF_LENGTH),
                    }])
                }
                Datum::Plane { .. } => Err(Loss::Gone),
            }
        }
    }
}

/// The faces a 3D sketch's relations hold to, as the model has them now, for its
/// solve: each external's face, none where it is no face or is gone.
pub struct SpaceFaces(Vec<Option<cad_occt::Shape>>);

impl SpaceFaces {
    pub fn of(s: &Sketch, read: &dyn Fn(ObjectId) -> Option<Arc<Built>>) -> SpaceFaces {
        let mut out = vec![];
        for link in &s.links {
            let face = match &link.source {
                LinkSource::Element { target, base } if target.kind() == Kind::Face => {
                    base.and_then(read).and_then(|built| {
                        let bodies = built.bodies()?;
                        let (_, found) = target.pick(bodies, "link", 0, words::IT, false);
                        let (body, at) = found?;
                        let [index] = at[..] else {
                            return None;
                        };
                        body.shape.shape.sub_shape(Kind::Face, index).ok()
                    })
                }
                _ => None,
            };
            out.push(face);
            for _ in 1..link.outputs {
                out.push(None);
            }
        }
        SpaceFaces(out)
    }
}

impl cad_gcs::Faces for SpaceFaces {
    fn near(&self, external: usize, p: [f64; 3]) -> Option<cad_gcs::Near> {
        let face = self.0.get(external)?.as_ref()?;
        let (point, normal, form) = cad_occt::fills::face_near(face, p).ok()?;
        Some(cad_gcs::Near {
            point,
            normal,
            form,
        })
    }
}

/// A 3D sketch's build: what it links read again where it is now, and the sketch
/// solved again if any of that moved or it holds to a face, as a face can move
/// without its shape here saying so.
fn build_space(
    id: u64,
    s: &Sketch,
    read: &dyn Fn(ObjectId) -> Option<Arc<Built>>,
    sketch: &dyn Fn(ObjectId) -> Option<Sketch>,
) -> Result<Built, BuildError> {
    let old = s.state.space.as_deref().cloned().unwrap_or_default();
    let mut shapes: Vec<SpaceShape> = vec![];
    let mut missing = vec![];
    let mut losses = vec![];
    let mut given = vec![];
    let mut at = 0usize;
    for link in &s.links {
        let n = link.outputs as usize;
        let good: Vec<SpaceShape> = (at..at + n)
            .map(|k| {
                old.external
                    .get(k)
                    .cloned()
                    .unwrap_or(SpaceShape::Point { at: [0.0; 3] })
            })
            .collect();
        let now = match link_space(link, read, sketch) {
            Ok(g) if g.len() == n => {
                missing.push(false);
                g
            }
            other => {
                losses.push(other.err().unwrap_or(Loss::Gone));
                missing.push(true);
                good
            }
        };
        given.push((
            link.source.clone(),
            now.iter().map(SpaceShape::top).collect::<Vec<_>>(),
        ));
        shapes.extend(now);
        at += n;
    }
    let reads_face = shapes.iter().any(|g| matches!(g, SpaceShape::Face));
    let moved = shapes != old.external;
    let mut state = s.state.clone();
    state.external = shapes
        .iter()
        .enumerate()
        .map(|(k, g)| GeometryItem {
            id: GeoId(-3 - k as i32),
            geometry: g.top(),
            construction: true,
        })
        .collect();
    if let Some(space) = state.space.as_deref_mut() {
        space.external = shapes;
    }
    if moved || reads_face {
        let now = Sketch {
            state: state.clone(),
            ..s.clone()
        };
        cad_gcs::solve_space(&mut state, &SpaceFaces::of(&now, read));
    }
    let now = Sketch { state, ..s.clone() };
    let wires = sketch_wires(id, &now)?;
    Ok(Built::Sketch {
        wires,
        placed: Some(Arc::new(Placed {
            plane: s.plane,
            problem: problem(None, false, &losses),
            face_lost: false,
            missing,
            state: now.state,
            given,
            reads: Reads::default(),
        })),
    })
}

/// What a sketch that links the model, or is on a face, is now: its plane
/// and state as `placed` has them, else as it is.
pub fn as_built(s: &Sketch, built: Option<&Built>) -> Sketch {
    match built.and_then(Built::placed) {
        Some(p) => Sketch {
            plane: p.plane,
            state: p.state.clone(),
            ..s.clone()
        },
        None => s.clone(),
    }
}

/// The card's words for what a sketch lost; `plane`: what it is on is a reference plane, not a face.
fn problem(face: Option<&cad_words::Text>, plane: bool, losses: &[Loss]) -> Option<BuildError> {
    let n = losses.len();
    let mut lines = vec![];
    let links = (n > 0).then(|| {
        let gone = losses.iter().filter(|l| **l == Loss::Gone).count();
        let turned = losses.iter().filter(|l| **l == Loss::Turned).count();
        // how they were lost, the sentence chosen by it and by how many
        let how = if turned == n {
            "turned"
        } else if turned > 0 {
            "mixed"
        } else if gone == 0 {
            "cross"
        } else if gone == n {
            "gone"
        } else {
            "some"
        };
        words::links_lost(how, n)
    });
    let message = match (face, &links) {
        (Some(why), _) if plane => {
            lines.push(why.english());
            cad_words::Text::from(words::THE_PLANE_THIS_SKETCH_IS_ON)
        }
        (Some(why), _) => {
            lines.push(why.english());
            cad_words::Text::from(words::THE_FACE_THIS_SKETCH_IS_ON)
        }
        (None, Some(l)) => l.clone(),
        (None, None) => return None,
    };
    if let (Some(_), Some(l)) = (face, &links) {
        lines.push(l.english());
    }
    Some(BuildError::new(words::MISSING_GEOMETRY, message).detail(lines.join("\n")))
}

/// Builds a sketch that reads the model (`s.reads_model()`): its plane
/// found on its face, its links followed, its state solved again where
/// what it holds to moved, its wires on its plane. What it loses keeps its
/// last good: the plane and the geometry its build before (`last`) had,
/// else (after a reopen with nothing built yet, a recovery) those of its
/// last edit, which its data keeps.
pub fn build(
    id: u64,
    s: &Sketch,
    read: &dyn Fn(ObjectId) -> Option<Arc<Built>>,
    sketch: &dyn Fn(ObjectId) -> Option<Sketch>,
    last: Option<&Placed>,
) -> Result<Built, BuildError> {
    if s.state.space.is_some() {
        return build_space(id, s, read, sketch);
    }
    let mut face_why = None;
    let plane = match &s.on {
        // on a reference plane: its frame where it is now
        None if s.on_plane.is_some() => {
            let datum = s.on_plane.and_then(read);
            match datum.as_deref().and_then(Built::datum) {
                Some(p) if p.kind == crate::datum::DatumKind::Plane => p.frame.plane(),
                _ => {
                    face_why = Some(cad_words::Text::from(words::THE_PLANE_IT_IS_ON_DID));
                    last.map_or(s.plane, |l| l.plane)
                }
            }
        }
        None => s.plane,
        Some(on) => {
            let bodies = on.base.and_then(read);
            let found = match bodies.as_ref().and_then(|b| b.bodies()) {
                Some(bodies) => face_plane(on, bodies),
                None => Err(words::THE_BODY_IT_IS_ON_IS.into()),
            };
            match found {
                Ok(p) => p,
                Err(why) => {
                    face_why = Some(why);
                    last.map_or(s.plane, |l| l.plane)
                }
            }
        }
    };
    let mut external: Vec<GeometryItem> = vec![];
    let mut missing = vec![];
    let mut losses = vec![];
    let mut given = vec![];
    let mut reads = vec![];
    let mut at = 0usize;
    // the links the build before had are in the same order, less those gone
    // since: each is looked for from the one after the last found
    let mut next = 0usize;
    for link in &s.links {
        let n = link.outputs as usize;
        let was = last.and_then(|l| {
            let is = |(source, g): &(LinkSource, Vec<Geometry>)| {
                source.same(&link.source) && g.len() == n
            };
            let (before, after) = l.given.split_at(next.min(l.given.len()));
            let i = after
                .iter()
                .position(is)
                .map(|k| before.len() + k)
                .or_else(|| before.iter().position(is))?;
            next = i + 1;
            Some((l, i))
        });
        let base = match &link.source {
            LinkSource::Element { base, .. } => base.and_then(read),
            _ => None,
        };
        reads.push(base.as_ref().map(|b| (link.mode, Arc::downgrade(b))));
        if let (Some((l, i)), Some(base)) = (was, &base)
            && let Some(geos) = l.again(i, link, base, &plane)
        {
            missing.push(false);
            external.extend(geos.iter().map(|geometry| GeometryItem {
                id: GeoId(0),
                geometry: geometry.clone(),
                construction: true,
            }));
            given.push((link.source.clone(), geos.to_vec()));
            at += n;
            continue;
        }
        // its last good: what it gave the build before, else at the
        // sketch's last edit
        let good = || -> Vec<Geometry> {
            was.map(|(l, i)| l.given[i].1.clone()).unwrap_or_else(|| {
                (at..at + n)
                    .map(|k| {
                        s.state
                            .external
                            .get(k)
                            .map(|g| g.geometry.clone())
                            .unwrap_or(Geometry::Point { at: [0.0, 0.0] })
                    })
                    .collect()
            })
        };
        let kinds = |g: &[Geometry]| g.iter().map(std::mem::discriminant).collect::<Vec<_>>();
        let geos = match link_geometry(link, &plane, read, sketch) {
            // the same count of the same kinds: followed
            Ok(geos) if geos.len() == n && kinds(&geos) == kinds(&good()) => {
                missing.push(false);
                geos
            }
            other => {
                losses.push(match other {
                    Err(loss) => loss,
                    Ok(geos) if geos.len() == n => Loss::Turned,
                    Ok(_) => Loss::Gone,
                });
                missing.push(true);
                good()
            }
        };
        external.extend(geos.iter().map(|geometry| GeometryItem {
            id: GeoId(0),
            geometry: geometry.clone(),
            construction: true,
        }));
        given.push((link.source.clone(), geos));
        at += n;
    }
    for (k, g) in external.iter_mut().enumerate() {
        g.id = GeoId(-3 - k as i32);
    }
    let mut state = s.state.clone();
    let moved = external.len() != state.external.len()
        || external
            .iter()
            .zip(&state.external)
            .any(|(a, b)| a.geometry != b.geometry);
    state.external = external;
    if moved {
        cad_gcs::solve_with(&mut cad_gcs::Solver::new(), &mut state, Some(&s.tags));
    }
    let now = Sketch {
        plane,
        state,
        ..s.clone()
    };
    let wires = sketch_wires(id, &now)?;
    Ok(Built::Sketch {
        wires,
        placed: Some(Arc::new(Placed {
            plane,
            problem: problem(face_why.as_ref(), s.on_plane.is_some(), &losses),
            face_lost: face_why.is_some(),
            missing,
            state: now.state,
            given,
            reads: Reads(reads),
        })),
    })
}
