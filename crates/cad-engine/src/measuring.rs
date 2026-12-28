//! The part measured and placed, building nothing and changing nothing (no
//! step, no rebuild): where references are as a tool takes them
//! (`shape.locate`, Move/Copy's preview goes by the lines its build will),
//! the shortest distance between two picked elements and its ends
//! (`shape.distance`: Measure), and each body weighed
//! (`part.mass_properties`: Mass Properties, the properties pane, Flow).
//! Each ported (`axes.locate` over `line_of` and
//! `point_of`, `evaluate.distance` over FreeCAD's `distToShape`,
//! `evaluate.mass_properties`), its answers and its words the same.

use crate::doc::{Doc, ORIGIN, PART, PLANES};
use crate::part::{PartBodies, Upto};
use crate::{Answer, Engine, plain, refuse};
use cad_core::assembly::{InnerComponent, Placement};
use cad_core::document::OriginPlane;
use cad_core::ids::{DocId, ElementKind, ElementName, ObjectName};
use cad_core::mass::{Empty, MassOverride, Printed};
use cad_features::{Body, DatumKind, Feature, Sketch, resolve};
use cad_model::ObjectId;
use cad_occt::Kind;
use cad_protocol::RpcError;
use cad_protocol::envelope::ErrorCode;
use cad_protocol::evaluate as pe;
use cad_protocol::methods::feature::ElementRef;
use cad_protocol::methods::shape as psh;
use cad_protocol::sketch::{Geometry, PointPos};
use cad_words::engine::measuring as words;
use glam::DVec3;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// What a reference names, as the kernel's `axes._target` reads it.
enum Named<'a> {
    /// A face, edge or vertex of a body, by its index there.
    Element {
        body: &'a Body,
        kind: Kind,
        index: u32,
    },
    /// A sketch's curve (`GeoN`), by its number now.
    Curve { sketch: Sketch, index: usize },
    /// A sketch's point: a curve's start or end (`StartN`, `EndN`).
    SketchPoint {
        sketch: Sketch,
        index: usize,
        at: PointPos,
        label: String,
    },
    /// A plane (a standard one, a reference plane): its origin and normal.
    Plane {
        label: cad_words::Text,
        origin: [f64; 3],
        normal: [f64; 3],
    },
    /// An axis (a standard one, a reference axis).
    Axis {
        label: cad_words::Text,
        point: [f64; 3],
        direction: [f64; 3],
    },
    /// A point (the origin, a reference point).
    Point {
        label: cad_words::Text,
        at: [f64; 3],
    },
}

/// "That face" for `Face3`, "That" for what is no element (the kernel's
/// `errors.that`).
fn that(element: &str) -> cad_words::Msg {
    match ElementName(element.to_owned()).parse() {
        Some((ElementKind::Face, _)) => words::THAT_FACE,
        Some((ElementKind::Edge, _)) => words::THAT_EDGE,
        Some((ElementKind::Vertex, _)) => words::THAT_VERTEX,
        None => words::THAT,
    }
}

fn kind_of(k: ElementKind) -> Kind {
    match k {
        ElementKind::Face => Kind::Face,
        ElementKind::Edge => Kind::Edge,
        ElementKind::Vertex => Kind::Vertex,
    }
}

/// Element `element` of `bodies` as one (the part's numbering): its body
/// and its index there; refused in the kernel's words (`PartShape`).
fn element_of<'a>(
    bodies: &PartBodies<'a>,
    element: &str,
) -> Result<(&'a Body, Kind, u32), cad_words::Text> {
    let (kind, index) = ElementName(element.to_owned())
        .parse()
        .ok_or_else(|| cad_words::Text::from(words::PICK_A_FACE_AN_EDGE_OR))?;
    let kind = kind_of(kind);
    let (body, local) = bodies
        .locate(kind, index)
        .ok_or_else(|| words::element_is_no_longer_on_the(that(element)))?;
    Ok((body, kind, local))
}

/// A sketch's curve or point by the number in its name (`Geo3`, `Start3`).
fn number(element: &str, prefix: &str) -> Option<usize> {
    element.strip_prefix(prefix)?.parse().ok()
}

/// What `r` names, on the part before feature `before` (at the bar when
/// none), as a tool takes it: the kernel's `_target` and `resolve_before`.
fn named<'a>(
    d: &'a Doc,
    r: &ElementRef,
    before: Option<ObjectId>,
) -> Result<Named<'a>, cad_words::Text> {
    let object = r.object.as_str();
    let element = r.element.as_str();
    let upto = || before.map_or(Upto::Bar, Upto::Before);
    if object == PART {
        if element.is_empty() {
            return Err(words::label_is_not_an_axis_or(&d.label));
        }
        let bodies = d.bodies(upto());
        if bodies.is_empty() {
            return Err(words::label_has_nothing_built_yet(&d.label));
        }
        let (body, kind, index) = element_of(&bodies, element)?;
        return Ok(Named::Element { body, kind, index });
    }
    // the part's own planes, axes and point
    if element.is_empty() {
        if let Some((origin, normal)) = crate::features::standard_plane(object) {
            let label = match object {
                o if o == PLANES[0] => OriginPlane::Top,
                o if o == PLANES[1] => OriginPlane::Front,
                _ => OriginPlane::Right,
            }
            .said()
            .into();
            return Ok(Named::Plane {
                label,
                origin,
                normal,
            });
        }
        if let Some((point, direction)) = crate::features::standard_axis(object) {
            return Ok(Named::Axis {
                label: cad_core::document::said_axis(&object[..1]),
                point,
                direction,
            });
        }
        if object == ORIGIN {
            return Ok(Named::Point {
                label: cad_core::document::said_origin().into(),
                at: [0.0; 3],
            });
        }
    }
    let gone = || cad_words::Text::from(words::WHAT_IT_IS_PLACED_BY_IS);
    let Some(o) = d.model.doc.by_name(object) else {
        // a body by its name (an Import's, a copy's): its own elements
        let bodies = d.bodies(upto());
        let doc = &d.model.doc;
        let body = bodies
            .iter()
            .find(|b| {
                crate::part::body_name(doc, bodies.iter(), b).as_str() == object
                    || crate::part::body_id_name(doc, b.id).as_str() == object
            })
            .ok_or_else(gone)?;
        if element.is_empty() {
            return Err(words::body_is_not_an_axis_or(crate::bodies::label(d, body)));
        }
        let one = PartBodies(vec![body]);
        let (body, kind, index) = element_of(&one, element)?;
        return Ok(Named::Element { body, kind, index });
    };
    match &o.data {
        Feature::Sketch(_) => {
            let sketch = crate::sketch_model::current(d, o.id).ok_or_else(gone)?;
            let count = sketch.state.geometry.len();
            if let Some(n) = element.strip_prefix("Geo") {
                return match n.parse::<usize>() {
                    Ok(index) if index < count => Ok(Named::Curve { sketch, index }),
                    _ => Err(words::that_curve_is_no_longer_in(&o.label)),
                };
            }
            for (prefix, at) in [("Start", PointPos::Start), ("End", PointPos::End)] {
                if let Some(index) = number(element, prefix) {
                    if index >= count {
                        return Err(words::that_point_is_no_longer_in(&o.label));
                    }
                    return Ok(Named::SketchPoint {
                        sketch,
                        index,
                        at,
                        label: o.label.clone(),
                    });
                }
            }
            Err(words::label_is_not_an_axis_or(&o.label))
        }
        Feature::Datum(_) if element.is_empty() => {
            let p = crate::refgeom::placed_now(d, o.id)
                .ok_or_else(|| cad_words::Text::from(words::THAT_REFERENCE_DID_NOT_BUILD_OR))?;
            // the name the user gave it
            let label = cad_words::Text::verbatim(o.label.clone());
            Ok(match p.kind {
                DatumKind::Plane => Named::Plane {
                    label,
                    origin: p.frame.origin,
                    normal: p.frame.z,
                },
                DatumKind::Axis => Named::Axis {
                    label,
                    point: p.frame.origin,
                    direction: p.frame.z,
                },
                DatumKind::Point => Named::Point {
                    label,
                    at: p.frame.origin,
                },
            })
        }
        _ if element.is_empty() => Err(words::label_is_not_an_axis_or(&o.label)),
        // a feature's own preview while it is edited: the element as it
        // is on the part before it (it is its own result otherwise: a link
        // to it would be a loop), the kernel's `resolve_before`
        _ if before == Some(o.id) => {
            let own = d.bodies(Upto::Through(o.id));
            let (body, kind, index) = element_of(&own, element)?;
            let id = body
                .shape
                .element(kind, index)
                .map(|x| x.id)
                .ok_or_else(gone)?;
            let base = d.bodies(Upto::Before(o.id));
            base.iter()
                .find_map(|b| {
                    b.shape.index_of(kind, id).map(|index| Named::Element {
                        body: b,
                        kind,
                        index,
                    })
                })
                .ok_or_else(|| {
                    words::that_word_is_one_label_makes(&o.label, kind.word().to_lowercase())
                })
        }
        // on a feature: the part as built through it
        _ => {
            let bodies = d.bodies(Upto::Through(o.id));
            if bodies.is_empty() {
                return Err(words::nothing_is_built_through_label(&o.label));
            }
            let (body, kind, index) = element_of(&bodies, element)?;
            Ok(Named::Element { body, kind, index })
        }
    }
}

fn unit(v: [f64; 3]) -> Result<[f64; 3], cad_words::Text> {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    // a NaN length is none either
    if n.is_nan() || n < 1e-12 {
        return Err(words::THAT_DIRECTION_HAS_NO_LENGTH.into());
    }
    Ok([v[0] / n, v[1] / n, v[2] / n])
}

/// The line a reference gives (a point on it, its unit direction), or why
/// it gives none: the kernel's `axes.line_of`, read as every feature's axis
/// and direction is (`cad_features::resolve`'s `element_line` and
/// `curve_line`), so Move/Copy's preview turns about the line it builds by.
fn line_of(n: &Named<'_>) -> Result<([f64; 3], [f64; 3]), cad_words::Text> {
    let (point, direction) = match n {
        Named::SketchPoint { .. } => {
            return Err(words::THAT_IS_A_POINT_PICK_A.into());
        }
        // a 3D sketch's in space
        Named::Curve { sketch, index } => resolve::sketch_line(sketch, *index)?,
        Named::Point { label, .. } => {
            return Err(words::label_is_a_point_pick_a(label.clone()));
        }
        Named::Axis {
            point, direction, ..
        } => (*point, *direction),
        Named::Plane { origin, normal, .. } => (*origin, *normal),
        Named::Element { body, kind, index } => resolve::element_line(body, *kind, *index)?,
    };
    Ok((point, unit(direction)?))
}

/// The point a reference gives, or why it gives none: the kernel's
/// `axes.point_of`.
fn point_of(n: &Named<'_>) -> Result<[f64; 3], cad_words::Text> {
    match n {
        Named::SketchPoint {
            sketch,
            index,
            at,
            label,
        } => {
            // a 3D sketch's where it is in space
            let which = match at {
                PointPos::Start => 0,
                PointPos::End => 1,
                _ => 2,
            };
            if let Some(p) = resolve::space_point(sketch, *index, which) {
                return Ok(p);
            }
            cad_sketch::geometry::point_of(&sketch.state.geometry[*index].geometry, *at)
                .map(|p| sketch.plane.place(p))
                .ok_or_else(|| words::that_point_is_no_longer_in(label))
        }
        Named::Curve { sketch, index } => match &sketch.state.geometry[*index].geometry {
            // a 3D sketch's point or centre where it is in space
            _ if resolve::space_shape(sketch, *index).is_some() => {
                use cad_protocol::sketch::SpaceShape;
                match resolve::space_shape(sketch, *index) {
                    Some(SpaceShape::Point { at }) => Ok(*at),
                    Some(
                        SpaceShape::Arc { center, .. }
                        | SpaceShape::Circle { center, .. }
                        | SpaceShape::WholeCircle { center, .. },
                    ) => Ok(*center),
                    _ => Err(words::THAT_CURVE_IS_NOT_A_POINT.into()),
                }
            }
            Geometry::Point { at } => Ok(sketch.plane.place(*at)),
            Geometry::Circle { center, .. } | Geometry::Arc { center, .. } => {
                Ok(sketch.plane.place(*center))
            }
            _ => Err(words::THAT_CURVE_IS_NOT_A_POINT.into()),
        },
        Named::Point { at, .. } => Ok(*at),
        Named::Axis { label, .. } | Named::Plane { label, .. } => {
            Err(words::label_is_not_a_point_pick(label.clone()))
        }
        Named::Element { body, kind, index } => {
            let t = &body.shape.topology;
            let i = *index as usize - 1;
            match kind {
                Kind::Vertex => Ok(t.vertices[i]),
                Kind::Edge if t.edges[i].curve == 1 && !t.edges[i].degenerated => {
                    Ok(t.edges[i].location)
                }
                Kind::Edge => Err(words::THAT_EDGE_IS_NOT_A_POINT.into()),
                Kind::Face => Err(words::THAT_FACE_IS_NOT_A_POINT.into()),
            }
        }
    }
}

/// Where one reference is: its line and its point where it gives them;
/// neither, why (the kernel's `axes.locate`).
fn place(d: &Doc, r: &ElementRef, before: Option<ObjectId>) -> psh::Place {
    let n = match named(d, r, before) {
        Ok(n) => n,
        Err(why) => {
            return psh::Place {
                error: Some(why),
                ..psh::Place::default()
            };
        }
    };
    let mut out = psh::Place::default();
    let mut why = None;
    match line_of(&n) {
        Ok((point, direction)) => out.line = Some(psh::Line { point, direction }),
        Err(w) => why = Some(w),
    }
    match point_of(&n) {
        Ok(p) => out.point = Some(p),
        Err(w) => {
            why.get_or_insert(w);
        }
    }
    if out.line.is_none() && out.point.is_none() {
        out.error = Some(why.unwrap_or_else(|| {
            let what = if r.element.as_str().is_empty() {
                r.object.as_str()
            } else {
                r.element.as_str()
            };
            words::what_is_neither_a_line_nor(what)
        }));
    }
    out
}

/// `shape.locate`: where references are as a tool takes them, on the part
/// at the bar or before the feature `before`, building nothing.
pub fn locate(e: &mut Engine, p: psh::LocateParams) -> Answer {
    let d = e.doc(p.doc)?;
    let before = p.before.as_ref().map(|n| d.object_id(n)).transpose()?;
    let places = p.refs.iter().map(|r| place(d, r, before)).collect();
    plain(psh::LocateResult { places })
}

/// The shape of element `element` of `object` as the app picked it: the
/// part's bodies at the bar, or the part as built through a feature (the
/// kernel's `picked_view`).
/// An element of the part laid flat, as its mesh numbers it.
fn flat_shape(e: &Engine, d: &Doc, element: &ElementName) -> Result<cad_occt::Shape, RpcError> {
    let (kind, index) = element
        .parse()
        .map(|(k, i)| (kind_of(k), i))
        .ok_or_else(|| refuse(words::PICK_A_FACE_AN_EDGE_OR))?;
    let (shape, local) = crate::sheets::flat_element(e, d, kind, index)
        .ok_or_else(|| refuse(words::THAT_IS_NOT_ON_THE_FLAT))?;
    shape
        .shape
        .sub_shape(kind, local)
        .map_err(|_| refuse(words::THAT_IS_NOT_ON_THE_FLAT))
}

fn element_shape(
    d: &Doc,
    object: &ObjectName,
    element: &ElementName,
) -> Result<cad_occt::Shape, RpcError> {
    // an assembly's: a component's element where the component is
    if d.assembly.is_some() {
        return crate::assembly::placed_element(d, object, element);
    }
    // a body whole
    if element.as_str().is_empty() && object.as_str() != PART {
        let bodies = d.bodies(Upto::Bar);
        let id = crate::features::body_named(d, &bodies, object)?;
        let body = bodies.get(id).expect("named just now");
        return Ok(body.shape.shape.clone());
    }
    // a curve in space's edges and vertices are its own, no body's, as
    // `shape.measure` reads them
    if object.as_str() != PART
        && let Ok(id) = d.object_id(object)
        && let Some(shape) = crate::surfaces::curve_shape(d, id)
    {
        let (kind, index) = ElementName(element.as_str().to_owned())
            .parse()
            .ok_or_else(|| refuse(words::PICK_AN_EDGE_OR_A_VERTEX))?;
        return shape
            .shape
            .sub_shape(kind_of(kind), index)
            .map_err(|_| refuse(words::id_has_no_element(element.as_str(), d.label_of(id))));
    }
    let (bodies, label) = if object.as_str() == PART {
        (d.bodies(Upto::Bar), d.label.clone())
    } else {
        let id = d.object_id(object)?;
        (d.bodies(Upto::Through(id)), d.label_of(id))
    };
    if bodies.is_empty() {
        return Err(RpcError::new(
            ErrorCode::KernelError,
            words::label_has_no_shape(&label),
        ));
    }
    let (body, kind, index) = element_of(&bodies, element.as_str()).map_err(refuse)?;
    body.shape.shape.sub_shape(kind, index).map_err(|_| {
        refuse(words::that_word_is_no_longer_there(
            kind.word().to_lowercase(),
        ))
    })
}

/// `shape.distance`: the shortest distance between two picked elements
/// and the points it is between, as FreeCAD's `distToShape` gives its
/// first (Measure).
pub fn distance(e: &mut Engine, p: pe::DistanceParams) -> Answer {
    if p.flat {
        crate::sheets::flats_ready(e, p.doc)?;
    }
    let d = e.doc(p.doc)?;
    // a side on a section's cut, cut again where it was drawn
    let side = |object: &ObjectName, el: &ElementName| {
        if crate::section_faces::is_cut(object) {
            let (shape, kind, local) = crate::section_faces::element(e, d, p.section.as_ref(), el)?;
            return shape
                .shape
                .sub_shape(kind, local)
                .map_err(|_| refuse(cad_words::engine::section_faces::THAT_IS_NOT_ON_THE_CUT));
        }
        element_shape(d, object, el)
    };
    let (a, b) = if p.flat {
        (flat_shape(e, d, &p.a)?, flat_shape(e, d, &p.b)?)
    } else {
        (
            side(&p.object, &p.a)?,
            side(p.object_b.as_ref().unwrap_or(&p.object), &p.b)?,
        )
    };
    let (distance, pa, pb) = a.nearest_points(&b).map_err(|err| RpcError {
        data: Some(serde_json::json!({ "raw": err.to_string() })),
        ..RpcError::new(
            ErrorCode::KernelError,
            words::THE_DISTANCE_COULD_NOT_BE_MEASURED,
        )
    })?;
    plain(pe::DistanceResult {
        distance,
        points: [pa, pb],
    })
}

/// A body weighed for Mass Properties: a solid's volume (none for a
/// surface), its area, its centre and its inertia about it at unit density.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Weighed {
    pub volume: Option<f64>,
    pub area: f64,
    pub centre: [f64; 3],
    pub inertia: [[f64; 3]; 3],
}

/// Each open document's bodies weighed, by body, with the build each was
/// weighed at (its mesh key's): a body is weighed again only once its
/// shape changeds weighings (`_WEIGHED`, a change touches one body, and
/// Flow weighs the part after every change). Bodies no longer at the bar
/// are not kept.
#[derive(Default)]
pub(crate) struct Weighings {
    by_doc: HashMap<DocId, HashMap<ObjectId, (String, Weighed)>>,
    /// An assembly's parts' bodies, by their part's key and version.
    by_part: HashMap<DocId, HashMap<(String, String), Weighed>>,
    /// The masses typed in the files it uses, by path, with the file's time
    /// and length as they were read.
    typed: HashMap<PathBuf, (Option<SystemTime>, u64, Typed)>,
    /// Where each document's printed bodies have no plastic, by the body's
    /// build, how it is printed and which way up.
    empty: HashMap<DocId, HashMap<EmptyKey, Empty>>,
}

/// A body's build, its print settings and its way up, to the last bit.
type EmptyKey = (String, [u64; 8]);

fn empty_key(build: &str, p: &Printed, up: [f64; 3]) -> EmptyKey {
    let bits = [
        u64::from(p.walls),
        p.line.to_bits(),
        u64::from(p.top) << 32 | u64::from(p.bottom),
        p.layer.to_bits(),
        p.infill.to_bits(),
        up[0].to_bits(),
        up[1].to_bits(),
        up[2].to_bits(),
    ];
    (build.to_owned(), bits)
}

/// A solid asked about as printed: its build, its shape, its volume, how it is
/// printed and which way up.
struct PrintedBody<'a> {
    build: String,
    shape: &'a cad_topo::NamedShape,
    volume: f64,
    print: Printed,
    up: [f64; 3],
}

/// Where each of `bodies` has no plastic ([`crate::printed`]): as worked out
/// before in `had`, else from its mesh, on the pool. In their order, and all
/// of them to keep.
fn empties(
    pool: Option<&rayon::ThreadPool>,
    cancel: &cad_occt::Cancel,
    had: &HashMap<EmptyKey, Empty>,
    bodies: &[PrintedBody],
) -> Result<(Vec<Empty>, HashMap<EmptyKey, Empty>), RpcError> {
    let mut known = HashMap::new();
    let mut todo: Vec<&PrintedBody> = vec![];
    for b in bodies {
        let key = empty_key(&b.build, &b.print, b.up);
        match had.get(&key) {
            Some(e) => {
                known.insert(key, *e);
            }
            None if todo
                .iter()
                .all(|t| empty_key(&t.build, &t.print, t.up) != key) =>
            {
                todo.push(b)
            }
            None => {}
        }
    }
    let go = || {
        // finer than a wall shows; the mesher makes a big body's coarser
        let shapes: Vec<_> = todo.iter().map(|b| b.shape).collect();
        cad_features::mesh_bodies(&shapes, PRINT_DEFLECTION, cancel)
            .into_iter()
            .zip(&todo)
            .map(|(mesh, b)| {
                let mesh = mesh.map_err(|err| RpcError {
                    data: Some(serde_json::json!({ "raw": err.to_string() })),
                    ..RpcError::new(ErrorCode::KernelError, words::THE_PART_COULD_NOT_BE_WEIGHED)
                })?;
                Ok(crate::printed::empty(
                    &mesh.positions,
                    b.volume,
                    &b.print,
                    b.up,
                ))
            })
            .collect::<Result<Vec<Empty>, RpcError>>()
    };
    let made = match pool {
        Some(pool) => pool.install(go),
        None => go(),
    }?;
    for (b, e) in todo.iter().zip(made) {
        known.insert(empty_key(&b.build, &b.print, b.up), e);
    }
    let answers = bodies
        .iter()
        .map(|b| known[&empty_key(&b.build, &b.print, b.up)])
        .collect();
    Ok((answers, known))
}

/// How far a printed body's mesh may be from it, mm: a sixteenth of two walls.
const PRINT_DEFLECTION: f64 = 0.05;

/// The masses typed in a part, by its bodies' names.
type Typed = BTreeMap<ObjectName, MassOverride>;

impl Weighings {
    pub(crate) fn forget(&mut self, doc: DocId) {
        self.by_doc.remove(&doc);
        self.by_part.remove(&doc);
        self.empty.remove(&doc);
    }

    /// What is typed in the part file at `path`, read again once it changed.
    fn typed_in(&mut self, path: &Path) -> Typed {
        let Ok(meta) = std::fs::metadata(path) else {
            return Typed::new();
        };
        let (time, len) = (meta.modified().ok(), meta.len());
        if let Some((t, l, typed)) = self.typed.get(path)
            && *t == time
            && *l == len
        {
            return typed.clone();
        }
        let typed = std::fs::read(path)
            .map(|b| crate::bodies::named_masses_in_file(&b))
            .unwrap_or_default();
        self.typed
            .insert(path.to_owned(), (time, len, typed.clone()));
        typed
    }
}

/// Each of `shapes` weighed, with whether it is as a save holds it, on the
/// pool: those the last opening weighed as it kept them.
fn weigh(
    pool: Option<&rayon::ThreadPool>,
    folder: Option<&crate::mesh_cache::Folder>,
    shapes: &[(&cad_topo::NamedShape, bool)],
) -> Vec<Result<Weighed, RpcError>> {
    let go = || {
        use rayon::prelude::*;
        crate::weight_cache::weights(folder, shapes, |left| {
            left.par_iter().map(|s| weigh_shape(s)).collect()
        })
    };
    match pool {
        Some(pool) => pool.install(go),
        None => go(),
    }
}

fn weigh_shape(shape: &cad_topo::NamedShape) -> Result<Weighed, RpcError> {
    let m = shape.shape.weigh_measured().map_err(|err| RpcError {
        data: Some(serde_json::json!({ "raw": err.to_string() })),
        ..RpcError::new(ErrorCode::KernelError, words::THE_PART_COULD_NOT_BE_WEIGHED)
    })?;
    let i = m.inertia;
    Ok(Weighed {
        volume: (shape.topology.solids > 0).then_some(m.volume),
        area: m.area,
        centre: m.centre,
        inertia: [[i[0], i[1], i[2]], [i[3], i[4], i[5]], [i[6], i[7], i[8]]],
    })
}

/// `part.performance`: the part rebuilt whole apart from its own results,
/// each object timed.
pub fn performance(e: &mut Engine, p: pe::PerformanceParams) -> Answer {
    let cancel = e.cancel.clone();
    let d = e.doc(p.doc)?;
    let timings = cad_model::Timings::default();
    let started = std::time::Instant::now();
    let failed = d.time_rebuild(&cancel, &timings);
    let total = started.elapsed().as_secs_f64();
    let took: HashMap<cad_model::ObjectId, f64> = timings
        .take()
        .into_iter()
        .map(|(id, t)| (id, t.as_secs_f64()))
        .collect();
    // the timeline's order, then what is outside it, as the rebuild builds
    let objects = cad_model::wanted(&d.model.doc)
        .into_iter()
        .filter_map(|id| {
            Some(pe::ObjectTime {
                object: d.name_of(id),
                label: d.label_of(id),
                seconds: *took.get(&id)?,
                failed: failed.contains(&id),
            })
        })
        .collect();
    // stopped (`kernel.stop`): the request answers that it was
    plain(pe::PerformanceResult { total, objects })
}

/// `part.mass_properties`: each body at the bar weighed (the kernel's
/// `mass_properties`): those whose build changed, or new, at once on the
/// pool; the rest as kept.
pub fn mass_properties(e: &mut Engine, p: pe::MassPropertiesParams) -> Answer {
    if e.doc(p.doc)?.assembly.is_some() {
        return assembly_masses(e, p);
    }
    let pool = e.pool.clone();
    let folder = crate::mesh_cache::Folder::of(e);
    let cancel = e.cancel.clone();
    let (bodies, weighed, empty) = {
        let d = e.doc(p.doc)?;
        let saved = d.as_saved();
        let at_bar = d.bodies(Upto::Bar);
        let kept = e.weighed.by_doc.get(&p.doc);
        let keyed: Vec<(&cad_features::Body, String, Option<&Weighed>)> = at_bar
            .iter()
            .map(|b| {
                let key = crate::shapes::body_key(e, d, b, 0.0).name;
                let had = kept
                    .and_then(|k| k.get(&b.id))
                    .filter(|(at, _)| *at == key)
                    .map(|(_, w)| w);
                (b, key, had)
            })
            .collect();
        let todo: Vec<(&cad_topo::NamedShape, bool)> = keyed
            .iter()
            .filter(|(_, _, had)| had.is_none())
            .map(|(b, _, _)| (&b.shape, saved))
            .collect();
        let mut made = weigh(pool.as_deref(), folder.as_ref(), &todo).into_iter();
        let names = crate::part::body_names(&d.model.doc, &at_bar);
        let mut bodies = vec![];
        let mut weighed = HashMap::new();
        let (mut printed, mut of) = (vec![], vec![]);
        for ((b, key, had), name) in keyed.into_iter().zip(names) {
            let w = match had {
                Some(w) => w.clone(),
                // `todo` is these bodies in this order: one weighing each
                None => made.next().expect("a weighing for each body not kept")?,
            };
            if let (Some(print), Some(volume)) = (p.printed.get(&name), w.volume) {
                let up = crate::bodies::record(&d.model.doc, b.id)
                    .mass
                    .and_then(|m| m.print)
                    .unwrap_or_default();
                of.push(bodies.len());
                printed.push(PrintedBody {
                    build: key.clone(),
                    shape: &b.shape,
                    volume,
                    print: *print,
                    up: up.along(),
                });
            }
            bodies.push(pe::BodyMass {
                body: name,
                volume: w.volume,
                area: w.area,
                centre: w.centre,
                inertia: w.inertia,
                mass: None,
                empty: None,
            });
            weighed.insert(b.id, (key, w));
        }
        let none = HashMap::new();
        let had = e.weighed.empty.get(&p.doc).unwrap_or(&none);
        let (answers, empty) = empties(pool.as_deref(), &cancel, had, &printed)?;
        for (i, a) in of.into_iter().zip(answers) {
            bodies[i].empty = Some(a);
        }
        (bodies, weighed, empty)
    };
    e.weighed.by_doc.insert(p.doc, weighed);
    e.weighed.empty.insert(p.doc, empty);
    plain(pe::MassPropertiesResult {
        bodies,
        parts: BTreeMap::new(),
    })
}

/// `part.mass_properties` of an assembly: every part and
/// sub-assembly it uses weighed once, in its own axes, those whose shapes
/// changed or that are new on the pool; the masses typed in them read from
/// their files, or as the app says of those open elsewhere.
fn assembly_masses(e: &mut Engine, p: pe::MassPropertiesParams) -> Answer {
    let used = crate::assembly::parts_used(e.doc(p.doc)?);
    let mut had = e.weighed.by_part.remove(&p.doc).unwrap_or_default();
    let mut weighed = HashMap::new();
    let (mut todo, mut shapes) = (vec![], vec![]);
    for (key, part) in &used {
        for b in &part.bodies {
            let k = (key.clone(), b.version.clone());
            match had.remove(&k) {
                Some(w) => {
                    weighed.insert(k, w);
                }
                None => {
                    todo.push(k);
                    shapes.push((&b.shape, part.stamp.is_some()));
                }
            }
        }
    }
    let folder = crate::mesh_cache::Folder::of(e);
    let made = weigh(e.pool.as_deref(), folder.as_ref(), &shapes);
    for (k, w) in todo.into_iter().zip(made) {
        weighed.insert(k, w?);
    }
    let mut parts: BTreeMap<String, Vec<pe::BodyMass>> = BTreeMap::new();
    let (mut printed, mut of) = (vec![], vec![]);
    for (key, part) in &used {
        // whose each body is: its part's file, and where that part sits
        let mut owners = vec![];
        match &part.inner {
            None => owners.resize(part.bodies.len(), (part.path.clone(), Placement::default())),
            Some(inner) => owners_in(inner, &Placement::default(), &mut owners),
        }
        let mut bodies = Vec::with_capacity(part.bodies.len());
        for (i, b) in part.bodies.iter().enumerate() {
            let w = &weighed[&(key.clone(), b.version.clone())];
            let (path, at) = owners.get(i).cloned().unwrap_or_default();
            let typed = path.and_then(|path| match p.typed.get(&path) {
                Some(open) => open.get(&b.name).copied(),
                None => typed_mass(e, &path, &b.name),
            });
            let mut centre = w.centre;
            if let Some(o) = typed.filter(MassOverride::moves_centre) {
                // typed along the part's axes, which its place turned
                let own = at.inverse().point(DVec3::from_array(centre)).to_array();
                let own = [0, 1, 2].map(|i| o.centre[i].unwrap_or(own[i]));
                centre = at.point(DVec3::from_array(own)).to_array();
            }
            let print = p.parts_printed.get(key).and_then(|v| (*v.get(i)?).as_ref());
            if let (Some(print), Some(volume)) = (print, w.volume) {
                // along its own part's axis, which its place turned
                let up = typed.and_then(|o| o.print).unwrap_or_default().along();
                let up = at.rotation() * DVec3::from_array(up);
                of.push((key.clone(), i, at, typed));
                printed.push(PrintedBody {
                    build: format!("{key}/{}", b.version),
                    shape: &b.shape,
                    volume,
                    print: *print,
                    up: up.to_array(),
                });
            }
            bodies.push(pe::BodyMass {
                body: b.name.clone(),
                volume: w.volume,
                area: w.area,
                centre,
                inertia: w.inertia,
                mass: typed.and_then(|o| o.mass),
                empty: None,
            });
        }
        parts.insert(key.clone(), bodies);
    }
    let had = e.weighed.empty.remove(&p.doc).unwrap_or_default();
    let cancel = e.cancel.clone();
    let (answers, empty) = empties(e.pool.as_deref(), &cancel, &had, &printed)?;
    for ((key, i, at, typed), mut a) in of.into_iter().zip(answers) {
        // a centre typed is the print's, whatever is empty in it
        if let Some(o) = typed.filter(MassOverride::moves_centre) {
            let own = at.inverse().point(DVec3::from_array(a.centre)).to_array();
            let own = [0, 1, 2].map(|i| o.centre[i].unwrap_or(own[i]));
            a.centre = at.point(DVec3::from_array(own)).to_array();
        }
        if let Some(b) = parts.get_mut(&key).and_then(|v| v.get_mut(i)) {
            b.empty = Some(a);
        }
    }
    e.weighed.by_part.insert(p.doc, weighed);
    e.weighed.empty.insert(p.doc, empty);
    plain(pe::MassPropertiesResult {
        bodies: vec![],
        parts,
    })
}

/// The mass typed for body `name` of the part at `path`: as the part open in
/// this engine has it, else its file.
fn typed_mass(e: &mut Engine, path: &Path, name: &ObjectName) -> Option<MassOverride> {
    let open = e
        .docs
        .values()
        .find(|d| d.assembly.is_none() && d.path.as_deref() == Some(path));
    if let Some(d) = open {
        let b = d
            .bodies(Upto::Bar)
            .iter()
            .find(|b| crate::part::body_id_name(&d.model.doc, b.id) == *name)?;
        return crate::bodies::record(&d.model.doc, b.id).mass;
    }
    e.weighed.typed_in(path).get(name).copied()
}

/// The part file each body of a sub-assembly is of and where that part sits
/// in it, in the order it lists its bodies.
fn owners_in(
    inner: &[InnerComponent],
    at: &Placement,
    out: &mut Vec<(Option<PathBuf>, Placement)>,
) {
    for c in inner {
        let here = at.then(&c.placement);
        match &c.sub {
            Some(sub) => owners_in(sub, &here, out),
            None => out.extend((0..c.bodies).map(|_| (c.part.path.clone(), here))),
        }
    }
}
