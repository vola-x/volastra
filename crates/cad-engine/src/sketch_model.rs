//! A sketch's side of the model: a sketch on a body's flat face
//! (`sketch.create`; Edit Sketch Plane, `sketch.set_support`), and the ops
//! that link the model into a sketch (`add_external`, `project`,
//! `intersect`, `pierce`, `delete_external`, a restore with links), over
//! the feature library's link table (`cad_features::placed`): what a sketch
//! takes of the model is kept as references and tags, and named as the
//! protocol names elements at its edge only: a feature's `FaceN`, `EdgeN`,
//! `VertexN` on the part as it is through that feature, the part's at the
//! bar, another sketch's `GeoN`, `StartN`, `EndN`. `sketch.underlay` is
//! `underlay.rs`'s.
//!
//! A sketch reads the model as it is before it (FreeCAD refuses links to
//! anything after a sketch): an element picked on the part at the bar, or
//! on a later feature's result, is found again on the bodies before the
//! sketch by its reference, and refused, saying so, when only what comes
//! after the sketch has it.

use crate::doc::{Doc, PART, PLANES};
use crate::part::{PartBodies, Upto};
use crate::sketches::{Added, base_plane, expression, refused};
use crate::{Answer, Engine, plain, refuse};
use cad_core::ids::{ElementKind, ElementName, ObjectName};
use cad_features::placed::{self, LinkSource, Loss, ModelLink, OnFace};
use cad_features::{Body, Built, Feature, Plane, Sketch, Target};
use cad_model::{Model, ObjectId, Variables};
use cad_occt::Kind;
use cad_protocol::envelope::RpcError;
use cad_protocol::methods::sketch as ps;
use cad_protocol::sketch::{
    Constraint, ConstraintId, ConstraintKind, ExternalLink, ExternalMode, GeoId, GeoRef, Geometry,
    GeometryItem, PointPos, SketchOp, SketchState,
};
use cad_sketch::drawn::Drawn;
use cad_sketch::ops;
use cad_topo::Reference;
use cad_words::engine::sketch_model as words;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

fn kind_of(k: ElementKind) -> Kind {
    match k {
        ElementKind::Face => Kind::Face,
        ElementKind::Edge => Kind::Edge,
        ElementKind::Vertex => Kind::Vertex,
    }
}

fn element_kind(k: Kind) -> ElementKind {
    match k {
        Kind::Face => ElementKind::Face,
        Kind::Edge => ElementKind::Edge,
        Kind::Vertex => ElementKind::Vertex,
    }
}

/// An element's kind in the words a message uses: never the engine's
/// numbering.
fn word(k: Kind) -> cad_words::Msg {
    match k {
        Kind::Face => words::FACE,
        Kind::Edge => words::EDGE,
        Kind::Vertex => words::VERTEX,
    }
}

// ------------------------------------------------------------- the model

/// The bodies an element on `object` is counted on: the part's at the
/// bar, or the part as it is through a feature.
pub(crate) fn bodies_named<'a>(
    d: &'a Doc,
    object: &ObjectName,
) -> Result<PartBodies<'a>, RpcError> {
    let upto = if object.as_str() == PART {
        Upto::Bar
    } else {
        Upto::Through(crate::features::of_bodies(d, object)?)
    };
    Ok(d.bodies(upto))
}

/// A body's face, edge or vertex as the protocol names it, as a
/// reference to it on its body there.
pub(crate) fn target_named(
    d: &Doc,
    object: &ObjectName,
    element: &ElementName,
) -> Result<Target, RpcError> {
    let (kind, index) = element
        .parse()
        .map(|(k, i)| (kind_of(k), i))
        .ok_or_else(|| refuse(words::PICK_A_FACE_AN_EDGE_OR))?;
    let bodies = bodies_named(d, object)?;
    let gone = || refuse(words::that_kind_is_not_on_the(word(kind)));
    let (body, local) = bodies.locate(kind, index).ok_or_else(gone)?;
    Ok(Target {
        body: body.id,
        reference: Reference::to(&body.shape, kind, local).ok_or_else(gone)?,
    })
}

/// The bodies a sketch reads: those before it, or at the bar for a new
/// one (it goes in there).
fn bodies_before(d: &Doc, sketch: Option<ObjectId>) -> PartBodies<'_> {
    d.bodies(sketch.map_or(Upto::Bar, Upto::Before))
}

/// The sketch a reference is refused for, by its name; "this sketch" for
/// the one being made.
fn refused_sketch(d: &Doc, sketch: Option<ObjectId>) -> cad_words::Text {
    sketch.map_or_else(
        || words::THIS_SKETCH.into(),
        |s| cad_words::Text::verbatim(d.label_of(s)),
    )
}

/// What a reference finds on the bodies before a sketch: its body and the
/// element there, one; refused where only what comes after the sketch has
/// it, or where it could be several (never a guess).
fn found_before<'a>(
    d: &'a Doc,
    sketch: Option<ObjectId>,
    target: &Target,
) -> Result<(&'a Body, u32), RpcError> {
    let after = || {
        refuse(words::that_kind_is_made_by_a(
            word(target.kind()),
            refused_sketch(d, sketch),
        ))
    };
    let before = bodies_before(d, sketch);
    let body = before.get(target.body).ok_or_else(after)?;
    let verdict = cad_topo::resolve(&target.reference, &body.shape);
    match verdict.one() {
        Some(i) => Ok((body, i)),
        None if verdict.all().len() > 1 => Err(refuse(words::that_kind_was_split_by_a(
            word(target.kind()),
            refused_sketch(d, sketch),
        ))),
        None => Err(after()),
    }
}

/// A sketch's plane for a support as the protocol names it, the face it is
/// then on (none for a plane), and the reference plane it is then on (none
/// for a standard plane or a face): for a sketch at `sketch` (none: a new
/// one, at the bar). A face is found on the bodies before the sketch; one
/// made after it (a feature made from the sketch among them) is refused,
/// saying so, as is a reference plane made after it.
pub(crate) fn support(
    d: &Doc,
    support: &ps::SketchSupport,
    sketch: Option<ObjectId>,
) -> Result<(Plane, Option<OnFace>, Option<ObjectId>), RpcError> {
    match support {
        // a 3D sketch is on no plane: its lists are as seen from above
        ps::SketchSupport::Space => Ok((base_plane(ps::BasePlane::Xy), None, None)),
        ps::SketchSupport::BasePlane { plane } => Ok((base_plane(*plane), None, None)),
        // a plane is taken as a base plane or as a "face" of the plane's
        // object with no element (the part's planes)
        ps::SketchSupport::Face { object, element } if element.as_str().is_empty() => {
            let plane = match object.as_str() {
                o if o == PLANES[0] => ps::BasePlane::Xy,
                o if o == PLANES[1] => ps::BasePlane::Xz,
                o if o == PLANES[2] => ps::BasePlane::Yz,
                // a reference plane: its frame, followed (FlatFace on a
                // plane object)
                _ => {
                    let id = d.object_id(object)?;
                    let frame = crate::refgeom::sketch_plane(d, id, sketch)?;
                    return Ok((frame.plane(), None, Some(id)));
                }
            };
            Ok((base_plane(plane), None, None))
        }
        ps::SketchSupport::Face { object, element } => {
            let target = target_named(d, object, element)?;
            if target.kind() != Kind::Face {
                return Err(refuse(words::A_SKETCH_GOES_ON_A_PLANE));
            }
            let (body, index) = found_before(d, sketch, &target).map_err(|e| match sketch {
                Some(s) => refuse(words::that_is_made_after_label_of(d.label_of(s))),
                None => e,
            })?;
            let plane = placed::face_frame(&body.shape, index).map_err(refuse)?;
            let face = Target {
                body: body.id,
                reference: Reference::to(&body.shape, Kind::Face, index)
                    .ok_or_else(|| refuse(words::THAT_FACE_IS_NOT_ON_THE))?,
            };
            Ok((
                plane,
                Some(OnFace {
                    face,
                    base: Some(body.changed_by),
                }),
                None,
            ))
        }
    }
}

/// Each sketch that reads the model reads each body as the feature just
/// before it left it ([`OnFace::base`], a link's): derived again from the
/// timeline, as `part::rechain` derives the features' (none where nothing
/// before the sketch makes the body: it is missing). In the open step;
/// what changed, by id.
pub(crate) fn rebase(m: &mut Model<Feature>) -> Vec<ObjectId> {
    let order: Vec<ObjectId> = m.doc.order().to_vec();
    let mut last: BTreeMap<ObjectId, ObjectId> = BTreeMap::new();
    // a join's result is the whole part after it: a body it made beside
    // its own (a mirror's image, a pattern's copy) is in it too, and no
    // feature's id names that body
    let mut last_join: Option<ObjectId> = None;
    let mut moves: Vec<(ObjectId, Sketch)> = vec![];
    for &id in &order {
        let Some(o) = m.doc.get(id) else {
            continue;
        };
        match &o.data {
            Feature::Sketch(s) if s.reads_model() => {
                let mut want = s.clone();
                if let Some(on) = &mut want.on {
                    on.base = last.get(&on.face.body).copied().or(last_join);
                }
                for l in &mut want.links {
                    if let LinkSource::Element { target, base } = &mut l.source {
                        *base = last.get(&target.body).copied().or(last_join);
                    }
                }
                if want != *s {
                    moves.push((id, want));
                }
            }
            Feature::Sketch(_) => {}
            // an Import makes many bodies, each its own after it
            Feature::Import(x) => {
                for b in &x.bodies {
                    last.insert(cad_features::import_body(id.0, b.serial), id);
                }
            }
            // and so does the Base
            Feature::Base(x) => {
                for r in &x.rows {
                    last.insert(r.body, id);
                }
            }
            f if f.is_join() => {
                for v in last.values_mut() {
                    *v = id;
                }
                last.insert(id, id);
                last_join = Some(id);
            }
            f => {
                if let Some(body) = f.body_of(id) {
                    last.insert(body, id);
                }
            }
        }
    }
    let changed = moves.iter().map(|(id, _)| *id).collect();
    for (id, want) in moves {
        let _ = m.set(id, |o| o.data = Feature::Sketch(want));
    }
    changed
}

// ------------------------------------------------------------ the sketch

/// A sketch as it is now: on its face and with the model's geometry where
/// they are (its build's), else as its data has it.
pub(crate) fn current(d: &Doc, id: ObjectId) -> Option<Sketch> {
    match d.model.doc.get(id).map(|o| &o.data) {
        Some(Feature::Sketch(s)) => Some(placed::as_built(s, d.results.ok(id).map(|b| &**b))),
        _ => None,
    }
}

/// The bodies as a feature leaves them, each fold once: shared by every
/// sketch a request names links of (`sketch.states` reads them all).
#[derive(Default)]
pub(crate) struct Throughs<'a> {
    folds: HashMap<ObjectId, PartBodies<'a>>,
}

impl<'a> Throughs<'a> {
    fn of(&mut self, d: &'a Doc, f: ObjectId) -> &PartBodies<'a> {
        self.folds
            .entry(f)
            .or_insert_with(|| d.bodies(Upto::Through(f)))
    }
}

/// What a body's element is called: `KindN` on the part as feature `base`
/// leaves it (what `target_named` reads back).
fn element_named<'a>(
    d: &'a Doc,
    throughs: &mut Throughs<'a>,
    base: ObjectId,
    body: ObjectId,
    kind: Kind,
    local: u32,
) -> Option<(ObjectName, ElementName)> {
    let all = throughs.of(d, base).index_in_all(body, kind, local)?;
    Some((d.name_of(base), ElementName::new(element_kind(kind), all)))
}

/// What a link is called now: its element as the protocol names it, or,
/// lost, a name of its own that says so (`?Edge…`, the reference's id),
/// which a restore gives back.
fn link_name<'a>(
    d: &'a Doc,
    throughs: &mut Throughs<'a>,
    link: &ModelLink,
    lost: bool,
) -> (ObjectName, ElementName) {
    match &link.source {
        LinkSource::Element { target, base } => {
            let found = (!lost)
                .then(|| {
                    let base = (*base)?;
                    let local = {
                        let body = throughs.of(d, base).get(target.body)?;
                        cad_topo::resolve(&target.reference, &body.shape).one()?
                    };
                    element_named(d, throughs, base, target.body, target.kind(), local)
                })
                .flatten();
            found.unwrap_or_else(|| {
                let object = d.name_of(base.unwrap_or(target.body));
                let hex = target.reference.id.hex();
                (
                    object,
                    ElementName(format!(
                        "?{}{}",
                        target.kind().word(),
                        &hex[..12.min(hex.len())]
                    )),
                )
            })
        }
        LinkSource::Curve { sketch, tag } | LinkSource::Point { sketch, tag, .. } => {
            let at = match d.model.doc.get(*sketch).map(|o| &o.data) {
                Some(Feature::Sketch(s)) => s.tags.iter().position(|t| t == tag),
                _ => None,
            };
            let prefix = match &link.source {
                LinkSource::Point { at: 0, .. } => "Start",
                LinkSource::Point { .. } => "End",
                _ => "Geo",
            };
            let element = match at {
                Some(i) if !lost => format!("{prefix}{i}"),
                _ => format!("?{prefix}{tag}"),
            };
            (d.name_of(*sketch), ElementName(element))
        }
        // a plane, an axis or a point is named whole
        LinkSource::Standard { which } => (
            ObjectName::from(crate::refgeom::standard_name(*which)),
            ElementName::default(),
        ),
        LinkSource::Datum { datum } => (d.name_of(*datum), ElementName::default()),
    }
}

/// Each external's link as the protocol says it (`external_links`, one
/// entry per external, in id order): its element now, how it comes in,
/// and whether it is missing (`missing`, per link, its build's).
pub(crate) fn links_named(d: &Doc, s: &Sketch, missing: Option<&[bool]>) -> Vec<ExternalLink> {
    links_named_with(d, s, missing, &mut Throughs::default())
}

fn links_named_with<'a>(
    d: &'a Doc,
    s: &Sketch,
    missing: Option<&[bool]>,
    throughs: &mut Throughs<'a>,
) -> Vec<ExternalLink> {
    let mut out = vec![];
    for (k, l) in s.links.iter().enumerate() {
        let lost = missing.and_then(|m| m.get(k)).copied().unwrap_or(false);
        let (object, element) = link_name(d, throughs, l, lost);
        for _ in 0..l.outputs {
            out.push(ExternalLink {
                object: object.clone(),
                element: element.clone(),
                mode: l.mode,
                missing: lost,
            });
        }
    }
    out
}

/// `state` as the protocol sends it for sketch `id` (`s` its links): its
/// links named, each missing one said.
pub(crate) fn named(d: &Doc, id: ObjectId, s: &Sketch, state: SketchState) -> SketchState {
    named_with(d, id, s, state, &mut Throughs::default())
}

fn named_with<'a>(
    d: &'a Doc,
    id: ObjectId,
    s: &Sketch,
    mut state: SketchState,
    throughs: &mut Throughs<'a>,
) -> SketchState {
    let missing = d
        .results
        .ok(id)
        .and_then(|b| b.placed())
        .map(|p| p.missing.clone());
    state.external_links = links_named_with(d, s, missing.as_deref(), throughs);
    state
}

/// What `sketch.get` gives: the state as it is now, its links named, and
/// its plane.
pub(crate) fn read(d: &Doc, id: ObjectId) -> Option<(SketchState, Plane)> {
    read_with(d, id, &mut Throughs::default())
}

/// [`read`], the folds its links are named on shared with other reads.
pub(crate) fn read_with<'a>(
    d: &'a Doc,
    id: ObjectId,
    throughs: &mut Throughs<'a>,
) -> Option<(SketchState, Plane)> {
    let s = current(d, id)?;
    let state = named_with(d, id, &s, s.state.clone(), throughs);
    Some((state, s.plane))
}

// ------------------------------------------------------------- linking

/// The id of external `k` (0-based).
fn external_id(k: usize) -> GeoId {
    GeoId(-3 - k as i32)
}

/// Where each link's externals start.
fn starts(s: &Sketch) -> Vec<usize> {
    let mut at = 0usize;
    s.links
        .iter()
        .map(|l| {
            let here = at;
            at += l.outputs as usize;
            here
        })
        .collect()
}

/// A link's externals, by id.
fn ids_of(s: &Sketch, link: usize) -> Vec<GeoId> {
    let start = starts(s)[link];
    (start..start + s.links[link].outputs as usize)
        .map(external_id)
        .collect()
}

/// Whether two sources are one element.
fn same_source(a: &LinkSource, b: &LinkSource) -> bool {
    a.same(b)
}

/// The link already bringing `source` in `mode`'s way, if there is one: an
/// element is not linked twice.
fn linked(s: &Sketch, source: &LinkSource, mode: ExternalMode) -> Option<usize> {
    s.links.iter().position(|l| {
        same_source(&l.source, source)
            && match mode {
                ExternalMode::Intersection => l.mode != ExternalMode::Projection,
                _ => l.mode != ExternalMode::Intersection,
            }
    })
}

/// A sketch by its name, when `object` is one.
fn sketch_named(d: &Doc, object: &ObjectName) -> Option<ObjectId> {
    let o = d.model.doc.by_name(object.as_str())?;
    o.data.is_sketch().then_some(o.id)
}

/// Whether `a` comes before `b` in the timeline.
fn comes_before(d: &Doc, a: ObjectId, b: ObjectId) -> bool {
    let order = d.model.doc.order();
    match (
        order.iter().position(|o| *o == a),
        order.iter().position(|o| *o == b),
    ) {
        (Some(x), Some(y)) => x < y,
        _ => false,
    }
}

/// Another sketch's curve or point as the protocol names it (`GeoN`,
/// `StartN`, `EndN`; `EdgeN` and `VertexN` of its shape too), by its tag.
fn sketch_source(d: &Doc, other: ObjectId, element: &ElementName) -> Result<LinkSource, RpcError> {
    let Some(s) = current(d, other) else {
        return Err(refuse(words::THAT_SKETCH_IS_GONE));
    };
    let e = element.as_str();
    let gone = || refuse(words::THAT_IS_NO_LONGER_IN_ITS);
    let number = |prefix: &str| {
        e.strip_prefix(prefix)
            .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|n| n.parse::<usize>().ok())
    };
    let tag = |n: usize| s.tags.get(n).copied().ok_or_else(gone);
    if let Some(n) = number("Geo") {
        return Ok(LinkSource::Curve {
            sketch: other,
            tag: tag(n)?,
        });
    }
    for (prefix, at) in [("Start", 0u8), ("End", 1)] {
        if let Some(n) = number(prefix) {
            return Ok(LinkSource::Point {
                sketch: other,
                tag: tag(n)?,
                at,
            });
        }
    }
    // its shape's own names: an edge is a curve's (by its id, which its
    // tag makes), a vertex a curve's end where it is
    let wires = d.results.ok(other).and_then(|b| b.wires().cloned());
    if let (Some(n), Some(w)) = (number("Edge"), &wires) {
        let id = w.edges.get(n.wrapping_sub(1)).ok_or_else(gone)?.id;
        let tag = s
            .tags
            .iter()
            .copied()
            .find(|t| {
                cad_topo::IdHasher::new("sketch.edge")
                    .number(other.0)
                    .number(*t)
                    .finish()
                    == id
            })
            .ok_or_else(gone)?;
        return Ok(LinkSource::Curve { sketch: other, tag });
    }
    if let (Some(n), Some(w)) = (number("Vertex"), &wires) {
        let p = *w
            .topology
            .vertices
            .get(n.wrapping_sub(1))
            .ok_or_else(gone)?;
        for (i, t) in s.tags.iter().enumerate() {
            // nor a round absorbed into the corner there: a curve that ends
            // there is the one to follow
            if s.state.geometry[i].construction || s.state.geometry[i].geometry.is_dot() {
                continue;
            }
            for at in [0u8, 1] {
                if let Some(q) = placed::sketch_point(&s, *t, at)
                    && (0..3).all(|k| (p[k] - q[k]).abs() < 1e-7)
                {
                    return Ok(LinkSource::Point {
                        sketch: other,
                        tag: *t,
                        at,
                    });
                }
            }
        }
        return Err(gone());
    }
    Err(refuse(words::PICK_A_CURVE_OR_A_POINT))
}

/// A plane, an axis or a point named whole, as a link takes it: one of the
/// part's own, or one made before sketch `id` (refused when made after it,
/// as another sketch is); `None` when `object` is no datum.
fn datum_source(
    d: &Doc,
    id: ObjectId,
    object: &ObjectName,
) -> Result<Option<LinkSource>, RpcError> {
    if let Some(which) = crate::refgeom::standard_named(object.as_str()) {
        return Ok(Some(LinkSource::Standard { which }));
    }
    let Some(o) = d.model.doc.by_name(object.as_str()) else {
        return Ok(None);
    };
    if !matches!(o.data, Feature::Datum(_)) {
        return Ok(None);
    }
    if !comes_before(d, o.id, id) {
        return Err(refuse(words::other_is_made_after_this_sketch(
            d.label_of(o.id),
        )));
    }
    Ok(Some(LinkSource::Datum { datum: o.id }))
}

/// What linking `object`'s `element` into sketch `id` takes, one source a
/// link: a body's vertex or edge, a face's edges (projected) or the face
/// (crossed), another sketch's curve or point. Refused for what comes after
/// the sketch.
fn sources_of(
    d: &Doc,
    id: ObjectId,
    object: &ObjectName,
    element: &ElementName,
    mode: ExternalMode,
) -> Result<Vec<LinkSource>, RpcError> {
    // one of the part's own planes, axes or its origin, or one made before
    // the sketch
    if element.as_str().is_empty()
        && let Some(source) = datum_source(d, id, object)?
    {
        return Ok(vec![source]);
    }
    if let Some(other) = sketch_named(d, object) {
        if other == id {
            return Err(refuse(words::A_SKETCH_CANNOT_REFER_TO_ITSELF));
        }
        if !comes_before(d, other, id) {
            return Err(refuse(words::other_is_made_after_this_sketch(
                d.label_of(other),
            )));
        }
        return Ok(vec![sketch_source(d, other, element)?]);
    }
    let target = target_named(d, object, element)?;
    let (body, index) = found_before(d, Some(id), &target)?;
    let on = |kind: Kind, i: u32| -> Result<LinkSource, RpcError> {
        Ok(LinkSource::Element {
            target: Target {
                body: body.id,
                reference: Reference::to(&body.shape, kind, i)
                    .ok_or_else(|| refuse(words::THAT_IS_NOT_ON_THE_PART))?,
            },
            base: Some(body.changed_by),
        })
    };
    match (target.kind(), mode) {
        // a face projects by its edges, each a link (seams left out: they
        // are no edge anyone sees)
        (Kind::Face, ExternalMode::Projection) => {
            let seams = cad_occt::sketch::seam_edges(&body.shape.shape).unwrap_or_default();
            body.shape
                .topology
                .edges_of_face(index)
                .iter()
                .filter(|e| {
                    !seams.contains(e) && !body.shape.topology.edges[**e as usize - 1].degenerated
                })
                .map(|e| on(Kind::Edge, *e))
                .collect()
        }
        (kind, _) => Ok(vec![on(kind, index)?]),
    }
}

/// Reads for a link's geometry: what the engine built.
fn reader(d: &Doc) -> impl Fn(ObjectId) -> Option<Arc<Built>> + '_ {
    move |o| d.results.ok(o).cloned()
}

/// Links each source into `work` in `mode`'s way ([`link_one`]): each link's
/// externals, by id. Refused where one brings nothing in (an intersection
/// that does not cross).
fn link(
    d: &Doc,
    work: &mut Sketch,
    sources: Vec<LinkSource>,
    mode: ExternalMode,
    what: &str,
) -> Result<Vec<Vec<GeoId>>, RpcError> {
    sources
        .into_iter()
        .map(|source| link_one(d, work, source, mode, what))
        .collect()
}

/// Links one source into `work` in `mode`'s way (one already linked so is not
/// linked again): its externals, by id. Refused where it brings nothing in.
fn link_one(
    d: &Doc,
    work: &mut Sketch,
    source: LinkSource,
    mode: ExternalMode,
    what: &str,
) -> Result<Vec<GeoId>, RpcError> {
    if let Some(k) = linked(work, &source, mode) {
        return Ok(ids_of(work, k));
    }
    link_new(d, work, source, mode, what)
}

/// [`link_one`] for a source known not to be linked yet.
fn link_new(
    d: &Doc,
    work: &mut Sketch,
    source: LinkSource,
    mode: ExternalMode,
    what: &str,
) -> Result<Vec<GeoId>, RpcError> {
    let read = reader(d);
    let sketch_of = |o: ObjectId| current(d, o);
    let made = ModelLink {
        source,
        mode,
        outputs: 0,
    };
    let first = work.state.external.len();
    // a 3D sketch takes what it links where it is
    if work.state.space.is_some() {
        let shapes = match placed::link_space(&made, &read, &sketch_of) {
            Ok(g) if !g.is_empty() => g,
            _ => return Err(refuse(words::that_what_gives_nothing_in_the(what))),
        };
        for (k, shape) in shapes.iter().enumerate() {
            work.state.external.push(GeometryItem {
                id: external_id(first + k),
                geometry: shape.top(),
                construction: true,
            });
        }
        let n = shapes.len();
        if let Some(space) = work.state.space.as_deref_mut() {
            space.external.extend(shapes);
        }
        work.links.push(ModelLink {
            outputs: n as u32,
            ..made
        });
        return Ok((first..first + n).map(external_id).collect());
    }
    // a plane parallel to the sketch: said so, not as nothing given
    if let Some(Some(datum)) = made.source.datum(&read)
        && let cad_sketch::datum::Datum::Plane { .. } = datum
        && placed::link_geometry(&made, &work.plane, &read, &sketch_of).is_err()
    {
        return Err(refuse(words::THAT_PLANE_IS_PARALLEL_TO));
    }
    let geos = match placed::link_geometry(&made, &work.plane, &read, &sketch_of) {
        Ok(g) if !g.is_empty() => g,
        Ok(_) | Err(Loss::Gone) if mode == ExternalMode::Projection => {
            return Err(refuse(words::that_what_gives_nothing_in_the(what)));
        }
        _ => {
            return Err(refuse(words::that_what_does_not_cross_the(what)));
        }
    };
    let n = geos.len();
    for (k, geometry) in geos.into_iter().enumerate() {
        work.state.external.push(GeometryItem {
            id: external_id(first + k),
            geometry,
            construction: true,
        });
    }
    work.links.push(ModelLink {
        outputs: n as u32,
        ..made
    });
    Ok((first..first + n).map(external_id).collect())
}

/// The bodies `object` names whole, as they are before sketch `id`: one by its
/// name (`Body::name`) or its lasting id (`Body::id`), every body a feature
/// last changed by that feature's, or the part's every one ([`PART`]). A body
/// apart from others its feature made has a name of its own, no object's: looked
/// for by the feature's alone, one body of an Import was never found. Refused where the sketch comes before it.
fn bodies_whole<'a>(
    d: &Doc,
    before: &PartBodies<'a>,
    object: &ObjectName,
) -> Result<Vec<&'a Body>, RpcError> {
    if object.as_str() == PART {
        return Ok(before.iter().collect());
    }
    let doc = &d.model.doc;
    let names = crate::part::body_names(doc, before);
    if let Some((body, _)) = before
        .iter()
        .zip(&names)
        .find(|(b, name)| *name == object || crate::part::body_id_name(doc, b.id) == *object)
    {
        return Ok(vec![body]);
    }
    let found: Vec<&Body> = before
        .iter()
        .filter(|b| d.name_of(b.changed_by) == *object)
        .collect();
    if found.is_empty() {
        // a body's own name is no object's: said as the body it is
        let label = match d.object_id(object) {
            Ok(id) => d.label_of(id),
            Err(e) => d
                .bodies(Upto::Bar)
                .iter()
                .find(|b| crate::part::body_id_name(doc, b.id) == *object)
                .map(|b| crate::bodies::label(d, b))
                .ok_or(e)?,
        };
        return Err(refuse(words::object_is_made_after_this_sketch(&label)));
    }
    Ok(found)
}

/// Every edge of the bodies `object` names whole, each a source to link, as
/// [`sources_of`] takes a face's: no seam, nothing degenerate.
fn edges_whole(d: &Doc, id: ObjectId, object: &ObjectName) -> Result<Vec<LinkSource>, RpcError> {
    let before = bodies_before(d, Some(id));
    let mut out = vec![];
    for body in bodies_whole(d, &before, object)? {
        let seams = cad_occt::sketch::seam_edges(&body.shape.shape).unwrap_or_default();
        let seams: HashSet<u32> = seams.into_iter().collect();
        for (i, edge) in body.shape.topology.edges.iter().enumerate() {
            let i = i as u32 + 1;
            if edge.degenerated || seams.contains(&i) {
                continue;
            }
            out.push(LinkSource::Element {
                target: Target {
                    body: body.id,
                    reference: Reference::to(&body.shape, Kind::Edge, i)
                        .ok_or_else(|| refuse(words::THAT_IS_NOT_ON_THE_PART))?,
                },
                base: Some(body.changed_by),
            });
        }
    }
    Ok(out)
}

/// Project Geometry on `object`'s `element`, or on a body or the part whole
/// (`element` empty): each edge, vertex, curve or point linked,
/// and the sketch's own construction geometry on top of it, held to it.
///
/// One that gives nothing is left out where there are others, as one that does
/// not cross is of Intersection Curve: of a face, a body or a part everything
/// that can be seen in the sketch comes in, never none of it for one edge.
/// Where nothing does, the refusal to give if nothing of the batch's does.
///
/// No copy is made over a curve drawn already (`drawn`, in step with the
/// sketch's construction geometry): an element projected again (its link
/// reused), or one whose image another's copy draws (a face's edge and the
/// one behind it, seen edge on), which a chain would run round twice. Of a body whole, an edge seen end-on gives no point where
/// a curve of it ends: every upright edge of a part would put one on a corner.
#[allow(clippy::too_many_arguments)]
fn project(
    d: &Doc,
    id: ObjectId,
    work: &mut Sketch,
    object: &ObjectName,
    element: &ElementName,
    drawn: &mut Drawn,
    new_geometry: &mut Vec<GeoId>,
    held: &mut Vec<ConstraintId>,
    ctx: &mut ops::Ctx<'_>,
) -> Result<Option<RpcError>, RpcError> {
    let whole = element.as_str().is_empty()
        && sketch_named(d, object).is_none()
        && datum_source(d, id, object)?.is_none();
    let sources = if whole {
        edges_whole(d, id, object)?
    } else {
        sources_of(d, id, object, element, ExternalMode::Projection)?
    };
    // a whole part's edges are looked up among a whole part's links: by a
    // key of what `LinkSource::same` compares, not one by one
    let there: HashMap<_, usize> = if whole {
        (work.links.iter().enumerate())
            .filter(|(_, l)| l.mode != ExternalMode::Intersection)
            .filter_map(|(k, l)| Some((edge_key(&l.source)?, k)))
            .collect()
    } else {
        HashMap::new()
    };
    let at = starts(work);
    let what = if whole { "body" } else { what_of(element) };
    let mut linked_ids: Vec<(LinkSource, GeoId)> = vec![];
    let mut refused_with = None;
    for source in sources {
        let ids = if whole {
            match edge_key(&source).and_then(|k| there.get(&k)) {
                Some(&k) => {
                    let n = work.links[k].outputs as usize;
                    Ok((at[k]..at[k] + n).map(external_id).collect())
                }
                None => link_new(d, work, source.clone(), ExternalMode::Projection, what),
            }
        } else {
            link_one(d, work, source.clone(), ExternalMode::Projection, what)
        };
        match ids {
            Ok(ids) => linked_ids.extend(ids.into_iter().map(|g| (source.clone(), g))),
            Err(e) => refused_with = refused_with.or(Some(e)),
        }
    }
    if linked_ids.is_empty() {
        return Ok(Some(refused_with.unwrap_or_else(|| {
            refuse(words::that_element_gives_nothing_in_the(what))
        })));
    }
    let external = |work: &Sketch, ext: GeoId| {
        let g = work.state.external.get((-3 - ext.0) as usize);
        g.map(|g| g.geometry.clone())
    };
    if whole {
        // the curves first, so the points know where they end
        linked_ids
            .sort_by_key(|(_, ext)| external(work, *ext).is_some_and(|g| dot_of(&g).is_some()));
    }
    for (source, ext) in linked_ids {
        let Some(g) = external(work, ext) else {
            continue;
        };
        let on_an_end = whole && dot_of(&g).is_some_and(|at| drawn.ends_at(at));
        if on_an_end || drawn.has(&g) {
            continue;
        }
        let by = ellipse_held_by(d, id, work, &source, ext)?;
        let before = work.state.geometry.len();
        copy_held_by(work, ext, true, by, new_geometry, held, ctx)?;
        // its own geometry and what came with it (an ellipse's axes)
        for item in &work.state.geometry[before..] {
            if item.construction {
                drawn.add(&item.geometry);
            }
        }
    }
    Ok(None)
}

/// Where an edge seen end-on is: a point, or the line of a fraction of a
/// micrometre OCCT makes of a straight freeform one.
fn dot_of(g: &Geometry) -> Option<[f64; 2]> {
    match g {
        Geometry::Point { at } => Some(*at),
        Geometry::Line { start, end } => {
            ((end[0] - start[0]).hypot(end[1] - start[1]) < 1e-6).then_some(*start)
        }
        _ => None,
    }
}

/// What tells a body's element linked from another ([`LinkSource::same`]).
fn edge_key(source: &LinkSource) -> Option<(ObjectId, Kind, cad_topo::ElementId)> {
    match source {
        LinkSource::Element { target, .. } => {
            Some((target.body, target.kind(), target.reference.id))
        }
        _ => None,
    }
}

/// The word a pick is said by.
fn what_of(element: &ElementName) -> &'static str {
    let e = element.as_str();
    if e.starts_with("Face") {
        "face"
    } else if e.starts_with("Edge") {
        "edge"
    } else if e.starts_with("Vertex") {
        "vertex"
    } else if e.starts_with("Geo") {
        "curve"
    } else if e.starts_with("Start") || e.starts_with("End") {
        "point"
    } else {
        "item"
    }
}

/// Unlinks link `k` with its externals: those after it renumber, and the
/// relations on its own go (what was held to them stays where it is).
pub(crate) fn unlink(work: &mut Sketch, k: usize) {
    let start = starts(work)[k];
    let n = work.links[k].outputs as usize;
    work.links.remove(k);
    work.state.external.drain(start..start + n);
    if let Some(space) = work.state.space.as_deref_mut() {
        space.external.drain(start..start + n);
    }
    for (j, g) in work.state.external.iter_mut().enumerate() {
        g.id = external_id(j);
    }
    let gone = |g: GeoId| g.is_external() && (start..start + n).contains(&((-3 - g.0) as usize));
    work.state.constraints.retain(|c| {
        ![Some(c.first), c.second, c.third]
            .iter()
            .flatten()
            .any(|r| gone(r.geo))
    });
    let shift = |r: &mut GeoRef| {
        if r.geo.is_external() && (-3 - r.geo.0) as usize >= start + n {
            r.geo.0 += n as i32;
        }
    };
    for c in &mut work.state.constraints {
        shift(&mut c.first);
        c.second.as_mut().map(shift);
        c.third.as_mut().map(shift);
    }
    ops::renumber(&mut work.state);
}

// --------------------------------------------- copies held to the model

fn edge(geo: GeoId) -> GeoRef {
    GeoRef {
        geo,
        pos: PointPos::None,
    }
}

fn at(geo: GeoId, pos: PointPos) -> GeoRef {
    GeoRef { geo, pos }
}

fn relation(kind: ConstraintKind, first: GeoRef, second: GeoRef, value: Option<f64>) -> SketchOp {
    SketchOp::AddConstraint {
        kind,
        first,
        second: Some(second),
        third: None,
        value,
        driving: true,
        picked_first: None,
    }
}

/// The relations that hold `copy` (the sketch's own) on external `ext`, a
/// copy of its geometry, so it is fully defined and follows the model (the
/// older engine's `_copy_locked` and `_copy_held`): a point by itself, a
/// line by its ends, a circle by its centre and radius, an arc by its ends
/// and its centre along the chord's bisector (`DistanceX` or `DistanceY`
/// 0), a B-spline by Equal (every control point and weight), an ellipse by
/// its centre and its radii, an elliptical arc by those and its ends
/// ([`arc_ends`]); both take the way they face from their major axis
/// ([`copy_held_by`]).
fn holds(copy: GeoId, ext: GeoId, g: &Geometry) -> Vec<SketchOp> {
    use ConstraintKind as K;
    use PointPos as P;
    let along = |a: [f64; 2], b: [f64; 2]| {
        if (b[1] - a[1]).abs() >= (b[0] - a[0]).abs() {
            K::DistanceX
        } else {
            K::DistanceY
        }
    };
    match g {
        Geometry::Point { .. } => vec![relation(
            K::Coincident,
            at(copy, P::Start),
            at(ext, P::Start),
            None,
        )],
        Geometry::Line { .. } => vec![
            relation(K::Coincident, at(copy, P::Start), at(ext, P::Start), None),
            relation(K::Coincident, at(copy, P::End), at(ext, P::End), None),
        ],
        Geometry::Circle { .. } => vec![
            relation(K::Coincident, at(copy, P::Mid), at(ext, P::Mid), None),
            relation(K::Equal, edge(copy), edge(ext), None),
        ],
        Geometry::Arc { .. } => {
            let a = cad_sketch::geometry::point_of(g, P::Start).unwrap_or_default();
            let b = cad_sketch::geometry::point_of(g, P::End).unwrap_or_default();
            vec![
                relation(K::Coincident, at(copy, P::Start), at(ext, P::Start), None),
                relation(K::Coincident, at(copy, P::End), at(ext, P::End), None),
                relation(along(a, b), at(copy, P::Mid), at(ext, P::Mid), Some(0.0)),
            ]
        }
        Geometry::BSpline { .. } => vec![relation(K::Equal, edge(copy), edge(ext), None)],
        // its centre and its radii; the way it faces is its major axis's to
        // hold ([`copy_held_by`])
        Geometry::Ellipse { .. } => vec![
            relation(K::Coincident, at(copy, P::Mid), at(ext, P::Mid), None),
            relation(K::Equal, edge(copy), edge(ext), None),
        ],
        Geometry::EllipticalArc { .. } => {
            let mut v = vec![
                relation(K::Coincident, at(copy, P::Mid), at(ext, P::Mid), None),
                relation(K::Equal, edge(copy), edge(ext), None),
            ];
            v.extend(arc_ends(copy, ext, g));
            v
        }
    }
}

/// An elliptical arc's two ends each held along the way the curve runs there
/// (`DistanceX` or `DistanceY` 0, the one it runs along more): one freedom an
/// end, the rest of it the ellipse's. A coincident end holds nothing more
/// where the arc ends on an axis (half and quarter circles seen aslant): there
/// a turn moves the end the same way as the arc running on does, so the copy
/// was free to turn about its centre.
fn arc_ends(copy: GeoId, ext: GeoId, g: &Geometry) -> Vec<SketchOp> {
    let Geometry::EllipticalArc {
        major_radius: a,
        minor_radius: b,
        angle,
        start_angle,
        end_angle,
        ..
    } = g
    else {
        return vec![];
    };
    let (c, s) = (angle.cos(), angle.sin());
    [(PointPos::Start, start_angle), (PointPos::End, end_angle)]
        .into_iter()
        .map(|(pos, t)| {
            // the way it runs there, in the sketch
            let (u, v) = (-a * t.sin(), b * t.cos());
            let way = [u * c - v * s, u * s + v * c];
            let kind = if way[0].abs() >= way[1].abs() {
                ConstraintKind::DistanceX
            } else {
                ConstraintKind::DistanceY
            };
            relation(kind, at(copy, pos), at(ext, pos), Some(0.0))
        })
        .collect()
}

// ------------------------------------------------------- the ops, applied

/// `pending_external(j)` in `r` as the external the batch's `j`-th
/// add_external linked.
fn pending(r: &mut GeoRef, linked: &[GeoId]) -> Result<(), RpcError> {
    if let Some(j) = r.geo.as_pending_external() {
        r.geo = *linked
            .get(j)
            .ok_or_else(|| refuse(words::pending_external_j_does_not_exist(j)))?;
    }
    Ok(())
}

/// What a batch of ops does to part sketch `id` (`work`, the sketch as it
/// is now), all or nothing: the ops that link the model done here, the
/// rest as `cad_sketch::ops` does them, a dimension bound to the
/// part's variables taking what its expression comes to with `vars`.
pub(crate) fn apply_ops(
    d: &Doc,
    id: ObjectId,
    s: &mut Sketch,
    batch: Vec<SketchOp>,
    vars: &Variables,
) -> Result<Added, RpcError> {
    let mut work = s.clone();
    let mut next = work.next_tag;
    let mut tags = work.tags.clone();
    let mut mint = || {
        let t = next;
        next += 1;
        t
    };
    let mut journal = ops::Tags {
        tags: &mut tags,
        mint: &mut mint,
    };
    let mut expr = |state: &mut SketchState, c: ConstraintId, text: Option<String>| {
        expression(state, c, text, vars)
    };
    let mut ctx = ops::Ctx {
        journal: &mut journal,
        expression: &mut expr,
        links: ops::Refusal::NotBuilt(words::THAT_CHANGE_TO_A_SKETCH_IS.into()),
        picked: vec![],
        plane: None,
    };
    let mut new_geometry: Vec<GeoId> = vec![];
    let mut new_constraints: Vec<ConstraintId> = vec![];
    // the externals the batch's add_external ops linked, in order
    let mut linked_ids: Vec<GeoId> = vec![];
    // what a copy's relations add is no relation of the batch's own
    let mut held: Vec<ConstraintId> = vec![];
    // the construction curves drawn, for the batch's Project ops: read once
    // for as many as come one after another
    let mut drawn: Option<Drawn> = None;
    // whether any of the batch's Project and Intersect ops gave anything, and
    // why the first that did not gave nothing: of several faces or bodies
    // picked, one that gives nothing (a whole sphere's face, a body off the
    // plane) is left out, and refused only where none gives anything
    let mut gave = false;
    let mut gave_nothing: Option<RpcError> = None;
    for op in batch {
        if !matches!(op, SketchOp::Project { .. }) {
            drawn = None;
        }
        match op {
            SketchOp::AddExternal { object, element } => {
                // a 3D sketch holds to a face itself, not to its edges
                let as_is = if work.state.space.is_some() {
                    ExternalMode::Both
                } else {
                    ExternalMode::Projection
                };
                let sources = sources_of(d, id, &object, &element, as_is)?;
                let ids = link(
                    d,
                    &mut work,
                    sources,
                    ExternalMode::Projection,
                    what_of(&element),
                )?;
                linked_ids.push(
                    ids.first()
                        .and_then(|v| v.first())
                        .copied()
                        .ok_or_else(|| {
                            refuse(words::that_element_gives_nothing_in_the(what_of(&element)))
                        })?,
                );
            }
            SketchOp::Project { object, element } => {
                let drawn = drawn.get_or_insert_with(|| {
                    let construction = work.state.geometry.iter().filter(|g| g.construction);
                    Drawn::of(construction.map(|g| &g.geometry), 1e-6)
                });
                let none = project(
                    d,
                    id,
                    &mut work,
                    &object,
                    &element,
                    drawn,
                    &mut new_geometry,
                    &mut held,
                    &mut ctx,
                )?;
                gave |= none.is_none();
                gave_nothing = gave_nothing.or(none);
            }
            SketchOp::Intersect { object, element } => {
                let ids = match intersect(d, id, &mut work, &object, &element)? {
                    Ok(ids) => ids,
                    Err(none) => {
                        gave_nothing = gave_nothing.or(Some(none));
                        continue;
                    }
                };
                gave = true;
                for ext in ids {
                    copy_held(
                        &mut work,
                        ext,
                        false,
                        &mut new_geometry,
                        &mut held,
                        &mut ctx,
                    )?;
                }
            }
            SketchOp::Pierce {
                point,
                object,
                element,
            } => {
                let c = pierce(
                    d,
                    id,
                    &mut work,
                    point,
                    &object,
                    &element,
                    &new_geometry,
                    &mut held,
                    &mut ctx,
                )?;
                new_constraints.push(c);
            }
            SketchOp::DeleteExternal { geo } => {
                if !geo.is_external() || (-3 - geo.0) as usize >= work.state.external.len() {
                    return Err(refuse(words::external_geo_does_not_exist(geo.0)));
                }
                let k = (-3 - geo.0) as usize;
                let link = starts(&work)
                    .iter()
                    .rposition(|s| *s <= k)
                    .ok_or_else(|| refuse(words::THAT_EXTERNAL_IS_LINKED_TO_NOTHING))?;
                unlink(&mut work, link);
            }
            SketchOp::Restore {
                geometry,
                mut constraints,
                external: Some(wanted),
                space,
                entities,
                templates,
            } => {
                restore_links(d, id, &mut work, &wanted, &mut constraints)?;
                ops::apply_one(
                    &mut work.state,
                    SketchOp::Restore {
                        geometry,
                        constraints,
                        external: None,
                        space,
                        entities,
                        templates,
                    },
                    &mut new_geometry,
                    &mut new_constraints,
                    &mut ctx,
                )
                .map_err(refused)?;
            }
            mut other => {
                match &mut other {
                    SketchOp::AddConstraint {
                        first,
                        second,
                        third,
                        ..
                    } => {
                        pending(first, &linked_ids)?;
                        if let Some(r) = second {
                            pending(r, &linked_ids)?;
                        }
                        if let Some(r) = third {
                            pending(r, &linked_ids)?;
                        }
                    }
                    SketchOp::HoldMirror { axis, .. } => {
                        let mut r = edge(*axis);
                        pending(&mut r, &linked_ids)?;
                        *axis = r.geo;
                    }
                    _ => {}
                }
                ops::apply_one(
                    &mut work.state,
                    other,
                    &mut new_geometry,
                    &mut new_constraints,
                    &mut ctx,
                )
                .map_err(refused)?;
            }
        }
    }
    if let Some(none) = gave_nothing.filter(|_| !gave) {
        return Err(none);
    }
    if ops::drop_unheld(
        &mut work.state,
        ctx.journal,
        &mut new_geometry,
        &mut new_constraints,
    ) {
        ctx.picked.clear();
    }
    let picked = std::mem::take(&mut ctx.picked);
    drop(ctx);
    work.tags = tags;
    work.next_tag = next;
    *s = work;
    Ok((new_geometry, new_constraints, picked))
}

/// The sketch's own geometry on top of external `ext`, held to it
/// (Project Geometry's construction, Intersection Curve's profile).
fn copy_held(
    work: &mut Sketch,
    ext: GeoId,
    construction: bool,
    new_geometry: &mut Vec<GeoId>,
    held: &mut Vec<ConstraintId>,
    ctx: &mut ops::Ctx<'_>,
) -> Result<(), RpcError> {
    copy_held_by(
        work,
        ext,
        construction,
        HeldBy::Itself,
        new_geometry,
        held,
        ctx,
    )
}

/// What a projected ellipse's copy is held to besides the external it
/// copies: the axes of another sketch's ellipse, linked too, or the vertex
/// a body's ellipse closes at where its major axis ends, linked too (the
/// older engine's `_source_axes`, `_seam_vertex`); else the external alone.
#[derive(Clone, Copy, Debug, PartialEq)]
enum HeldBy {
    Itself,
    Axes { major: GeoId, minor: GeoId },
    Seam(GeoId),
}

/// For external `ext` (just linked from `source`), an ellipse or an arc
/// of one, what else its copy is to be held to, linked now: another
/// sketch's ellipse's axes (an Ellipse tool's always come with it), or
/// for a body's whole ellipse the vertex it closes at, where its major
/// axis ends. Anything else holds by the external itself.
fn ellipse_held_by(
    d: &Doc,
    id: ObjectId,
    work: &mut Sketch,
    source: &LinkSource,
    ext: GeoId,
) -> Result<HeldBy, RpcError> {
    let Some(g) = work
        .state
        .external
        .get((-3 - ext.0) as usize)
        .map(|g| g.geometry.clone())
    else {
        return Ok(HeldBy::Itself);
    };
    let Some((frame, _, _)) = cad_sketch::ellipse::Frame::of(&g) else {
        return Ok(HeldBy::Itself);
    };
    match source {
        LinkSource::Curve { sketch, tag } => {
            let Some(other) = current(d, *sketch) else {
                return Ok(HeldBy::Itself);
            };
            let Some(i) = other.tags.iter().position(|t| t == tag) else {
                return Ok(HeldBy::Itself);
            };
            // its axes: the lines held to it as its own (the longer the
            // major)
            let mut lines: Vec<(usize, f64)> = other
                .state
                .constraints
                .iter()
                .filter(|c| {
                    c.kind == ConstraintKind::InternalAlignment
                        && c.second.map(|r| r.geo) == Some(GeoId(i as i32))
                        && c.first.pos == PointPos::None
                })
                .filter_map(|c| {
                    let k = usize::try_from(c.first.geo.0).ok()?;
                    match other.state.geometry.get(k)?.geometry {
                        Geometry::Line { start, end } => {
                            Some((k, (end[0] - start[0]).hypot(end[1] - start[1])))
                        }
                        _ => None,
                    }
                })
                .collect();
            if lines.len() != 2 {
                return Ok(HeldBy::Itself);
            }
            lines.sort_by(|a, b| b.1.total_cmp(&a.1));
            let sources = lines
                .iter()
                .map(|&(k, _)| LinkSource::Curve {
                    sketch: *sketch,
                    tag: other.tags[k],
                })
                .collect();
            let ids = link(d, work, sources, ExternalMode::Projection, "axis")?;
            let line = |k: usize| -> Option<GeoId> {
                let geo = *ids.get(k)?.first()?;
                let g = &work.state.external.get((-3 - geo.0) as usize)?.geometry;
                matches!(g, Geometry::Line { .. }).then_some(geo)
            };
            Ok(match (line(0), line(1)) {
                (Some(major), Some(minor)) => HeldBy::Axes { major, minor },
                _ => HeldBy::Itself,
            })
        }
        LinkSource::Element { target, .. } if matches!(g, Geometry::Ellipse { .. }) => {
            if target.kind() != Kind::Edge {
                return Ok(HeldBy::Itself);
            }
            let Ok((body, index)) = found_before(d, Some(id), target) else {
                return Ok(HeldBy::Itself);
            };
            let t = &body.shape.topology;
            let Some(edge) = t.edges.get(index as usize - 1) else {
                return Ok(HeldBy::Itself);
            };
            let v = edge.first_vertex;
            if v == 0 {
                return Ok(HeldBy::Itself);
            }
            let Some(p) = t.vertices.get(v as usize - 1) else {
                return Ok(HeldBy::Itself);
            };
            // where it is in the sketch: at an end of the major axis?
            let pl = &work.plane;
            let off = [
                p[0] - pl.origin[0],
                p[1] - pl.origin[1],
                p[2] - pl.origin[2],
            ];
            let along = |a: [f64; 3]| off[0] * a[0] + off[1] * a[1] + off[2] * a[2];
            let local = [along(pl.x_axis), along(pl.y_axis)];
            let (major, _, _) = frame.axes();
            if !major
                .iter()
                .any(|m| (m[0] - local[0]).hypot(m[1] - local[1]) <= 1e-7)
            {
                return Ok(HeldBy::Itself);
            }
            let Some(reference) = Reference::to(&body.shape, Kind::Vertex, v) else {
                return Ok(HeldBy::Itself);
            };
            let vertex = LinkSource::Element {
                target: Target {
                    body: target.body,
                    reference,
                },
                base: Some(body.changed_by),
            };
            let ids = link(d, work, vec![vertex], ExternalMode::Projection, "vertex")?;
            Ok(ids
                .first()
                .and_then(|v| v.first())
                .map_or(HeldBy::Itself, |&p| HeldBy::Seam(p)))
        }
        _ => Ok(HeldBy::Itself),
    }
}

/// [`copy_held`], held by what `by` says too: a copy of an ellipse or an
/// arc of one takes its axes and foci, as one drawn does (FreeCAD's
/// `exposeInternalGeometry`; the Ellipse tool's), and is held by them where
/// there is something to hold them to.
#[allow(clippy::too_many_arguments)]
fn copy_held_by(
    work: &mut Sketch,
    ext: GeoId,
    construction: bool,
    by: HeldBy,
    new_geometry: &mut Vec<GeoId>,
    held: &mut Vec<ConstraintId>,
    ctx: &mut ops::Ctx<'_>,
) -> Result<(), RpcError> {
    let Some(g) = work
        .state
        .external
        .get((-3 - ext.0) as usize)
        .map(|g| g.geometry.clone())
    else {
        return Err(refuse(words::THAT_EXTERNAL_IS_NOT_THERE));
    };
    ops::apply_one(
        &mut work.state,
        SketchOp::AddGeometry {
            geometry: g.clone(),
            construction,
        },
        new_geometry,
        held,
        ctx,
    )
    .map_err(refused)?;
    let copy = *new_geometry.last().expect("just added");
    let Some((frame, _, _)) = cad_sketch::ellipse::Frame::of(&g) else {
        for op in holds(copy, ext, &g) {
            ops::apply_one(&mut work.state, op, new_geometry, held, ctx).map_err(refused)?;
        }
        return Ok(());
    };
    // its axes and foci, its own (not the batch's new geometry: they come
    // with it)
    let (major, minor, foci) = frame.axes();
    let mut own: Vec<GeoId> = vec![];
    for (geometry, pos) in [
        (
            Geometry::Line {
                start: major[0],
                end: major[1],
            },
            PointPos::None,
        ),
        (
            Geometry::Line {
                start: minor[0],
                end: minor[1],
            },
            PointPos::None,
        ),
        (Geometry::Point { at: foci[0] }, PointPos::Start),
        (Geometry::Point { at: foci[1] }, PointPos::Start),
    ] {
        ops::apply_one(
            &mut work.state,
            SketchOp::AddGeometry {
                geometry,
                construction: true,
            },
            &mut own,
            held,
            ctx,
        )
        .map_err(refused)?;
        let geo = *own.last().expect("just added");
        ops::apply_one(
            &mut work.state,
            relation(
                ConstraintKind::InternalAlignment,
                at(geo, pos),
                edge(copy),
                None,
            ),
            &mut own,
            held,
            ctx,
        )
        .map_err(refused)?;
    }
    let (copy_major, copy_minor) = (own[0], own[1]);
    // the end of external line `line` nearer point `p`
    let nearer = |work: &Sketch, line: GeoId, p: [f64; 2]| -> PointPos {
        match work
            .state
            .external
            .get((-3 - line.0) as usize)
            .map(|g| &g.geometry)
        {
            Some(Geometry::Line { start, end })
                if (end[0] - p[0]).hypot(end[1] - p[1])
                    < (start[0] - p[0]).hypot(start[1] - p[1]) =>
            {
                PointPos::End
            }
            _ => PointPos::Start,
        }
    };
    let ops: Vec<SketchOp> = match by {
        HeldBy::Axes { major: m, minor: n } => {
            let mut v = vec![
                relation(
                    ConstraintKind::Coincident,
                    at(copy_major, PointPos::Start),
                    at(m, nearer(work, m, major[0])),
                    None,
                ),
                relation(
                    ConstraintKind::Coincident,
                    at(copy_major, PointPos::End),
                    at(m, nearer(work, m, major[1])),
                    None,
                ),
            ];
            v.push(relation(
                ConstraintKind::Equal,
                edge(copy_minor),
                edge(n),
                None,
            ));
            v.extend(arc_ends(copy, ext, &g));
            v
        }
        HeldBy::Seam(p) => {
            let seam = match work
                .state
                .external
                .get((-3 - p.0) as usize)
                .map(|g| &g.geometry)
            {
                Some(Geometry::Point { at }) => *at,
                _ => major[0],
            };
            let end = if (major[1][0] - seam[0]).hypot(major[1][1] - seam[1])
                < (major[0][0] - seam[0]).hypot(major[0][1] - seam[1])
            {
                PointPos::End
            } else {
                PointPos::Start
            };
            vec![
                relation(
                    ConstraintKind::Coincident,
                    at(copy, PointPos::Mid),
                    at(ext, PointPos::Mid),
                    None,
                ),
                relation(
                    ConstraintKind::Coincident,
                    at(copy_major, end),
                    at(p, PointPos::Start),
                    None,
                ),
                relation(
                    ConstraintKind::PointOnCurve,
                    at(copy_minor, PointPos::Start),
                    edge(ext),
                    None,
                ),
            ]
        }
        HeldBy::Itself => {
            let mut v = holds(copy, ext, &g);
            // the way it faces, its major axis's
            v.push(relation(
                ConstraintKind::Parallel,
                edge(copy),
                edge(ext),
                None,
            ));
            v
        }
    };
    for op in ops {
        ops::apply_one(&mut work.state, op, new_geometry, held, ctx).map_err(refused)?;
    }
    Ok(())
}

/// Intersection Curve's links: where face `element` of `object` crosses
/// the plane, or every face of a body (`element` empty; the part: every
/// body before the sketch) that does, faces in the plane left out. The
/// externals they give, or where none does, the refusal to give if nothing
/// of the batch's crosses.
fn intersect(
    d: &Doc,
    id: ObjectId,
    work: &mut Sketch,
    object: &ObjectName,
    element: &ElementName,
) -> Result<Result<Vec<GeoId>, RpcError>, RpcError> {
    if !element.as_str().is_empty() {
        if let Some(other) = sketch_named(d, object) {
            let _ = other;
            return Err(refuse(words::INTERSECTION_CURVE_TAKES_FACES_BODIES_AND));
        }
        let sources = sources_of(d, id, object, element, ExternalMode::Intersection)?;
        if !sources
            .iter()
            .all(|s| matches!(s, LinkSource::Element { target, .. } if target.kind() == Kind::Face))
        {
            return Err(refuse(words::INTERSECTION_CURVE_TAKES_FACES_BODIES_AND));
        }
        return Ok(link(d, work, sources, ExternalMode::Intersection, "face")
            .map(|ids| ids.into_iter().flatten().collect()));
    }
    let before = bodies_before(d, Some(id));
    let bodies = bodies_whole(d, &before, object)?;
    let named = bodies.first().map(|b| crate::bodies::label(d, b));
    let plane = work.plane;
    let n = plane.normal;
    let off = |p: [f64; 3]| {
        (p[0] - plane.origin[0]) * n[0]
            + (p[1] - plane.origin[1]) * n[1]
            + (p[2] - plane.origin[2]) * n[2]
    };
    let mut out = vec![];
    for body in bodies {
        let t = &body.shape.topology;
        for (i, f) in t.faces.iter().enumerate() {
            // in the plane: its edges are Project Geometry's
            let dot = f.direction[0] * n[0] + f.direction[1] * n[1] + f.direction[2] * n[2];
            if f.surface == 0 && (dot.abs() - 1.0).abs() < 1e-9 && off(f.location).abs() < 1e-7 {
                continue;
            }
            // not reaching it: every corner of its box on one side
            let corners = (0..8).map(|k| {
                [
                    if k & 1 == 0 { f.low[0] } else { f.high[0] },
                    if k & 2 == 0 { f.low[1] } else { f.high[1] },
                    if k & 4 == 0 { f.low[2] } else { f.high[2] },
                ]
            });
            let sides: Vec<f64> = corners.map(off).collect();
            if sides.iter().all(|s| *s > 1e-7) || sides.iter().all(|s| *s < -1e-7) {
                continue;
            }
            let source = LinkSource::Element {
                target: Target {
                    body: body.id,
                    reference: Reference::to(&body.shape, Kind::Face, i as u32 + 1)
                        .ok_or_else(|| refuse(words::THAT_FACE_IS_NOT_ON_THE))?,
                },
                base: Some(body.changed_by),
            };
            // a face that does not cross after all is left out
            if let Ok(ids) = link(d, work, vec![source], ExternalMode::Intersection, "face") {
                out.extend(ids.into_iter().flatten());
            }
        }
    }
    if out.is_empty() {
        return Ok(Err(refuse(if object.as_str() == PART {
            cad_words::Text::from(words::NOTHING_OF_THE_PART_CROSSES_THE)
        } else {
            words::object_does_not_cross_the_sketch(named.unwrap_or_default())
        })));
    }
    Ok(Ok(out))
}

/// Pierce: holds `point` where the edge crosses the plane, at the crossing
/// nearest it (the edge linked as an intersection, once). The relation's
/// id.
#[allow(clippy::too_many_arguments)]
fn pierce(
    d: &Doc,
    id: ObjectId,
    work: &mut Sketch,
    mut point: GeoRef,
    object: &ObjectName,
    element: &ElementName,
    new_geometry: &[GeoId],
    held: &mut Vec<ConstraintId>,
    ctx: &mut ops::Ctx<'_>,
) -> Result<ConstraintId, RpcError> {
    if let Some(index) = point.geo.as_pending_geo() {
        point.geo = *new_geometry
            .get(index)
            .ok_or_else(|| refuse(words::pending_geometry_index_does_not_exist(index)))?;
    }
    let sources = sources_of(d, id, object, element, ExternalMode::Intersection)?;
    let edge_like = sources.iter().all(|s| match s {
        LinkSource::Element { target, .. } => target.kind() == Kind::Edge,
        LinkSource::Curve { .. } => true,
        LinkSource::Point { .. } => false,
        // an axis pierces the plane at a point, as an edge does
        LinkSource::Standard { which } => which.kind() == cad_features::datum::DatumKind::Axis,
        LinkSource::Datum { datum } => {
            crate::refgeom::kind_of(d, *datum) == Some(cad_features::datum::DatumKind::Axis)
        }
    });
    if !edge_like {
        return Err(refuse(words::PIERCE_TAKES_AN_EDGE_OR_A));
    }
    let ids: Vec<GeoId> = link(
        d,
        work,
        sources,
        ExternalMode::Intersection,
        what_of(element),
    )?
    .into_iter()
    .flatten()
    .collect();
    let points: Vec<(GeoId, [f64; 2])> = ids
        .iter()
        .filter_map(|g| {
            match work
                .state
                .external
                .get((-3 - g.0) as usize)
                .map(|x| &x.geometry)
            {
                Some(Geometry::Point { at }) => Some((*g, *at)),
                _ => None,
            }
        })
        .collect();
    if points.is_empty() {
        return Err(refuse(words::that_element_lies_in_the_sketch(what_of(
            element,
        ))));
    }
    let here = work
        .state
        .geometry
        .get(point.geo.0.max(0) as usize)
        .and_then(|g| cad_sketch::geometry::point_of(&g.geometry, point.pos))
        .ok_or_else(|| refuse(words::PICK_A_POINT_OF_THE_SKETCH))?;
    let dist = |p: [f64; 2]| (p[0] - here[0]).hypot(p[1] - here[1]);
    let (ext, _) = points
        .iter()
        .min_by(|a, b| dist(a.1).total_cmp(&dist(b.1)))
        .copied()
        .expect("not empty");
    let mut made = vec![];
    ops::apply_one(
        &mut work.state,
        relation(
            ConstraintKind::Coincident,
            point,
            at(ext, PointPos::Start),
            None,
        ),
        &mut new_geometry.to_vec(),
        &mut made,
        ctx,
    )
    .map_err(refused)?;
    let _ = held;
    made.last()
        .copied()
        .ok_or_else(|| refuse(words::PIERCE_MADE_NO_RELATION))
}

/// A restore's links (in-sketch undo and redo): the links `wanted` names,
/// a run of equal entries one link, in order; each found among the
/// sketch's own (kept as it is, its last good geometry with it) or linked
/// again by its name. A link the model lost (`missing`) and unlinked since
/// stays gone, what held to it with it. `constraints` are
/// renumbered to the externals as they come out.
fn restore_links(
    d: &Doc,
    id: ObjectId,
    work: &mut Sketch,
    wanted: &[ExternalLink],
    constraints: &mut Vec<Constraint>,
) -> Result<(), RpcError> {
    // the runs: (object, element, mode), missing, the ids they had
    let mut runs: Vec<(ExternalLink, Vec<GeoId>)> = vec![];
    for (k, l) in wanted.iter().enumerate() {
        match runs.last_mut() {
            Some((r, ids))
                if r.object == l.object && r.element == l.element && r.mode == l.mode =>
            {
                ids.push(external_id(k))
            }
            _ => runs.push((l.clone(), vec![external_id(k)])),
        }
    }
    let missing = d
        .results
        .ok(id)
        .and_then(|b| b.placed())
        .map(|p| p.missing.clone());
    let have = links_named(d, work, missing.as_deref());
    let mut have_runs: Vec<(ExternalLink, usize)> = vec![];
    let mut k = 0usize;
    for (j, l) in work.links.iter().enumerate() {
        if let Some(name) = have.get(k) {
            have_runs.push((name.clone(), j));
        }
        k += l.outputs as usize;
    }
    let old = work.clone();
    let mut used = vec![false; old.links.len()];
    work.links.clear();
    work.state.external.clear();
    let mut remap: BTreeMap<GeoId, Option<GeoId>> = BTreeMap::new();
    for (run, ids) in runs {
        let found = have_runs.iter().find(|(name, j)| {
            !used[*j]
                && name.object == run.object
                && name.element == run.element
                && name.mode == run.mode
        });
        let made: Option<Vec<GeoId>> = match found {
            Some((_, j)) => {
                used[*j] = true;
                let first = work.state.external.len();
                let theirs = ids_of(&old, *j);
                for g in &theirs {
                    let mut item = old.state.external[(-3 - g.0) as usize].clone();
                    item.id = external_id(work.state.external.len());
                    work.state.external.push(item);
                }
                work.links.push(old.links[*j].clone());
                Some((first..first + theirs.len()).map(external_id).collect())
            }
            // unlinked since, and lost: gone for good
            None if run.missing => None,
            None => {
                let sources = sources_of(d, id, &run.object, &run.element, run.mode)?;
                let mut out = vec![];
                for ids in link(d, work, sources, run.mode, what_of(&run.element))? {
                    out.extend(ids);
                }
                Some(out)
            }
        };
        for (n, old_id) in ids.iter().enumerate() {
            remap.insert(*old_id, made.as_ref().and_then(|m| m.get(n)).copied());
        }
    }
    constraints.retain_mut(|c| {
        for r in [Some(&mut c.first), c.second.as_mut(), c.third.as_mut()]
            .into_iter()
            .flatten()
        {
            if r.geo.is_external() {
                match remap.get(&r.geo) {
                    Some(Some(g)) => r.geo = *g,
                    _ => return false,
                }
            }
        }
        true
    });
    Ok(())
}

// ------------------------------------------------------- Edit Sketch Plane

/// `sketch.set_support` (Edit Sketch Plane): the sketch put on
/// another plane or flat face made before it, its geometry as it is in the
/// sketch, one undo step ("Edit Sketch Plane"), the part rebuilt.
pub fn set_support(e: &mut Engine, p: ps::SetSupportParams) -> Answer {
    let cancel = e.cancel.clone();
    let d = e.doc_mut(p.doc)?;
    let id = d.object_id(&p.sketch)?;
    let Some(now) = current(d, id) else {
        return Err(refuse(words::sketch_is_not_a_sketch(p.sketch.as_str())));
    };
    crate::interface::not_a_copy(d, id)?;
    let (plane, on, on_plane) = support(d, &p.support, Some(id))?;
    let named = serde_json::to_value(&p.support).unwrap_or_default();
    d.step("Edit Sketch Plane", |m| {
        m.set(id, |o| {
            if let Feature::Sketch(s) = &mut o.data {
                *s = Sketch {
                    plane,
                    on,
                    on_plane,
                    support: named,
                    ..now
                };
            }
        })
        .map_err(|e| refuse(e.text()))
    })?;
    d.rebuild(&cancel);
    let (state, plane) = read(d, id).ok_or_else(|| refuse(words::THAT_SKETCH_IS_GONE))?;
    plain(ps::GetResult {
        state,
        placement: crate::sketches::placement(&plane),
    })
}
