//! `feature.*`: an extrude of a sketch and a fillet of a body's edges,
//! made, updated, described and rolled back to.
//!
//! An edge the app picks comes as the protocol names it (`EdgeN` of the
//! part, or of a feature's result); the engine keeps it as a reference
//! (`cad-topo`: its id and geometry), so an edit before the fillet
//! finds it again by its id, never by its number.

use crate::doc::{AXES, Doc, ORIGIN, PART, PLANES};
use crate::part::{PartBodies, Upto};
use crate::{Answer, Engine, plain, refuse};
use cad_core::ids::{ElementKind, ElementName, ObjectName};
use cad_features::{
    BodyMotion, Built, Chamfer, CircularPattern, Combine, CombineOp, DeleteBody, Direction, Draft,
    EdgeRef, End, Extrude, Feature, Fillet, Hole, HoleAt, HoleEnd, HoleFit, HoleKind,
    LinearPattern, Loft, Mirror, MirrorOf, MoveBodies, Operation, Pick, Profile, Revolve,
    RevolveEnd, Sweep, Target, World,
};
use cad_model::ObjectId;
use cad_protocol::RpcError;
use cad_protocol::methods::feature as pf;
use cad_protocol::methods::feature::{PickRef, ToolCall};
use cad_topo::{Kind, Reference};
use cad_words::Text;
use cad_words::engine::features as words;
use std::borrow::Cow;

/// The bodies an element reference on `object` means: the part (at the
/// bar, or before the feature being edited), or the part as built through
/// a feature.
pub(crate) fn bodies_of<'a>(
    d: &'a Doc,
    object: &ObjectName,
    before: Option<ObjectId>,
) -> Result<PartBodies<'a>, RpcError> {
    let upto = if object.as_str() == PART {
        match before {
            Some(f) => Upto::Before(f),
            None => Upto::Bar,
        }
    } else {
        Upto::Through(of_bodies(d, object)?)
    };
    let b = d.bodies(upto);
    if b.is_empty() {
        return Err(refuse(words::THE_PART_HAS_NOTHING_BUILT_YET));
    }
    Ok(b)
}

/// The feature `object` names, as one whose faces and edges are the part's
/// after it. A curve in space's are its own: named here its `Edge1` was the
/// first edge of whatever body there was.
pub(crate) fn of_bodies(d: &Doc, object: &ObjectName) -> Result<ObjectId, RpcError> {
    let id = d.object_id(object)?;
    if crate::surfaces::is_curve(d, id) {
        return Err(refuse(words::id_is_a_curve_this_takes(d.label_of(id))));
    }
    Ok(id)
}

/// A picked edge, kept as a reference to its body's element, and the
/// feature that left the body as it is there (what a fillet builds on).
pub(crate) fn edge_ref(
    d: &Doc,
    r: &pf::ElementRef,
    before: Option<ObjectId>,
) -> Result<(EdgeRef, ObjectId), RpcError> {
    let bodies = bodies_of(d, &r.object, before)?;
    // an edge, or a face standing for all its edges
    let (kind, index) = match r.element.parse() {
        Some((ElementKind::Edge, i)) => (Kind::Edge, i),
        Some((ElementKind::Face, i)) => (Kind::Face, i),
        _ => return Err(refuse(words::A_FILLET_ROUNDS_EDGES_PICK_AN)),
    };
    let gone = || refuse(words::kind_is_not_on_the_body(what_word(kind)));
    let (body, local) = bodies.locate(kind, index).ok_or_else(gone)?;
    Ok((
        EdgeRef {
            body: body.id,
            reference: Reference::to(&body.shape, kind, local).ok_or_else(gone)?,
        },
        body.changed_by,
    ))
}

/// "That edge", "That face": a pick by its kind, in a refusal.
fn what_word(k: Kind) -> cad_words::Msg {
    match k {
        Kind::Face => words::THAT_FACE,
        Kind::Vertex => words::THAT_VERTEX,
        _ => words::THAT_EDGE,
    }
}

pub(crate) fn kind_of(k: ElementKind) -> Kind {
    match k {
        ElementKind::Face => Kind::Face,
        ElementKind::Edge => Kind::Edge,
        ElementKind::Vertex => Kind::Vertex,
    }
}

/// A picked face, edge or vertex of the bodies, kept as a reference to its
/// body's element; `want` the kind it must be, `what` it in words.
pub(crate) fn target_of(
    d: &Doc,
    r: &pf::ElementRef,
    at: Option<ObjectId>,
    want: Kind,
    what: cad_words::Msg,
) -> Result<Target, RpcError> {
    let bodies = bodies_of(d, &r.object, at)?;
    let (kind, index) = r
        .element
        .parse()
        .map(|(k, i)| (kind_of(k), i))
        .ok_or_else(|| refuse(words::pick_what(what)))?;
    if kind != want {
        return Err(refuse(words::pick_what(what)));
    }
    let gone = || refuse(words::THAT_IS_NOT_ON_THE_PART);
    let (body, local) = bodies.locate(kind, index).ok_or_else(gone)?;
    Ok(Target {
        body: body.id,
        reference: Reference::to(&body.shape, kind, local).ok_or_else(gone)?,
    })
}

/// Where face or edge `local` of `body`, as a feature leaves it, was on
/// the part before the feature (`base`): the element it is there, or the
/// one it came from (the kernel's derivation: an inner wall from the face
/// it was cut back from, an edge carried on from the edge it carries on).
/// How a pick on the feature's own result is read, and what
/// `named_before` tells the app of each. None for one it
/// made, or one of a body the part before does not have.
pub(crate) fn was_before<'a>(
    base: &crate::part::PartBodies<'a>,
    body: &cad_features::Body,
    kind: Kind,
    local: u32,
) -> Option<(&'a cad_features::Body, u32)> {
    let id = body.shape.element(kind, local)?.id;
    let was = base.get(body.id)?;
    let at = was.shape.index_of(kind, id).or_else(|| {
        body.shape
            .derivation
            .get(&id)
            .and_then(|x| x.sources.iter().find_map(|s| was.shape.index_of(kind, *s)))
    })?;
    Some((was, at))
}

/// Each face and edge of the part as feature `me` leaves it whose name on
/// the part before it differs, by its name there (`was_before`), or none
/// where it has none (`FeatureResult::named_before`).
pub(crate) fn named_before(d: &Doc, me: ObjectId) -> pf::NamedBefore {
    let (own, base) = (d.bodies(Upto::Through(me)), d.bodies(Upto::Before(me)));
    let mut out = pf::NamedBefore::new();
    for (kind, word) in [(Kind::Face, "Face"), (Kind::Edge, "Edge")] {
        // where each body's elements start among all of them, before
        let mut starts = std::collections::HashMap::new();
        let mut n = 0;
        for b in base.iter() {
            starts.insert(b.id, n);
            n += b.shape.elements(kind).len() as u32;
        }
        let mut at = 0;
        for body in own.iter() {
            for local in 1..=body.shape.elements(kind).len() as u32 {
                at += 1;
                let there = was_before(&base, body, kind, local)
                    .and_then(|(was, i)| starts.get(&was.id).map(|s| s + i));
                if there != Some(at) {
                    let name = |i: u32| ElementName(format!("{word}{i}"));
                    out.insert(name(at), there.map(name));
                }
            }
        }
    }
    out
}

/// `named_before` of feature `id` where its tool takes a pick on its own
/// result (Shell, Draft, the surface tools on bodies: `face_ref`,
/// `surfaceops::element_before`) and it built; none otherwise.
pub(crate) fn names_before(d: &Doc, id: ObjectId) -> Option<pf::NamedBefore> {
    let takes = matches!(
        d.model.doc.get(id).map(|o| &o.data),
        Some(
            Feature::Shell(_)
                | Feature::Draft(_)
                | Feature::OffsetSurface(_)
                | Feature::DeleteFace(_)
                | Feature::ExtendSurface(_)
                | Feature::RepairSurface(_)
                | Feature::SplitSurface(_)
        )
    );
    (takes && d.results.ok(id).is_some()).then(|| named_before(d, id))
}

/// A picked face of a feature that changes one body (Shell's, Draft's),
/// kept as a reference to its body's element, and the feature that left
/// the body as it is there (what it builds on). Named on the part as the
/// feature builds on it, or, picked on the feature's own preview while it
/// is edited, on the feature itself: found on the body before it as the
/// face it was (kept), or the face it came from (an inner wall from the
/// face it was cut back from, the kernel's `_source_face`).
pub(crate) fn face_ref(
    d: &Doc,
    r: &pf::ElementRef,
    before: Option<ObjectId>,
    what: cad_words::Msg,
) -> Result<(Target, ObjectId), RpcError> {
    let index = match r.element.parse() {
        Some((ElementKind::Face, i)) => i,
        _ => return Err(refuse(words::pick_the_faces_what_faces_of(what))),
    };
    let gone = || refuse(words::THAT_FACE_IS_NOT_ON_THE);
    if let Some(me) = before
        && r.object == d.name_of(me)
    {
        let own = d.bodies(Upto::Through(me));
        let (body, local) = own.locate(Kind::Face, index).ok_or_else(gone)?;
        let base = d.bodies(Upto::Before(me));
        base.get(body.id).ok_or_else(gone)?;
        let (was, at) = was_before(&base, body, Kind::Face, local)
            .ok_or_else(|| refuse(words::THAT_FACE_IS_ONE_IT_MADE))?;
        return Ok((
            Target {
                body: was.id,
                reference: Reference::to(&was.shape, Kind::Face, at).ok_or_else(gone)?,
            },
            was.changed_by,
        ));
    }
    let bodies = bodies_of(d, &r.object, before)?;
    let (body, local) = bodies.locate(Kind::Face, index).ok_or_else(gone)?;
    Ok((
        Target {
            body: body.id,
            reference: Reference::to(&body.shape, Kind::Face, local).ok_or_else(gone)?,
        },
        body.changed_by,
    ))
}

/// Faces picked for a feature that changes one body: each found, all on
/// one body; and the feature that left it so.
pub(crate) fn faces_picked(
    d: &Doc,
    faces: &[pf::ElementRef],
    before: Option<ObjectId>,
    what: cad_words::Msg,
) -> Result<(Vec<Target>, ObjectId), RpcError> {
    if faces.is_empty() {
        return Err(refuse(words::pick_the_faces_what(what)));
    }
    let picked = faces
        .iter()
        .map(|r| face_ref(d, r, before, what))
        .collect::<Result<Vec<_>, _>>()?;
    if picked.iter().any(|(t, _)| t.body != picked[0].0.body) {
        return Err(refuse(words::PICK_FACES_OF_ONE_BODY));
    }
    let base = picked[0].1;
    let mut out: Vec<Target> = vec![];
    for (t, _) in picked {
        if !out.contains(&t) {
            out.push(t);
        }
    }
    Ok((out, base))
}

/// The frame of the flat face `t` is, on the bodies at `upto`, a hole's
/// points are kept in (`cad_features::flat_face_frame`).
pub(crate) fn flat_frame(d: &Doc, t: &Target, upto: Upto) -> Option<[[f64; 3]; 4]> {
    let bodies = d.bodies(upto);
    let body = bodies.get(t.body)?;
    let i = cad_topo::resolve(&t.reference, &body.shape).one()?;
    let f = body.shape.topology.faces[i as usize - 1];
    if f.surface != 0 {
        return None;
    }
    cad_features::flat_face_frame(f.location, f.direction)
}

/// A pick's line as it is before feature `id` (a pattern's direction or
/// axis, Move/Copy's, for their handles): a point on it and its unit
/// direction, as the feature's build reads it (`resolve::axis_of`: a line,
/// a circle's or a round face's axis, a plane's or a flat face's normal).
fn line_of(d: &Doc, id: ObjectId, p: &Pick) -> Option<([f64; 3], [f64; 3])> {
    let unit = |v: [f64; 3]| {
        let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        (n > 1e-12 && n.is_finite()).then(|| v.map(|c| c / n))
    };
    let (point, direction) = match p {
        Pick::Plane { origin, normal } => (*origin, *normal),
        Pick::Axis { point, direction } => (*point, *direction),
        // a reference axis's line, a reference plane's normal
        Pick::Datum { datum } => crate::refgeom::placed_now(d, *datum)
            .filter(|p| p.kind != cad_features::DatumKind::Point)
            .map(|p| (p.frame.origin, p.frame.z))?,
        Pick::Curve { sketch, tag } => match d.model.doc.get(*sketch).map(|o| &o.data) {
            Some(Feature::Sketch(s)) => {
                let i = s.tags.iter().position(|t| t == tag)?;
                cad_features::resolve::sketch_line(s, i).ok()?
            }
            _ => return None,
        },
        Pick::Element { target } => {
            let t = found(d, id, target);
            let bodies = d.bodies(Upto::Before(id));
            let b = bodies.get(t.body)?;
            let i = cad_topo::resolve(&t.reference, &b.shape).one()?;
            cad_features::resolve::element_line(b, t.reference.kind, i).ok()?
        }
        _ => return None,
    };
    Some((point, unit(direction)?))
}

/// The middle of what a pattern copies, where its handles start: the
/// first body's box (as it is before it) or the first feature's tool's.
fn seed_centre(d: &Doc, id: ObjectId, of: &MirrorOf) -> Option<[f64; 3]> {
    let middle = |lo: [f64; 3], hi: [f64; 3]| {
        [
            0.5 * (lo[0] + hi[0]),
            0.5 * (lo[1] + hi[1]),
            0.5 * (lo[2] + hi[2]),
        ]
    };
    let boxed = |s: &cad_topo::NamedShape| {
        s.shape
            .bound_box()
            .ok()
            .map(|(low, high)| middle(low, high))
    };
    match of {
        MirrorOf::Bodies { bodies } => {
            let Pick::Body { body } = bodies.first()? else {
                return None;
            };
            let before = d.bodies(Upto::Before(id));
            boxed(&before.get(*body)?.shape)
        }
        // the middle of what the first of them added or cut
        MirrorOf::Features { features } => {
            let built = d.results.ok(*features.first()?)?;
            boxed(cad_features::copied_of(built)?)
        }
    }
}

/// A Delete Body's bodies for the app's list (the kernel's `placed`):
/// each named as the part before it shows it, with its name; one that is
/// gone by its id, said so.
fn deleted_refs(d: &Doc, id: ObjectId, x: &DeleteBody) -> Vec<pf::PlacedRef> {
    let before = d.bodies(Upto::Before(id));
    let doc = &d.model.doc;
    let namer = crate::bodies::Namer::new(d);
    x.bodies
        .iter()
        .map(|b| match before.get(*b) {
            Some(body) => pf::PlacedRef {
                element: pf::ElementRef {
                    object: crate::part::body_name(doc, before.iter(), body),
                    element: ElementName(String::new()),
                },
                points: vec![],
                problem: None,
                label: Some(namer.label(body)),
                body: None,
                met: None,
                joined: false,
                section: None,
                tension: None,
            },
            None => pf::PlacedRef {
                element: pf::ElementRef {
                    object: crate::part::body_id_name(doc, *b),
                    element: ElementName(String::new()),
                },
                points: vec![],
                problem: Some(cad_words::Text::verbatim("gone")),
                label: Some(removed_label(d, id, *b)),
                body: None,
                met: None,
                joined: false,
                section: None,
                tension: None,
            },
        })
        .collect()
}

/// The bodies a feature's picks name (`data`, the feature as kept), in
/// order, each once: (body, picked whole). A body is picked whole
/// (`Pick::Body`) or holds an element picked (a `Target`); either way the
/// feature builds on it or links it (the kernel's `deletebody.uses_deleted`
/// reads both).
pub(crate) fn bodies_named(data: &serde_json::Value) -> Vec<(ObjectId, bool)> {
    use serde_json::Value;
    fn walk(v: &Value, out: &mut Vec<(ObjectId, bool)>) {
        match v {
            Value::Object(m) => {
                let whole = m.get("pick").and_then(Value::as_str) == Some("body");
                if let Some(b) = m.get("body").and_then(Value::as_u64)
                    && (whole || m.contains_key("reference"))
                {
                    match out.iter_mut().find(|(x, _)| x.0 == b) {
                        Some(seen) => seen.1 |= whole,
                        None => out.push((ObjectId(b), whole)),
                    }
                }
                m.values().for_each(|x| walk(x, out));
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    walk(data, &mut out);
    out
}

/// What a pick no longer there is called, in its spec and in
/// `GetResult::lost`: each its own, so its row in a box is its own and its ×
/// takes that one; from what the feature keeps of it, so the same each time.
fn lost_ref<T: serde::Serialize>(object: ObjectName, word: &str, kept: &T) -> pf::ElementRef {
    let kept = serde_json::to_string(kept).unwrap_or_default();
    let mark = kept.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    pf::ElementRef {
        object,
        element: ElementName(format!("Lost{word}{mark:x}")),
    }
}

/// The word a pick's kind goes by while lost.
fn word_of(kind: Kind) -> &'static str {
    match kind {
        Kind::Face => "Face",
        Kind::Edge => "Edge",
        Kind::Vertex => "Vertex",
    }
}

/// The picks a feature keeps (`data`, the feature as kept), wherever in it
/// they are: each `Pick`, and each bare `Target` a dress-up or a hole keeps.
fn picks_kept(data: &serde_json::Value) -> Vec<Pick> {
    use serde_json::Value;
    fn walk(v: &Value, out: &mut Vec<Pick>) {
        match v {
            Value::Object(m) => {
                if m.contains_key("pick") {
                    if let Ok(p) = serde_json::from_value::<Pick>(v.clone()) {
                        out.push(p);
                    }
                    return;
                }
                if m.contains_key("body") && m.contains_key("reference") {
                    if let Ok(target) = serde_json::from_value::<Target>(v.clone()) {
                        out.push(Pick::Element { target });
                    }
                    return;
                }
                m.values().for_each(|x| walk(x, out));
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    walk(data, &mut out);
    out
}

/// Whether feature `id` built on `target` in several pieces: each is a pick
/// of its own in its spec, so the whole of it is not lost.
fn built_on_pieces(d: &Doc, id: ObjectId, base: Option<ObjectId>, target: &Target) -> bool {
    let Some(base) = base.filter(|_| d.results.ok(id).is_some()) else {
        return false;
    };
    let t = found(d, id, target);
    d.bodies(Upto::Through(base))
        .get(t.body)
        .is_some_and(|b| cad_topo::resolve(&t.reference, &b.shape).all().len() > 1)
}

/// What feature `id` was given that is no longer there, other than a body
/// picked whole ([`lost_bodies`]): an edge or face the part before it no longer
/// has, a sketch's curve deleted, a curve's edge gone. Named as its spec names
/// it, so its box shows it where it was given, lost, for its × to take out.
fn lost_picks(
    d: &Doc,
    id: ObjectId,
    base: Option<ObjectId>,
    data: &serde_json::Value,
) -> Vec<pf::PlacedRef> {
    let mut out: Vec<pf::PlacedRef> = vec![];
    for p in picks_kept(data) {
        let word = match &p {
            Pick::Element { target }
                if element_ref_of(d, id, base, target).is_none()
                    && !built_on_pieces(d, id, base, target) =>
            {
                word_of(target.reference.kind)
            }
            Pick::Curve { sketch, tag } | Pick::SketchPoint { sketch, tag, .. }
                if !matches!(d.model.doc.get(*sketch).map(|o| &o.data),
                             Some(Feature::Sketch(s)) if s.tags.contains(tag)) =>
            {
                if matches!(p, Pick::Curve { .. }) {
                    "Curve"
                } else {
                    "Point"
                }
            }
            Pick::Curve3d {
                curve,
                edge: Some(r),
            } if crate::surfaces::curve3d_edge(d, *curve, r).is_none() => "Edge",
            _ => continue,
        };
        let element = ref_of(d, id, base, &p);
        if out.iter().any(|x| x.element == element) {
            continue;
        }
        out.push(pf::PlacedRef {
            element,
            points: vec![],
            problem: Some(cad_words::Text::verbatim(pf::LOST_MISSING)),
            label: Some(word.to_owned()),
            body: None,
            met: None,
            joined: false,
            section: None,
            tension: None,
        });
    }
    out
}

/// The Delete Body before feature `id` that removes body `body`, when a
/// built one does (the kernel's `deletebody._deleted_before`: one that
/// failed removes nothing).
pub(crate) fn deleted_by(d: &Doc, id: ObjectId, body: ObjectId) -> Option<ObjectId> {
    d.model
        .doc
        .order()
        .iter()
        .take_while(|f| **f != id)
        .copied()
        .find(|f| {
            matches!(d.model.doc.get(*f).map(|o| &o.data),
                     Some(Feature::DeleteBody(x)) if x.bodies.contains(&body))
                && d.results.ok(*f).is_some()
        })
}

/// What body `body`, which Delete Body `by` takes out, is called: the
/// user's name for it, else what it was called when it was picked, else
/// as its maker is named now (the kernel's `deletebody.label_of`).
pub(crate) fn removed_label(d: &Doc, by: ObjectId, body: ObjectId) -> String {
    if let Some(own) = crate::bodies::record(&d.model.doc, body).label {
        return own;
    }
    if let Some(Feature::DeleteBody(x)) = d.model.doc.get(by).map(|o| &o.data)
        && let Some(i) = x.bodies.iter().position(|b| *b == body)
        && let Some(picked) = x.labels.get(i).filter(|l| !l.is_empty())
    {
        return picked.clone();
    }
    crate::bodies::label_of(d, body)
}

/// What feature `id` was given that the part before it no longer has
/// (`GetResult::lost`, the kernel's `lostrefs`): each
/// body it picked whole that a Delete Body before it removes
/// ([`pf::LOST_DELETED`]) or no feature before it makes any more
/// ([`pf::LOST_MISSING`]), named as its spec names it and called as the
/// part called it, so its box shows it where it was given, missing. A
/// Delete Body's own say so in its refs ("gone").
fn lost_bodies(d: &Doc, id: ObjectId, data: &serde_json::Value) -> Vec<pf::PlacedRef> {
    let mut named = bodies_named(data);
    // a Knit keeps its bodies as bare ids, picked whole all the same
    if let Some(Feature::Knit(k)) = d.model.doc.get(id).map(|o| &o.data) {
        named.extend(k.bodies.iter().map(|b| (*b, true)));
    }
    if named.is_empty() {
        return vec![];
    }
    let before = d.bodies(Upto::Before(id));
    named
        .into_iter()
        .filter(|(b, whole)| *whole && before.get(*b).is_none())
        .map(|(b, _)| {
            let (label, problem) = match deleted_by(d, id, b) {
                Some(by) => (removed_label(d, by, b), pf::LOST_DELETED),
                None => (crate::bodies::label_of(d, b), pf::LOST_MISSING),
            };
            pf::PlacedRef {
                element: pf::ElementRef {
                    object: crate::part::body_id_name(&d.model.doc, b),
                    element: ElementName(String::new()),
                },
                points: vec![],
                problem: Some(cad_words::Text::verbatim(problem)),
                label: (!label.is_empty()).then_some(label),
                body: None,
                met: None,
                joined: false,
                section: None,
                tension: None,
            }
        })
        .collect()
}

/// A Combine's bodies for the app's boxes (the kernel's `bodyops._placed`):
/// each by the name its spec gives it (its lasting id), with its name as
/// the part before the Combine shows it, not the main body's after it nor
/// the bare id of one it ends, and the name its faces show
/// it by there, to light it by once a feature after the one that made it
/// has changed it.
fn combined_refs(d: &Doc, id: ObjectId, x: &Combine) -> Vec<pf::PlacedRef> {
    let before = d.bodies(Upto::Before(id));
    let doc = &d.model.doc;
    let namer = crate::bodies::Namer::new(d);
    std::iter::once(&x.main)
        .chain(&x.bodies)
        .filter_map(|p| match p {
            Pick::Body { body } => before.get(*body),
            _ => None,
        })
        .map(|body| pf::PlacedRef {
            element: pf::ElementRef {
                object: crate::part::body_id_name(doc, body.id),
                element: ElementName(String::new()),
            },
            points: vec![],
            problem: None,
            label: Some(namer.label(body)),
            body: Some(crate::part::body_name(doc, before.iter(), body)),
            met: None,
            joined: false,
            section: None,
            tension: None,
        })
        .collect()
}

/// A Move/Copy's or a Scale's bodies for the app's box (the kernel's `bodyops._placed`):
/// each by the name its spec gives it, with its name as the part before
/// the feature shows it, not after the move, whose name it takes once it
/// is made; one not there before it is left to `missing`.
/// The name its faces show it by there too, as a Combine's: the app cuts
/// the body out of that mesh to draw it moved, and a body an earlier
/// feature changed goes there by that feature's name.
fn moved_refs(d: &Doc, id: ObjectId, bodies: &[Pick]) -> Vec<pf::PlacedRef> {
    let before = d.bodies(Upto::Before(id));
    let doc = &d.model.doc;
    let namer = crate::bodies::Namer::new(d);
    bodies
        .iter()
        .filter_map(|p| match p {
            Pick::Body { body } => before.get(*body),
            _ => None,
        })
        .map(|body| pf::PlacedRef {
            element: pf::ElementRef {
                object: crate::part::body_id_name(doc, body.id),
                element: ElementName(String::new()),
            },
            points: vec![],
            problem: None,
            label: Some(namer.label(body)),
            body: Some(crate::part::body_name(doc, before.iter(), body)),
            met: None,
            joined: false,
            section: None,
            tension: None,
        })
        .collect()
}

/// Where a tool's handle is: its anchor, its axis, and the point it turns
/// about when it turns.
type Handle = ([f64; 3], [f64; 3], Option<[f64; 3]>);

/// A Move/Copy Bodies' handle (the kernel's `_handle`): an arrow from the
/// bodies' middle along the way it moves (Along), or round the axis it
/// turns about, the middle put off the axis (Rotate): (anchor, axis,
/// pivot).
fn move_handle(d: &Doc, id: ObjectId, x: &MoveBodies) -> Option<Handle> {
    let before = d.bodies(Upto::Before(id));
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    let mut grow = |(low, high): ([f64; 3], [f64; 3])| {
        for k in 0..3 {
            lo[k] = lo[k].min(low[k]);
            hi[k] = hi[k].max(high[k]);
        }
    };
    for p in &x.bodies {
        let Pick::Body { body } = p else { continue };
        let Some(b) = before.get(*body) else { continue };
        // the box alone: mass properties' integrals cost a body of many
        // faces a third of a second, twice an answer
        grow(b.shape.shape.bound_box().ok()?);
    }
    // faces and edges moved on their body: the box round them
    for t in &x.faces {
        let t = found(d, id, t);
        let Some(b) = before.get(t.body) else {
            continue;
        };
        for local in cad_topo::resolve(&t.reference, &b.shape).all() {
            if let Ok(e) = b.shape.shape.sub_shape(t.reference.kind, local)
                && let Ok(found) = e.bound_box()
            {
                grow(found);
            }
        }
    }
    let (middle, reach) = if lo[0].is_finite() {
        let d2: f64 = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum();
        (
            [
                0.5 * (lo[0] + hi[0]),
                0.5 * (lo[1] + hi[1]),
                0.5 * (lo[2] + hi[2]),
            ],
            (d2.sqrt() / 2.0).max(1.0),
        )
    } else {
        ([0.0; 3], 10.0)
    };
    match &x.motion {
        BodyMotion::Along { along, .. } => Some((middle, line_of(d, id, along)?.1, None)),
        BodyMotion::Rotate {
            axis,
            about,
            centre,
            line,
            ..
        } => {
            let (point, direction) = match (line, axis) {
                (Some([a, b]), _) => {
                    let l = cad_features::line_between(*a, *b).ok()?;
                    (l.point, l.direction)
                }
                (None, Some(a)) => line_of(d, id, a)?,
                (None, None) => {
                    let point = match centre {
                        Some(c) => point_now(d, id, c)?,
                        None => [0.0; 3],
                    };
                    let direction = match about {
                        World::X => [1.0, 0.0, 0.0],
                        World::Y => [0.0, 1.0, 0.0],
                        World::Z => [0.0, 0.0, 1.0],
                    };
                    (point, direction)
                }
            };
            let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
            let mut off = [
                middle[0] - point[0],
                middle[1] - point[1],
                middle[2] - point[2],
            ];
            let along = dot(off, direction);
            for k in 0..3 {
                off[k] -= direction[k] * along;
            }
            let mut anchor = middle;
            if dot(off, off).sqrt() < 1e-6 * reach {
                // the middle on the axis: put it off it, so the arc has a
                // radius
                let pick = if direction[0].abs() < 0.9 {
                    [1.0, 0.0, 0.0]
                } else {
                    [0.0, 1.0, 0.0]
                };
                let side = [
                    direction[1] * pick[2] - direction[2] * pick[1],
                    direction[2] * pick[0] - direction[0] * pick[2],
                    direction[0] * pick[1] - direction[1] * pick[0],
                ];
                let l = dot(side, side).sqrt();
                for k in 0..3 {
                    anchor[k] += side[k] * reach / l;
                }
            }
            Some((anchor, direction, Some(point)))
        }
        _ => None,
    }
}

/// A point pick as it is before feature `id`: a point, a vertex, a
/// sketch's point.
pub(crate) fn point_now(d: &Doc, id: ObjectId, p: &Pick) -> Option<[f64; 3]> {
    match p {
        Pick::Point { at } => Some(*at),
        Pick::Datum { datum } => crate::refgeom::placed_now(d, *datum)
            .filter(|p| p.kind == cad_features::DatumKind::Point)
            .map(|p| p.frame.origin),
        Pick::Element { target } if target.kind() == Kind::Vertex => {
            let t = found(d, id, target);
            let bodies = d.bodies(Upto::Before(id));
            let b = bodies.get(t.body)?;
            let i = cad_topo::resolve(&t.reference, &b.shape).one()?;
            Some(b.shape.topology.vertices[i as usize - 1])
        }
        Pick::SketchPoint { sketch, tag, at } => match d.model.doc.get(*sketch).map(|o| &o.data) {
            Some(Feature::Sketch(s)) => {
                let i = s.tags.iter().position(|t| t == tag)?;
                use cad_protocol::sketch::Geometry as G;
                let q = match (&s.state.geometry[i].geometry, at) {
                    (G::Point { at: q }, _) => *q,
                    (G::Line { start, .. }, 0) => *start,
                    (G::Line { end, .. }, 1) => *end,
                    (G::Circle { center, .. }, _) | (G::Arc { center, .. }, 2) => *center,
                    _ => return None,
                };
                Some(s.plane.place(q))
            }
            _ => None,
        },
        _ => None,
    }
}

/// A standard plane: (origin, normal).
pub(crate) fn standard_plane(name: &str) -> Option<([f64; 3], [f64; 3])> {
    // as FreeCAD's origin planes face (App/Datums.cpp:270-272): the XZ
    // plane's normal is -Y, the front view's (a draft pulls along it)
    let n = match name {
        n if n == PLANES[0] => [0.0, 0.0, 1.0],
        n if n == PLANES[1] => [0.0, -1.0, 0.0],
        n if n == PLANES[2] => [1.0, 0.0, 0.0],
        _ => return None,
    };
    Some(([0.0; 3], n))
}

/// A standard axis: (point, direction).
pub(crate) fn standard_axis(name: &str) -> Option<([f64; 3], [f64; 3])> {
    let dir = match name {
        n if n == AXES[0] => [1.0, 0.0, 0.0],
        n if n == AXES[1] => [0.0, 1.0, 0.0],
        n if n == AXES[2] => [0.0, 0.0, 1.0],
        _ => return None,
    };
    Some(([0.0; 3], dir))
}

/// A body by the protocol's name for it: its lasting id, or its state
/// (`part::body_name`), or the feature that made its state when that is
/// one body's alone (never the first of several). A body box's entry by
/// name: a pattern (Linear or Circular) of bodies stands for every body it
/// made, followed at each build as its count changes (the pattern picked
/// in the tree); any other name, a pattern of features too, is a body's
/// ([`body_named`]: the one body a feature changed).
pub(crate) fn body_or_pattern(
    d: &Doc,
    bodies: &PartBodies<'_>,
    name: &ObjectName,
) -> Result<ObjectId, RpcError> {
    if let Ok(f) = d.object_id(name)
        && matches!(
            d.model.doc.get(f).map(|o| &o.data),
            Some(Feature::LinearPattern(_) | Feature::CircularPattern(_))
        )
        && bodies
            .iter()
            .all(|b| crate::part::body_id_name(&d.model.doc, b.id) != *name)
        && bodies
            .iter()
            .any(|b| b.id != f && cad_features::maker_of(b.id) == f)
    {
        return Ok(cad_features::made_by(f));
    }
    body_named(d, bodies, name)
}

pub(crate) fn body_named(
    d: &Doc,
    bodies: &PartBodies<'_>,
    name: &ObjectName,
) -> Result<ObjectId, RpcError> {
    let doc = &d.model.doc;
    if let Some(b) = bodies.iter().find(|b| {
        crate::part::body_id_name(doc, b.id) == *name
            || crate::part::body_name(doc, bodies.iter(), b) == *name
    }) {
        return Ok(b.id);
    }
    let by: Vec<ObjectId> = bodies
        .iter()
        .filter(|b| d.name_of(b.changed_by) == *name)
        .map(|b| b.id)
        .collect();
    match by[..] {
        [one] => Ok(one),
        [] => Err(refuse(words::name_is_not_a_body_here(name.as_str()))),
        _ => Err(refuse(words::name_made_more_than_one_body(name.as_str()))),
    }
}

pub(crate) fn sketch_of(
    d: &Doc,
    name: &ObjectName,
) -> Result<(ObjectId, cad_features::Sketch), RpcError> {
    let id = d.object_id(name)?;
    match d.model.doc.get(id).map(|o| &o.data) {
        Some(Feature::Sketch(s)) => Ok((id, s.clone())),
        _ => Err(refuse(words::name_is_not_a_sketch(name.as_str()))),
    }
}

pub(crate) fn operation_of(o: pf::Operation) -> Operation {
    match o {
        pf::Operation::Auto => Operation::Auto,
        pf::Operation::Add => Operation::Add,
        pf::Operation::Cut => Operation::Cut,
    }
}

/// A pick as the protocol names it, made lasting (what the feature keeps;
/// what it means is `cad_features::resolve`'s): a standard plane or
/// axis or the origin as fixed geometry; a sketch, its curve (`GeoN`) or
/// its point (`StartN`, `EndN`, `MidN`) by the curve's tag; a body by its
/// object; a face, edge or vertex of the bodies as a reference to it.
pub(crate) fn pick_of(d: &Doc, r: &pf::ElementRef, at: Option<ObjectId>) -> Result<Pick, RpcError> {
    let object = r.object.as_str();
    let element = r.element.as_str();
    if element.is_empty() {
        if let Some((origin, normal)) = standard_plane(object) {
            return Ok(Pick::Plane { origin, normal });
        }
        if let Some((point, direction)) = standard_axis(object) {
            return Ok(Pick::Axis { point, direction });
        }
        if object == ORIGIN {
            return Ok(Pick::Point { at: [0.0; 3] });
        }
        if let Ok((sketch, _)) = sketch_of(d, &r.object) {
            return Ok(Pick::Sketch { sketch });
        }
        // a reference plane, axis or point before it: followed
        if let Some(o) = d.model.doc.by_name(object)
            && o.data.is_datum()
        {
            let before = match at {
                Some(f) => d.model.doc.order().iter().position(|x| *x == f),
                None => Some(d.at_bar()),
            };
            let made = d.model.doc.order().iter().position(|x| *x == o.id);
            if !matches!((made, before), (Some(m), Some(b)) if m < b) {
                return Err(refuse(words::label_is_made_after_it_so(&o.label)));
            }
            return Ok(Pick::Datum { datum: o.id });
        }
        let bodies = bodies_of(d, &ObjectName(PART.into()), at)?;
        let bodies = &bodies;
        return Ok(Pick::Body {
            body: body_named(d, bodies, &r.object)?,
        });
    }
    if let Ok((sketch, s)) = sketch_of(d, &r.object) {
        let tag = |n: usize| {
            s.tags
                .get(n)
                .copied()
                .ok_or_else(|| refuse(words::THAT_IS_NO_LONGER_IN_THE))
        };
        let number = |prefix: &str| {
            element
                .strip_prefix(prefix)
                .and_then(|n| n.parse::<usize>().ok())
        };
        if let Some(n) = number("Geo") {
            let tag = tag(n)?;
            // a point has no curve: picked by its name, it is its point
            return Ok(match is_point(&s, n) {
                true => Pick::SketchPoint { sketch, tag, at: 0 },
                false => Pick::Curve { sketch, tag },
            });
        }
        for (prefix, at) in [("Start", 0u8), ("End", 1), ("Mid", 2), ("Center", 2)] {
            if let Some(n) = number(prefix) {
                return Ok(Pick::SketchPoint {
                    sketch,
                    tag: tag(n)?,
                    at,
                });
            }
        }
        return Err(refuse(words::PICK_A_CURVE_OR_A_POINT));
    }
    let (kind, _) = r
        .element
        .parse()
        .ok_or_else(|| refuse(words::PICK_A_FACE_AN_EDGE_OR))?;
    Ok(Pick::Element {
        target: target_of(d, r, at, kind_of(kind), words::A_FACE_AN_EDGE_OR_A)?,
    })
}

/// Whether a sketch's `n`th is a point, which makes no curve.
pub(crate) fn is_point(s: &cad_features::Sketch, n: usize) -> bool {
    s.state
        .geometry
        .get(n)
        .is_some_and(|g| matches!(g.geometry, cad_protocol::sketch::Geometry::Point { .. }))
}

/// Where the regions a profile holds are in its sketch now, by place: found
/// again by the curves round them where their points are no longer in them
/// (as the build finds them); one they find no more keeps
/// the point it was picked by.
pub(crate) fn regions_held(
    d: &Doc,
    sketch: ObjectId,
    regions: &[[f64; 2]],
    bounds: &[cad_features::Bounds],
) -> Vec<[f64; 2]> {
    let Some(s) = crate::sketch_model::current(d, sketch) else {
        return regions.to_vec();
    };
    cad_features::regions_now(&s, regions, bounds)
        .into_iter()
        .zip(regions)
        .map(|(now, was)| now.unwrap_or(*was))
        .collect()
}

/// Sketch `sketch`'s curves changed, from `before` to `after`, in the step
/// changing it: each feature holding some of its regions holds each where
/// it is now, found again by the curves round it, so a hole moved further
/// than its radius is still the region cut. A profile
/// saved before regions kept their curves takes them from `before`, where
/// its points were. One its curves find no more stays as it was, lost.
pub(crate) fn regions_follow(
    m: &mut cad_model::Model<Feature>,
    sketch: ObjectId,
    before: &cad_features::Sketch,
    after: &cad_features::Sketch,
) -> Result<(), RpcError> {
    let holds = |p: &Profile| {
        matches!(p, Profile::Regions { sketch: s, regions, .. }
            if *s == sketch && !regions.is_empty())
    };
    let users: Vec<ObjectId> = m
        .doc
        .objects()
        .filter(|o| o.data.profiles().into_iter().any(holds))
        .map(|o| o.id)
        .collect();
    for id in users {
        m.set(id, |o| {
            for p in o.data.profiles_mut() {
                let Profile::Regions {
                    sketch: s,
                    regions,
                    bounds,
                } = p
                else {
                    continue;
                };
                if *s != sketch || regions.is_empty() {
                    continue;
                }
                if bounds.iter().all(Vec::is_empty) {
                    *bounds = cad_features::region_bounds(before, regions);
                }
                let now = cad_features::regions_now(after, regions, bounds);
                for (at, now) in regions.iter_mut().zip(now) {
                    if let Some(now) = now {
                        *at = now;
                    }
                }
            }
        })
        .map_err(|e| refuse(e.text()))?;
    }
    Ok(())
}

/// A profile as its call picks it, made lasting: a whole sketch, some of
/// its regions (points inside them, sketch mm, and the curves round each),
/// a body's flat face, or a loft's curve row. `prompt`, what the profile's
/// box asks for (`surfaces::prompt_of`), says why a curve row that is no
/// curve is refused.
pub(crate) fn profile_from(
    d: &Doc,
    p: &crate::calls::Picked<'_>,
    at: Option<ObjectId>,
    prompt: Option<cad_words::Msg>,
) -> Result<Profile, RpcError> {
    use crate::calls::Picked;
    match p {
        Picked::Sketch { sketch, regions } => {
            let (sketch, _) = sketch_of(d, sketch)?;
            Ok(if regions.is_empty() {
                Profile::Sketch(sketch)
            } else {
                // each also by the curves round it, as the sketch is now,
                // to be found again once they move
                let bounds = crate::sketch_model::current(d, sketch)
                    .map(|s| cad_features::region_bounds(&s, regions))
                    .unwrap_or_default();
                Profile::Regions {
                    sketch,
                    regions: regions.clone(),
                    bounds,
                }
            })
        }
        Picked::Face(r) => Ok(Profile::Face {
            face: Pick::Element {
                target: target_of(
                    d,
                    &crate::calls::element_ref(r),
                    at,
                    Kind::Face,
                    words::A_SKETCH_OR_A_FLAT_FACE,
                )?,
            },
        }),
        Picked::Curve(r) => Ok(Profile::Curve(crate::surfaces::meeting_of(
            d, r, None, at, prompt,
        )?)),
        Picked::Curves(rows) => Ok(Profile::Curves {
            rows: rows
                .iter()
                .map(|r| crate::surfaces::meeting_of(d, r, None, at, prompt))
                .collect::<Result<Vec<_>, _>>()?,
            along: None,
        }),
    }
}

/// A loft's guide or a sweep's path curve as the protocol names it, made
/// lasting: a whole sketch (its object), a sketch's curve (`GeoN`), a
/// body's edge (`EdgeN` of the part); anything else is no curve.
pub(crate) fn guide_pick(
    d: &Doc,
    r: &pf::ElementRef,
    at: Option<ObjectId>,
) -> Result<Pick, RpcError> {
    // a Projected Curve's edge, or the whole curve
    if let Some(p) = crate::surfaces::curve3d(d, r, at) {
        return p;
    }
    let element = r.element.as_str();
    if !element.is_empty() && !element.starts_with("Geo") && !element.starts_with("Edge") {
        return Err(refuse(words::A_GUIDE_OR_A_PATH_IS));
    }
    match pick_of(d, r, at)? {
        p @ (Pick::Sketch { .. } | Pick::Curve { .. } | Pick::Element { .. }) => Ok(p),
        _ => Err(refuse(words::A_GUIDE_OR_A_PATH_IS)),
    }
}

/// The feature a tool's call makes at its place (`before`: the feature it
/// replaces, else at the bar): `calls`, given whether there are bodies
/// there and what a join there builds on.
pub(crate) fn feature_of_call(
    d: &Doc,
    call: &pf::ToolCall,
    before: Option<ObjectId>,
) -> Result<Feature, RpcError> {
    let upto = match before {
        Some(f) => Upto::Before(f),
        None => Upto::Bar,
    };
    let has_bodies = !d.bodies(upto).is_empty();
    let order = d.model.doc.order();
    let at = match before {
        Some(f) => order.iter().position(|&o| o == f).unwrap_or(order.len()),
        None => d.at_bar(),
    };
    let join = || cad_features::join_bases(&d.model.doc, order, at);
    crate::calls::feature_of(d, call, before, has_bodies, &join)
        .ok_or_else(|| refuse(words::tool_is_not_built_from_a(&call.tool)))?
}

pub(crate) fn label_for(d: &Doc, base: &str) -> String {
    label_but(d, base, None)
}

/// The next free label of `base`, `own`'s own label not taken.
fn label_but(d: &Doc, base: &str, own: Option<ObjectId>) -> String {
    (1..)
        .map(|n| format!("{base}{n}"))
        .find(|l| {
            d.model
                .doc
                .objects()
                .all(|o| Some(o.id) == own || &o.label != l)
                // nor a body's the Base keeps: "Loft2" after "Loft1"
                && !crate::base::base_of(&d.model.doc)
                    .is_some_and(|(_, b)| b.rows.iter().any(|r| &r.label == l))
        })
        .expect("a free label")
}

/// What a feature of this kind is called before its numbers features
/// (`LABELS` of `builders`, `sweeps`, `dressups`, `holes`, `patterns`,
/// `bodyops` and `deletebody`): an extrude or a revolve by whether it
/// cuts, a hole by what it is ("M6 Clearance Hole", the kernel's label
/// base).
fn base_of(f: &Feature, cut: bool) -> Option<Cow<'static, str>> {
    Some(match f {
        Feature::Extrude(x) if x.surface => "Surface-Extrude".into(),
        Feature::Extrude(_) if cut => "Cut-Extrude".into(),
        Feature::Extrude(_) => "Boss-Extrude".into(),
        Feature::Revolve(r) if r.surface => "Surface-Revolve".into(),
        Feature::Revolve(_) if cut => "Cut-Revolve".into(),
        Feature::Revolve(_) => "Revolve".into(),
        Feature::Loft(l) if l.surface => "Surface-Loft".into(),
        Feature::Loft(_) if cut => "Cut-Loft".into(),
        Feature::Loft(_) => "Loft".into(),
        Feature::Sweep(s) if s.surface => "Surface-Sweep".into(),
        Feature::Sweep(_) if cut => "Cut-Sweep".into(),
        Feature::Sweep(_) => "Sweep".into(),
        Feature::Fillet(_) => "Fillet".into(),
        Feature::Chamfer(_) => "Chamfer".into(),
        Feature::Combine(_) => "Combine".into(),
        Feature::Mirror(_) => "Mirror".into(),
        Feature::Shell(_) => "Shell".into(),
        Feature::Draft(_) => "Draft".into(),
        Feature::Hole(h) => h.label_base().into(),
        Feature::DeleteBody(_) => "Delete Body".into(),
        // faces and edges moved on their body
        Feature::MoveBodies(x) if !x.faces.is_empty() => "Move Face".into(),
        Feature::Scale(x) if !x.faces.is_empty() => "Scale Face".into(),
        Feature::MoveBodies(_) => "Body-Move/Copy".into(),
        Feature::Scale(_) => "Scale".into(),
        Feature::LinearPattern(_) => "LPattern".into(),
        Feature::CircularPattern(_) => "CirPattern".into(),
        Feature::Datum(x) => datum_word(x).into(),
        Feature::Import(_) => "Import".into(),
        Feature::Base(_) => crate::base::NAME.into(),
        Feature::BaseFlange(_) => "Base-Flange".into(),
        Feature::EdgeFlange(_) => "Edge-Flange".into(),
        Feature::Hem(_) => "Hem".into(),
        Feature::NormalCut(_) => "Normal-Cut".into(),
        Feature::BreakCorner(_) => "Break-Corner".into(),
        Feature::CornerRelief(_) => "Corner-Relief".into(),
        Feature::BendNotch(_) => "Bend-Notch".into(),
        Feature::SketchedBend(_) => "Sketched-Bend".into(),
        Feature::Jog(_) => "Jog".into(),
        Feature::Tab(_) => "Tab".into(),
        Feature::ClosedCorner(_) => "Closed-Corner".into(),
        f @ (Feature::Boundary(_)
        | Feature::Fill(_)
        | Feature::Knit(_)
        | Feature::Bridge(_)
        | Feature::ProjectedCurve(_)) => crate::surfaces::label_base(f)?.into(),
        Feature::Cut(_)
        | Feature::Thicken(_)
        | Feature::OffsetSurface(_)
        | Feature::DeleteFace(_)
        | Feature::ExtendSurface(_)
        | Feature::RepairSurface(_)
        | Feature::SplitSurface(_) => crate::surfaceops::label_word(f, cut)?.into(),
        Feature::Sketch(_)
        | Feature::Component(_)
        | Feature::Mate(_)
        | Feature::ComponentPattern(_) => return None,
    })
}

/// A reference plane's, axis's or point's name before its number, its undo
/// step's and its refusals' (the kernel's `LABELS`, `UNDO`).
fn datum_word(x: &cad_features::Datum) -> &'static str {
    match x.kind() {
        cad_features::DatumKind::Plane => "Plane",
        cad_features::DatumKind::Axis => "Axis",
        cad_features::DatumKind::Point => "Point",
    }
}

/// The name of `id`'s kind as it built: Cut-Extrude for an extrude that
/// cut.
fn built_base(d: &Doc, id: ObjectId) -> Option<Cow<'static, str>> {
    let f = &d.model.doc.get(id)?.data;
    base_of(f, chosen(d, id) == Some(pf::Operation::Cut))
}

/// A feature whose kind is not what its name was made for (an extrude that came to cut, a fillet
/// made a chamfer) takes the next free name of what it is; a hole named by what it is says what it
/// is again ("M6 Clearance Hole1" made M8 is "M8 Clearance Hole1"), unless it was named otherwise
/// since (the kernel's label base). Inside the step that built it.
fn rename_for_kind(d: &mut Doc, id: ObjectId, was: Option<&str>) {
    let Some(now) = built_base(d, id) else {
        return;
    };
    if was == Some(&*now) {
        return;
    }
    if let Some(Feature::Hole(_)) = d.model.doc.get(id).map(|o| &o.data)
        && !was.is_some_and(|w| d.label_of(id).starts_with(w))
    {
        return;
    }
    let label = label_but(d, &now, Some(id));
    let _ = d.model.set(id, |o| o.label = label);
}

/// An extrude or a revolve set to Auto decides on the part where it goes
/// (`cad_features::decide`: just past its profile; `decide_revolve`: its
/// profile turned a little way round), what its build would, and keeps
/// what it decided: an edit before it never turns it into the other, and
/// its edit opens as what it is. Whatever its profile: a sketch, some of
/// its regions, a body's face (the kernel's `build_extrude` and
/// `build_revolve` probe from any). Left to its build when the profile
/// is not built.
fn decided(d: &Doc, f: &mut Feature, upto: Upto) {
    let profile = match &*f {
        Feature::Extrude(x) if x.operation == Operation::Auto => x.profile.clone(),
        Feature::Revolve(r) if r.operation == Operation::Auto => r.profile.clone(),
        _ => return,
    };
    // what it leaves alone decides nothing either, nor what
    // is not among those it is limited to (`decide`'s, `decide_revolve`'s)
    let before = cad_features::Bodies(d.bodies(upto).iter().cloned().collect()).without(f.apart());
    // a sketch as built: on its face where that is now (a sketch on a face
    // is on the face's plane as found again), its wires as built
    let sketch = |s: ObjectId| match d.model.doc.get(s).map(|o| &o.data) {
        Some(Feature::Sketch(sk)) => Some(cad_features::placed::as_built(
            sk,
            d.results.ok(s).map(|b| &**b),
        )),
        _ => None,
    };
    let wires = |s: ObjectId| d.results.ok(s).and_then(|b| b.wires().cloned());
    // a direction or a start plane on a reference plane or axis, and on a 3D curve, are read as the build reads them
    let datum = |x: ObjectId| d.results.ok(x).and_then(|b| b.datum().cloned());
    let curve = |c: ObjectId| match d.model.doc.get(c).map(|o| &o.data) {
        Some(Feature::ProjectedCurve(_) | Feature::Bridge(_)) => {
            d.results.ok(c).and_then(|b| match &**b {
                Built::Solid { tool, .. } => tool.clone(),
                _ => None,
            })
        }
        _ => None,
    };
    let cx = cad_features::Cx::new(&before, &sketch, &wires)
        .with_datums(&datum)
        .with_curves(&curve);
    let cancel = cad_occt::Cancel::new();
    let Ok((plane, profile, _)) =
        cad_features::resolve::profile_shape(&cx, &profile, 0, None, &cancel)
    else {
        return;
    };
    match f {
        Feature::Extrude(x) => {
            if let Ok(op) = cad_features::decide(0, x, &plane, &profile, &before, &cx) {
                x.operation = op;
            }
        }
        Feature::Revolve(r) => {
            if let Ok(op) = cad_features::decide_revolve(0, r, &plane, &profile, &cx, &cancel) {
                r.operation = op;
            }
        }
        _ => {}
    }
}

/// Whether an extrude or a revolve as built added or cut: what it was told,
/// or for `Auto` what its build did to the bodies it changed: material
/// added or taken away.
pub(crate) fn chosen(d: &Doc, id: ObjectId) -> Option<pf::Operation> {
    chosen_at(d, id, 0)
}

fn chosen_at(d: &Doc, id: ObjectId, depth: u32) -> Option<pf::Operation> {
    let o = d.model.doc.get(id)?;
    let told = match &o.data {
        // a surface adds nothing to a body and cuts nothing
        Feature::Extrude(Extrude { surface: true, .. })
        | Feature::Revolve(Revolve { surface: true, .. })
        | Feature::Loft(Loft { surface: true, .. })
        | Feature::Sweep(Sweep { surface: true, .. }) => return None,
        Feature::Extrude(x) => x.operation,
        Feature::Revolve(r) => r.operation,
        Feature::Loft(l) => l.operation,
        Feature::Sweep(s) => s.operation,
        Feature::Hole(_) => return Some(pf::Operation::Cut),
        // a Cut or a Combine does neither itself, but copies of one do
        Feature::Cut(_) if depth > 0 => return Some(pf::Operation::Cut),
        Feature::Combine(c) if depth > 0 => {
            return Some(if c.operation == cad_features::CombineOp::Add {
                pf::Operation::Add
            } else {
                pf::Operation::Cut
            });
        }
        // a pattern or a mirror of features does what the features do
        Feature::LinearPattern(LinearPattern {
            of: MirrorOf::Features { features },
            ..
        })
        | Feature::CircularPattern(CircularPattern {
            of: MirrorOf::Features { features },
            ..
        })
        | Feature::Mirror(Mirror {
            of: MirrorOf::Features { features },
            ..
        }) if depth < 64 => return chosen_at(d, *features.first()?, depth + 1),
        Feature::Thicken(t) => return crate::surfaceops::thicken_did(d, id, t),
        _ => return None,
    };
    match told {
        Operation::Add => return Some(pf::Operation::Add),
        Operation::Cut => return Some(pf::Operation::Cut),
        Operation::Auto => {}
    }
    if d.results.ok(id).is_none() {
        return Some(pf::Operation::Add);
    }
    // its tool's centre is no test: a thin wall's lies in its hollow
    let volume = |b: &cad_features::Body| b.shape.volume().map_or(0.0, f64::abs);
    let after = d.bodies(Upto::Through(id));
    let before = d.bodies(Upto::Before(id));
    let mut more = 0.0;
    for b in after.iter().filter(|b| b.changed_by == id) {
        more += volume(b) - before.get(b.id).map_or(0.0, volume);
    }
    for was in before.iter().filter(|b| after.get(b.id).is_none()) {
        more -= volume(was);
    }
    Some(if more >= 0.0 {
        pf::Operation::Add
    } else {
        pf::Operation::Cut
    })
}

/// How far `tool` goes from `from` along `dir` (unit): along the line
/// through `from` while it is inside, else as far as its vertices and
/// curves go that way (`extrudeends.farthest`, a thin wall's hollow
/// tool).
fn extent(tool: &cad_topo::NamedShape, from: [f64; 3], dir: [f64; 3]) -> f64 {
    let along = |p: [f64; 3]| (0..3).map(|k| (p[k] - from[k]) * dir[k]).sum::<f64>();
    let t = &tool.topology;
    let mut far = t.vertices.iter().map(|v| along(*v)).fold(0.0f64, f64::max);
    for (k, e) in t.edges.iter().enumerate() {
        if e.curve != 0
            && let Ok(points) = tool.shape.edge_points(k as u32 + 1, 12)
        {
            far = points.iter().map(|p| along(*p)).fold(far, f64::max);
        }
    }
    let at = |s: f64| {
        [
            from[0] + dir[0] * s,
            from[1] + dir[1] * s,
            from[2] + dir[2] * s,
        ]
    };
    let inside = |s: f64| tool.shape.classify(at(s), 1e-7) == Ok(cad_occt::State::In);
    let mut lo = (far * 1e-3).min(1e-3);
    if far <= 0.0 || !inside(lo) {
        return far;
    }
    let mut hi = far + 1.0;
    while hi - lo > 1e-9 * (1.0 + far) {
        let mid = 0.5 * (lo + hi);
        if inside(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo.min(far)
}

/// How far an extrude reaches from its profile as built, Direction 1's
/// then Direction 2's (`FeatureResult::reach`): where its
/// handle's dots go. A distance is its own; an end it stops at is
/// measured on its tool.
fn reach_of(d: &Doc, id: ObjectId, x: &Extrude) -> Vec<f64> {
    let tool = match d.results.ok(id).map(|b| &**b) {
        Some(Built::Solid { tool: Some(t), .. }) => Some(t),
        _ => None,
    };
    let (anchor, axis, _) = handle(d, id, None);
    // the way Direction 1 goes: its arrow's (the profile's normal) or,
    // reversed, the other
    let ahead = if x.end.signed() < 0.0 { -1.0 } else { 1.0 };
    let way = |end: &End, back: bool| -> Option<f64> {
        match end {
            End::Blind { length } | End::MidPlane { length } => Some(length.abs()),
            _ => {
                let (tool, from, axis) = (tool?, anchor?, axis?);
                let s = if back { -ahead } else { ahead };
                Some(extent(tool, from, axis.map(|a| a * s)))
            }
        }
    };
    let Some(first) = way(&x.end, false) else {
        return vec![];
    };
    let mut out = vec![first];
    if let Some(second) = &x.second {
        match way(second, true) {
            Some(r) => out.push(r),
            None => return vec![],
        }
    }
    out
}

/// The reply to a feature's build.
pub(crate) fn result(
    d: &Doc,
    id: ObjectId,
    report: &cad_model::RebuildReport,
    cancel: &cad_occt::Cancel,
) -> pf::FeatureResult {
    let mut recompute = d.recompute_result(report);
    // the same spec sent again rebuilds nothing, so the report names no failure:
    // a feature that still does not build says so all the same, or its tool
    // loses the reason (a value typed, then Tab)
    if let Some(Err(e)) = d.results.get(id).map(|b| &b.result)
        && !report.failed.contains(&id)
    {
        recompute
            .failures
            .push(cad_protocol::methods::doc::RecomputeFailure {
                object: d.name_of(id),
                message: sentence(d, id, &e.message),
                raw: detail_said(&e.detail, &sentence(d, id, &e.message).english()).0,
                elements: vec![],
            });
        recompute.ok = false;
    }
    let mut out = pf::FeatureResult {
        feature: d.name_of(id),
        recompute,
        operation: None,
        follows: vec![],
        refs: vec![],
        only: only_refs(d, id),
        anchor: None,
        axis: None,
        pivot: None,
        found: vec![],
        file: None,
        updated: None,
        pieces: vec![],
        reach: vec![],
        verdicts: Default::default(),
        named_before: None,
    };
    // a click on its preview named on the part before it as it lands
    out.named_before = names_before(d, id);
    let (anchor, axis, refs) = handle(d, id, Some(cancel));
    match d.model.doc.get(id).map(|o| &o.data) {
        // Cut and the surface tools on bodies
        Some(
            f @ (Feature::Cut(_)
            | Feature::Thicken(_)
            | Feature::OffsetSurface(_)
            | Feature::DeleteFace(_)
            | Feature::ExtendSurface(_)
            | Feature::RepairSurface(_)
            | Feature::SplitSurface(_)),
        ) => {
            out.refs = refs;
            out.anchor = anchor;
            out.axis = axis;
            crate::surfaceops::result_extra(d, id, f, &mut out);
            return out;
        }
        Some(
            Feature::EdgeFlange(_)
            | Feature::Hem(_)
            | Feature::BreakCorner(_)
            | Feature::CornerRelief(_)
            | Feature::BendNotch(_)
            | Feature::ClosedCorner(_),
        ) => {
            out.refs = refs;
            out.anchor = anchor;
            out.axis = axis;
            return out;
        }
        Some(Feature::Extrude(e)) => {
            out.operation = chosen(d, id);
            out.reach = reach_of(d, id, e);
        }
        Some(Feature::Revolve(_)) => out.operation = chosen(d, id),
        // what it adds or cuts, and its guides or path as the app lights
        // them (the kernel's `loftguides.placed`, `sweeps.placed_path`)
        Some(Feature::Loft(_) | Feature::Sweep(_)) => {
            out.operation = chosen(d, id);
            out.refs = refs;
            return out;
        }
        // what its copies do (none for copies of bodies, new bodies)
        Some(Feature::LinearPattern(p)) => {
            if matches!(p.of, MirrorOf::Features { .. }) {
                out.operation = chosen(d, id);
            }
            out.refs = refs.clone();
        }
        Some(Feature::CircularPattern(p)) => {
            if matches!(p.of, MirrorOf::Features { .. }) {
                out.operation = chosen(d, id);
            }
            out.pivot = line_of(d, id, &p.axis).map(|(q, _)| q);
        }
        // a mirror of features does what its copies do, as a pattern
        // (the kernel's `_extra`)
        Some(Feature::Mirror(m)) => {
            if matches!(m.of, MirrorOf::Features { .. }) {
                out.operation = chosen(d, id);
            }
        }
        Some(Feature::DeleteBody(_)) => out.refs = refs.clone(),
        // what it was given as the app lights it, a knit's open edges
        // (`_boundary_placed`, `knit_open_edges`)
        Some(Feature::Boundary(_) | Feature::Fill(_) | Feature::Knit(_)) => {
            out.refs = refs;
            return out;
        }
        Some(Feature::MoveBodies(x)) => {
            out.pivot = move_handle(d, id, x).and_then(|h| h.2);
            // the faces and edges it moves, for their box
            if !x.faces.is_empty() {
                out.refs = refs.clone();
            }
        }
        Some(Feature::Scale(x)) if !x.faces.is_empty() => out.refs = refs.clone(),
        // the edges a rounding carries on along: a fillet's and a
        // chamfer's alone
        Some(Feature::Fillet(Fillet { base, .. }) | Feature::Chamfer(Chamfer { base, .. })) => {
            out.follows = follows(d, id, *base, &refs);
            out.refs = refs;
        }
        Some(Feature::Shell(_) | Feature::Draft(_)) => out.refs = refs,
        // where it is: an axis's point and direction, a point's place
        Some(Feature::Datum(x)) => {
            if let Some((a, z)) = crate::refgeom::arrow(d, id, x) {
                out.anchor = Some(a);
                out.axis = Some(z);
            }
            return out;
        }
        _ => {}
    }
    if let Some(Feature::Draft(x)) = d.model.doc.get(id).map(|o| &o.data) {
        out.pivot = hinge(d, id, x).map(|(_, _, p)| p);
    }
    out.anchor = anchor;
    out.axis = axis;
    out
}

/// Faces a feature changes, as the app shows them: on the feature it
/// builds on (named on the part as built through it), each with its
/// outline; its handle on the first, pointing into the material.
fn placed_faces(
    d: &Doc,
    id: ObjectId,
    base: ObjectId,
    faces: &[Target],
) -> (Option<[f64; 3]>, Option<[f64; 3]>, Vec<pf::PlacedRef>) {
    let bodies = d.bodies(Upto::Through(base));
    let mut refs = vec![];
    let mut anchor = None;
    let mut axis = None;
    for f in faces {
        let f = found(d, id, f);
        let Some(body) = bodies.get(f.body) else {
            continue;
        };
        for local in cad_topo::resolve(&f.reference, &body.shape).all() {
            let Some(all) = bodies.index_in_all(body.id, Kind::Face, local) else {
                continue;
            };
            let t = &body.shape.topology;
            let info = t.faces[local as usize - 1];
            if anchor.is_none() {
                anchor = Some(info.centre);
                axis = Some(info.direction.map(|x| -x));
            }
            let mut points = vec![];
            for &e in t.edges_of_face(local) {
                if let Ok(p) = body.shape.shape.edge_points(e, 12) {
                    points.extend(p);
                }
            }
            refs.push(pf::PlacedRef {
                element: pf::ElementRef {
                    object: d.name_of(base),
                    element: ElementName::new(ElementKind::Face, all),
                },
                points,
                problem: None,
                label: None,
                body: None,
                met: None,
                joined: false,
                section: None,
                tension: None,
            });
        }
    }
    (anchor, axis, refs)
}

/// Where a draft's handle turns (the kernel's `_hinge`): the
/// first face's middle, the line it leans about (where its plane meets the
/// neutral plane) and a point on it; the axis the way a positive angle
/// turns the face as the draft leans it. None for a face that is not flat
/// or a neutral plane it is parallel to.
fn hinge(d: &Doc, id: ObjectId, x: &Draft) -> Option<([f64; 3], [f64; 3], [f64; 3])> {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let unit = |v: [f64; 3]| {
        let n = dot(v, v).sqrt();
        (n > 1e-9).then(|| v.map(|c| c / n))
    };
    let bodies = d.bodies(Upto::Through(x.base));
    let first = found(d, id, x.faces.first()?);
    let body = bodies.get(first.body)?;
    let local = cad_topo::resolve(&first.reference, &body.shape).one()?;
    let f = body.shape.topology.faces[local as usize - 1];
    if f.surface != 0 {
        return None;
    }
    let (p0, pull) = match &x.neutral {
        Pick::Plane { origin, normal } => (*origin, unit(*normal)?),
        Pick::Datum { datum } => {
            let p = crate::refgeom::placed_now(d, *datum)?;
            (p.frame.origin, unit(p.frame.z)?)
        }
        Pick::Element { target } => {
            let t = found(d, id, target);
            let b = bodies.get(t.body)?;
            let i = cad_topo::resolve(&t.reference, &b.shape).one()?;
            let s = cad_occt::geom::SurfaceHandle::of_face(&b.shape.shape, i)
                .and_then(|h| h.describe())
                .ok()?;
            let cad_occt::geom::Surface::Plane { frame } = s else {
                return None;
            };
            (frame.origin, unit(frame.z)?)
        }
        _ => return None,
    };
    let n = f.direction;
    let c = f.centre;
    let mut u = unit(cross(n, pull))?;
    let v = cross(u, n);
    let denom = dot(v, pull);
    if denom.abs() < 1e-9 {
        return None;
    }
    let k = -dot(sub(c, p0), pull) / denom;
    let pivot = [c[0] + v[0] * k, c[1] + v[1] * k, c[2] + v[2] * k];
    let side = if dot(sub(c, p0), pull) >= 0.0 {
        1.0
    } else {
        -1.0
    };
    let leans = if x.reversed != (x.angle < 0.0) {
        -1.0
    } else {
        1.0
    };
    if dot(cross(u, sub(c, pivot)), n) * side * leans > 0.0 {
        u = u.map(|c| -c);
    }
    Some((c, u, pivot))
}

/// A reference of feature `id` as its last build found it (its last
/// geometry), or as the model keeps it. A feature that
/// failed since reads it as its last good build found it, as its build
/// reads it (`Inputs::last`): what it lost is lost where it was last.
pub(crate) fn found<'a>(d: &'a Doc, id: ObjectId, t: &'a Target) -> &'a Target {
    match d.results.last_good(id) {
        Some(b) => b.found(t),
        None => t,
    }
}

/// Where a dress-up's edges were that the part before it no longer has:
/// each a polyline from its start through its middle to its end, as its
/// reference last saw it (`GetResult::missing`): as
/// feature `id`'s last good build found it.
fn missing_edges(d: &Doc, id: ObjectId, base: ObjectId, edges: &[Target]) -> Vec<Vec<[f64; 3]>> {
    let bodies = d.bodies(Upto::Through(base));
    edges
        .iter()
        .map(|e| found(d, id, e))
        .filter(|e| {
            bodies
                .get(e.body)
                .is_none_or(|b| cad_topo::resolve(&e.reference, &b.shape).all().is_empty())
        })
        .filter_map(|e| match e.reference.signature.points.as_slice() {
            [middle, start, end, ..] => Some(vec![*start, *middle, *end]),
            _ => None,
        })
        .collect()
}

/// A dress-up's base and edges; none for another feature.
fn dressup(d: &Doc, id: ObjectId) -> Option<(ObjectId, &[Target])> {
    match &d.model.doc.get(id)?.data {
        Feature::Fillet(f) => Some((f.base, &f.edges)),
        Feature::Chamfer(c) => Some((c.base, &c.edges)),
        _ => None,
    }
}

/// Where a failed feature went wrong in the model, lit while its card is
/// open (`ObjectStatus::Error`'s `blame`): where a
/// dress-up's lost edges were, or the one edge a dress-up of one does not
/// fit.
pub(crate) fn blame(d: &Doc, id: ObjectId) -> Vec<Vec<[f64; 3]>> {
    let Some((base, edges)) = dressup(d, id) else {
        return vec![];
    };
    let lost = missing_edges(d, id, base, edges);
    if !lost.is_empty() {
        return lost;
    }
    let fits = !matches!(
        d.results.get(id).map(|b| &b.result),
        Some(Err(e)) if edge_refusal(&e.summary).is_some()
    );
    if fits || edges.len() != 1 {
        return vec![];
    }
    let (_, _, refs, _) = placed_edges(d, id, base, edges);
    refs.into_iter().map(|r| r.points).collect()
}

/// Whether a shell or a draft lost a face it was given (a draft its
/// neutral plane's face too): the part before it no longer has it where
/// its last good build found it.
fn lost_a_face(d: &Doc, id: ObjectId) -> bool {
    let (base, faces, neutral) = match d.model.doc.get(id).map(|o| &o.data) {
        Some(Feature::Shell(x)) => (x.base, &x.faces, None),
        Some(Feature::Draft(x)) => (
            x.base,
            &x.faces,
            match &x.neutral {
                Pick::Element { target } => Some(target),
                _ => None,
            },
        ),
        _ => return false,
    };
    // a shell's faces kept solid and followed too
    let more: Vec<&Target> = match d.model.doc.get(id).map(|o| &o.data) {
        Some(Feature::Shell(x)) => x.solid.iter().chain(&x.follow).collect(),
        _ => vec![],
    };
    let bodies = d.bodies(Upto::Through(base));
    faces
        .iter()
        .chain(neutral)
        .chain(more)
        .map(|t| found(d, id, t))
        .any(|t| {
            bodies
                .get(t.body)
                .is_none_or(|b| cad_topo::resolve(&t.reference, &b.shape).all().is_empty())
        })
}

/// What a failed feature's card says, in the app's words: a dress-up
/// whose edges the model before it no longer has lost them, a shell or a
/// draft a face it was given; else the build's own sentence. The
/// engine's words stay behind Details.
pub(crate) fn sentence(d: &Doc, id: ObjectId, said: &Text) -> Text {
    sentence_of(d, id, said).mapped(&|t| crate::surfaceops::said(d, id, t))
}

/// What a failure's Details say: the app's
/// words alone, and OCCT's own words apart, for the log. The bridge passes an
/// OCCT exception on as its type and message ("StdFail_NotDone: BRep_API:
/// command not done"), which tells a user or an agent nothing they can act on,
/// so the build's report logs it (`Doc::recompute_result`) and no answer
/// carries it. The bridge's own sentence thrown through OCCT
/// ("Standard_Failure: cad-occt: …", or "cad: …" where the
/// surfaces put a user's sentence by its id, `cad_occt::surfaces::said`)
/// is the app's, kept in English unless the message already says it.
pub(crate) fn detail_said(detail: &str, message: &str) -> (String, Vec<String>) {
    let mut kept: Vec<String> = vec![];
    let mut occt = vec![];
    for line in detail.lines() {
        match occt_words(line) {
            None => kept.push(line.to_owned()),
            Some(rest) => match ["cad-occt: ", "cad: "]
                .iter()
                .find_map(|own| rest.strip_prefix(own))
                .map(|own| cad_occt::surfaces::message(own).english().trim().to_owned())
            {
                Some(own) if own.is_empty() || message.contains(&own) => {}
                Some(own) => kept.push(own),
                None => occt.push(line.to_owned()),
            },
        }
    }
    (kept.join("\n").trim().to_owned(), occt)
}

/// The words after an OCCT exception's type in `line` (`StdFail_NotDone: `,
/// `gp_VectorWithNullMagnitude: `: a package, `_`, a capitalised name), the
/// whole line where the bridge caught no type; `None` for any other line.
fn occt_words(line: &str) -> Option<&str> {
    if line == "an unknown C++ exception" {
        return Some(line);
    }
    let (head, rest) = line.split_once(": ")?;
    let (package, name) = head.split_once('_')?;
    let word = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    (word(package)
        && word(name)
        && package.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.starts_with(|c: char| c.is_ascii_uppercase()))
    .then_some(rest)
}

fn sentence_of(d: &Doc, id: ObjectId, said: &Text) -> Text {
    // what an Import did: a reference its file read anew no longer has, a
    // body it no longer makes
    if let Some(c) = crate::import::card(d, id) {
        return c.message;
    }
    if lost_a_face(d, id) {
        return words::A_FACE_IT_WAS_GIVEN_IS.into();
    }
    let Some((base, edges)) = dressup(d, id) else {
        return said.clone();
    };
    let lost = missing_edges(d, id, base, edges).len();
    let total = edges.len();
    if lost == 0 {
        return said.clone();
    }
    let what = if lost == total && total == 1 {
        words::ITS_EDGE.into()
    } else if lost == total {
        words::all_total_of_its_edges(total)
    } else {
        words::lost_of_its_total_edges(lost, total)
    };
    words::it_lost_what_when_the_model(what)
}

/// What a dress-up refused for its edges says of each edge that is to
/// blame, from the failure's summary: its radius or size too big for it, or
/// faces that meet smoothly along it; `None` for a failure no edge alone is to
/// blame for.
fn edge_refusal(summary: &cad_words::Text) -> Option<cad_words::Msg> {
    use cad_words::features::{dressup, hole, profile, shell};
    let too_big = [
        dressup::THE_RADIUS_DOES_NOT_FIT,
        dressup::THE_SIZE_DOES_NOT_FIT,
        hole::DOES_NOT_FIT,
        profile::DOES_NOT_FIT,
        shell::DOES_NOT_FIT,
        words::DOES_NOT_FIT,
    ];
    if too_big.into_iter().any(|m| summary.is(m)) {
        Some(words::DOES_NOT_FIT)
    } else if summary.is(dressup::NO_CORNER_TO_ROUND) {
        Some(words::NO_CORNER_TO_ROUND)
    } else {
        None
    }
}

/// How long a refused dress-up's edges are tried one by one, all of them
/// together: what is said of a few of them is worth no more.
const ALONE: std::time::Duration = std::time::Duration::from_secs(1);

/// The edges a dress-up that does not fit does not fit (`PlacedRef`'s
/// "does not fit"): each tried alone on what it builds on; one edge
/// alone is the one. `owners`: which edge each ref is.
///
/// Each is a build of its own on the whole body, so a fillet of hundreds of
/// edges that was refused spent a minute here, again at each step of its
/// preview, and no stop reached it. It stops at `cancel`, and
/// after [`ALONE`] the rest go unsaid: the failure itself says the size does
/// not fit.
fn not_fitting(
    d: &Doc,
    id: ObjectId,
    refs: &mut [pf::PlacedRef],
    owners: &[usize],
    cancel: &cad_occt::Cancel,
) {
    let Some(Err(e)) = d.results.get(id).map(|b| &b.result) else {
        return;
    };
    let Some(word) = edge_refusal(&e.summary) else {
        return;
    };
    let Some(o) = d.model.doc.get(id) else {
        return;
    };
    let (base, edges) = match &o.data {
        Feature::Fillet(f) => (f.base, &f.edges),
        Feature::Chamfer(c) => (c.base, &c.edges),
        _ => return,
    };
    if edges.len() == 1 {
        for r in refs.iter_mut() {
            r.problem = Some(word.into());
        }
        return;
    }
    let bodies = cad_features::Bodies(d.bodies(Upto::Through(base)).iter().cloned().collect());
    // each edge read as its build reads it: where its last good build
    // found it
    let last = d.results.last_good(id).map_or(&[][..], |b| b.refs());
    let began = std::time::Instant::now();
    for (k, edge) in edges.iter().enumerate() {
        if !owners.contains(&k) {
            continue;
        }
        if cancel.is_cancelled() || began.elapsed() > ALONE {
            return;
        }
        let cx = cad_features::Cx::of(&bodies).with_last(last);
        let fits = match &o.data {
            Feature::Fillet(f) => {
                let alone = Fillet {
                    edges: vec![edge.clone()],
                    radii: vec![],
                    ..f.clone()
                };
                cad_features::fillet(id.0, &alone, &cx, cancel).is_ok()
            }
            Feature::Chamfer(c) => {
                let alone = Chamfer {
                    edges: vec![edge.clone()],
                    ..c.clone()
                };
                cad_features::chamfer(id.0, &alone, &cx, cancel).is_ok()
            }
            _ => true,
        };
        // (stopped in the middle of one, which says nothing of it)
        if !fits && !cancel.is_cancelled() {
            for (r, _) in refs.iter_mut().zip(owners).filter(|(_, o)| **o == k) {
                r.problem = Some(word.into());
            }
        }
    }
}

/// The edges a fillet or chamfer carries on along besides those picked
/// (`FeatureResult::follows`): OCCT goes on along edges that meet the
/// picked ones tangentially, and each round face it made names the edge
/// it was generated from. On the part before it.
fn follows(d: &Doc, id: ObjectId, base: ObjectId, picked: &[pf::PlacedRef]) -> Vec<ElementName> {
    let Some(Built::Solid { bodies: after, .. }) = d.results.ok(id).map(|b| &**b) else {
        return vec![];
    };
    let before = d.bodies(Upto::Through(base));
    // a face picked stands for all its edges: they are picked, not carried on
    // along
    let mut of_faces: Vec<u32> = vec![];
    for r in picked {
        let Some((ElementKind::Face, all)) = r.element.element.parse() else {
            continue;
        };
        let Some((b, local)) = before.locate(Kind::Face, all) else {
            continue;
        };
        for &e in b.shape.topology.edges_of_face(local) {
            if let Some(i) = before.index_in_all(b.id, Kind::Edge, e) {
                of_faces.push(i);
            }
        }
    }
    let mut out: Vec<u32> = vec![];
    for b in after.iter() {
        let Some(was) = before.get(b.id) else {
            continue;
        };
        for face in b.shape.faces.iter().filter(|f| f.made_by == id.0) {
            let Some(from) = b.shape.derivation.get(&face.id) else {
                continue;
            };
            for src in &from.sources {
                let Some(local) = was.shape.index_of(Kind::Edge, *src) else {
                    continue;
                };
                let Some(all) = before.index_in_all(was.id, Kind::Edge, local) else {
                    continue;
                };
                let name = ElementName::new(ElementKind::Edge, all);
                if !out.contains(&all)
                    && !of_faces.contains(&all)
                    && !picked.iter().any(|r| r.element.element == name)
                {
                    out.push(all);
                }
            }
        }
    }
    out.sort_unstable();
    out.into_iter()
        .map(|i| ElementName::new(ElementKind::Edge, i))
        .collect()
}

/// A dress-up's handle (where and which way), its edges as placed, and
/// which of the edges it was given each is.
type Placed = (
    Option<[f64; 3]>,
    Option<[f64; 3]>,
    Vec<pf::PlacedRef>,
    Vec<usize>,
);

/// A dress-up's edges as the app shows them (on the feature it builds on,
/// with their polylines), its handle at the first, and which of `edges`
/// each is (a split edge is several).
/// The deflection the app asks the view's meshes at (its `TESSELLATION_MM`).
pub(crate) const DRAWN_DEFLECTION: f64 = 0.05;

/// Edge `e`'s points as the app lights a tool's pick of it: as the view draws
/// the edge, by deflection for the shape's size, so a tight bend has points
/// where it bends; 24 at equal lengths where that gives none, its ends where
/// that fails. 24 or 12 at equal lengths alone cut straight across a hull's
/// tight nose, lit as a chord beside the curve.
pub(crate) fn lit_edge(s: &cad_occt::Shape, e: u32) -> Vec<[f64; 3]> {
    cad_features::drawn_edge(s, e, &[], DRAWN_DEFLECTION)
        .filter(|p| p.len() >= 2)
        .or_else(|| cad_occt::sweeps::edge_discretized(s, e, 24).ok())
        .unwrap_or_else(|| s.edge_points(e, 2).unwrap_or_default())
}

fn placed_edges(d: &Doc, id: ObjectId, base: ObjectId, edges: &[Target]) -> Placed {
    // named on the part as built through the feature it builds on
    let bodies = d.bodies(Upto::Through(base));
    if bodies.is_empty() {
        return (None, None, vec![], vec![]);
    }
    let mut refs = vec![];
    let mut owners = vec![];
    let mut anchor = None;
    let mut axis = None;
    // each body's rims a seam splits, asked once
    let mut rims = std::collections::HashMap::new();
    for (k, e) in edges.iter().enumerate() {
        let e = found(d, id, e);
        let Some(body) = bodies.get(e.body) else {
            continue;
        };
        for local in cad_topo::resolve(&e.reference, &body.shape).all() {
            let t = &body.shape.topology;
            // a face standing for its edges: the face,
            // its handle on its first edge
            if e.kind() == Kind::Face {
                let Some(all) = bodies.index_in_all(body.id, Kind::Face, local) else {
                    continue;
                };
                let face = t.faces[local as usize - 1];
                if anchor.is_none()
                    && let Some(&first) = t.edges_of_face(local).first()
                {
                    anchor = Some(t.edges[first as usize - 1].middle);
                    axis = Some(if face.surface == 0 {
                        face.direction
                    } else {
                        [0.0, 0.0, 1.0]
                    });
                }
                refs.push(pf::PlacedRef {
                    element: pf::ElementRef {
                        object: d.name_of(base),
                        element: ElementName::new(ElementKind::Face, all),
                    },
                    points: vec![face.centre],
                    problem: None,
                    label: None,
                    body: None,
                    met: None,
                    joined: false,
                    section: None,
                    tension: None,
                });
                owners.push(k);
                continue;
            }
            let Some(all) = bodies.index_in_all(body.id, Kind::Edge, local) else {
                continue;
            };
            let info = t.edges[local as usize - 1];
            if anchor.is_none() {
                anchor = Some(info.middle);
                let mut n = [0.0f64; 3];
                for &face in t.faces_of_edge(local) {
                    let fi = t.faces[face as usize - 1];
                    if fi.surface == 0 {
                        for (x, d) in n.iter_mut().zip(fi.direction) {
                            *x += d;
                        }
                    }
                }
                let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                axis = Some(if len > 1e-12 {
                    n.map(|x| x / len)
                } else {
                    [0.0, 0.0, 1.0]
                });
            }
            // as the view draws it, not only its ends: the app knows a held
            // edge by where it runs, under whatever name the view gives it, and a curve's ends say nothing of that
            let reads_as = rims.entry(body.id).or_insert_with(|| {
                cad_occt::sketch::seam_split_edges(&body.shape.shape).unwrap_or_default()
            });
            let points =
                cad_features::drawn_edge(&body.shape.shape, local, reads_as, DRAWN_DEFLECTION)
                    .unwrap_or_else(|| vec![info.start, info.end]);
            refs.push(pf::PlacedRef {
                element: pf::ElementRef {
                    object: d.name_of(base),
                    element: ElementName::new(ElementKind::Edge, all),
                },
                points,
                problem: None,
                label: None,
                body: None,
                met: None,
                joined: false,
                section: None,
                tension: None,
            });
            owners.push(k);
        }
    }
    (anchor, axis, refs, owners)
}

/// The bodies a feature is limited to (`Feature::only`) as the app shows them:
/// each by its lasting id, as the part before the feature calls it and its
/// faces say there; one gone from there, so.
fn only_refs(d: &Doc, id: ObjectId) -> Vec<pf::PlacedRef> {
    let only = d.model.doc.get(id).map_or(&[][..], |o| o.data.only());
    if only.is_empty() {
        return vec![];
    }
    let before = d.bodies(Upto::Before(id));
    only.iter()
        .map(|b| {
            let mut r = crate::surfaceops::body_ref(d, &before, *b);
            if before.get(*b).is_none() {
                let (label, problem) = match deleted_by(d, id, *b) {
                    Some(by) => (removed_label(d, by, *b), pf::LOST_DELETED),
                    None => (crate::bodies::label_of(d, *b), pf::LOST_MISSING),
                };
                r.label = (!label.is_empty()).then_some(label);
                r.problem = Some(cad_words::Text::verbatim(problem));
            }
            r
        })
        .collect()
}

/// Where a feature's handle goes, and a dress-up's edges as the app shows
/// them: with `marks`, those that do not fit said so (`not_fitting`, which
/// builds and is stopped by it).
pub(crate) fn handle(
    d: &Doc,
    id: ObjectId,
    marks: Option<&cad_occt::Cancel>,
) -> (Option<[f64; 3]>, Option<[f64; 3]>, Vec<pf::PlacedRef>) {
    let Some(o) = d.model.doc.get(id) else {
        return (None, None, vec![]);
    };
    match &o.data {
        // an extrude's arrow along its profile's normal, whichever way it
        // goes: its call's distance is negative the other way, and the app
        // puts the dot at the distance along the arrow, so an arrow turned
        // here as well put a reversed extrude's dots on the wrong sides
        // (FreeCAD's engine's `profile_frame` the same)
        Feature::Extrude(e) => {
            let middle = |(low, high): ([f64; 3], [f64; 3])| {
                [
                    0.5 * (low[0] + high[0]),
                    0.5 * (low[1] + high[1]),
                    0.5 * (low[2] + high[2]),
                ]
            };
            let (anchor, normal) = match &e.profile {
                Profile::Sketch(s) | Profile::Regions { sketch: s, .. } => {
                    // the sketch's plane as built (on its face, where that
                    // is now)
                    let normal = match d.model.doc.get(*s).map(|o| &o.data) {
                        Some(Feature::Sketch(sketch)) => d
                            .results
                            .ok(*s)
                            .and_then(|b| b.placed())
                            .map_or(sketch.plane.normal, |p| p.plane.normal),
                        _ => [0.0, 0.0, 1.0],
                    };
                    let anchor = d
                        .results
                        .ok(*s)
                        .and_then(|b| b.wires())
                        .and_then(|w| w.shape.bound_box().ok())
                        .map(middle);
                    (anchor, normal)
                }
                // a face: where it is now, as the feature found it
                Profile::Face {
                    face: Pick::Element { target },
                } => {
                    let target = found(d, id, target);
                    let bodies = d.bodies(Upto::Before(id));
                    let at = bodies.get(target.body).and_then(|b| {
                        let i = cad_topo::resolve(&target.reference, &b.shape).one()?;
                        Some(b.shape.topology.faces[i as usize - 1])
                    });
                    match at {
                        Some(f) => (Some(f.centre), f.direction),
                        None => (None, [0.0, 0.0, 1.0]),
                    }
                }
                // curves picked: their middle, and the plane they lie in
                Profile::Curves { rows, along } => curves_frame(d, id, rows, along.as_ref()),
                Profile::Face { .. } | Profile::Curve(_) => (None, [0.0, 0.0, 1.0]),
            };
            // a direction picked and where it starts: the
            // arrow along the way it goes, from the profile where it starts
            let (anchor, normal) = started_frame(d, id, e, anchor, normal);
            (anchor, Some(normal), vec![])
        }
        Feature::Fillet(_) | Feature::Chamfer(_) => {
            let (base, edges) = match &o.data {
                Feature::Fillet(f) => (f.base, &f.edges),
                Feature::Chamfer(c) => (c.base, &c.edges),
                _ => unreachable!("matched above"),
            };
            let (anchor, axis, mut refs, owners) = placed_edges(d, id, base, edges);
            if let Some(cancel) = marks {
                not_fitting(d, id, &mut refs, &owners, cancel);
            }
            (anchor, axis, refs)
        }
        // the faces it opens, then those kept solid and those the walls
        // follow, in its call's order
        Feature::Shell(x) => {
            let (anchor, axis, mut refs) = placed_faces(d, id, x.base, &x.faces);
            for more in [&x.solid, &x.follow] {
                refs.extend(placed_faces(d, id, x.base, more).2);
            }
            (anchor, axis, refs)
        }
        Feature::DeleteBody(x) => (None, None, deleted_refs(d, id, x)),
        Feature::Combine(x) => (None, None, combined_refs(d, id, x)),
        // faces and edges moved on their body, as the
        // part before it has them
        Feature::Scale(x) if !x.faces.is_empty() => {
            let (refs, _) =
                crate::surfaceops::placed_elements(d, id, &x.faces, Upto::Before(id), true);
            (None, None, refs)
        }
        // whole bodies scaled: as a Move/Copy's, so the app finds them in
        // the part before it
        Feature::Scale(x) => (None, None, moved_refs(d, id, &x.bodies)),
        Feature::MoveBodies(x) => {
            let refs = if x.faces.is_empty() {
                moved_refs(d, id, &x.bodies)
            } else {
                crate::surfaceops::placed_elements(d, id, &x.faces, Upto::Before(id), true).0
            };
            match move_handle(d, id, x) {
                Some((anchor, axis, _)) => (Some(anchor), Some(axis), refs),
                None => (None, None, refs),
            }
        }
        // from the middle of what it copies along Direction 1, each
        // direction a unit from it (the kernel's `directions`)
        Feature::LinearPattern(p) => {
            let centre = seed_centre(d, id, &p.of);
            let base = o.data.base();
            let mut refs = vec![];
            let mut axis = None;
            for x in std::iter::once(&p.first).chain(&p.second) {
                let Some((_, v)) = line_of(d, id, &x.direction) else {
                    continue;
                };
                axis.get_or_insert(v);
                if let Some(c) = centre {
                    refs.push(pf::PlacedRef {
                        element: ref_of(d, id, base, &x.direction),
                        points: vec![c, [c[0] + v[0], c[1] + v[1], c[2] + v[2]]],
                        problem: None,
                        label: None,
                        body: None,
                        met: None,
                        joined: false,
                        section: None,
                        tension: None,
                    });
                }
            }
            (centre, axis, refs)
        }
        // the middle of what it copies, turned round its axis the way its
        // copies go (the kernel's `circular_handle`)
        Feature::CircularPattern(p) => {
            let centre = seed_centre(d, id, &p.of);
            let axis =
                line_of(d, id, &p.axis).map(|(_, v)| if p.reversed { v.map(|x| -x) } else { v });
            (centre, axis, vec![])
        }
        // its first place and the way the drill goes (the kernel's arrow)
        Feature::Hole(h) => {
            let bodies = d.bodies(Upto::Before(id));
            let first = match &h.at {
                HoleAt::Sketch { sketch } => match d.model.doc.get(*sketch).map(|o| &o.data) {
                    Some(Feature::Sketch(s)) => {
                        cad_features::hole_places(s).first().map(|(p, _)| {
                            let n = s.plane.normal;
                            let on = s.on.as_ref().map(|o| o.face.body);
                            let body = cad_features::body_of_places(bodies.iter(), on, *p, n);
                            (*p, n, body)
                        })
                    }
                    _ => None,
                },
                HoleAt::Face { face, points } => {
                    let t = found(d, id, face);
                    flat_frame(d, t, Upto::Before(id)).and_then(|fr| {
                        let p = cad_features::on_frame(&fr, *points.first()?);
                        Some((p, fr[3], bodies.get(t.body)))
                    })
                }
                // its own sketch on its face, where that is now
                HoleAt::Positions { sketch } => {
                    crate::sketch_model::current(d, *sketch).and_then(|s| {
                        cad_features::hole_places(&s).first().map(|(p, _)| {
                            let n = s.plane.normal;
                            let on = s.on.as_ref().map(|o| o.face.body);
                            let body = cad_features::body_of_places(bodies.iter(), on, *p, n);
                            (*p, n, body)
                        })
                    })
                }
            };
            match first {
                Some((p, n, body)) => {
                    let drill = cad_features::drill_direction(body.map(|b| &b.shape), p, n);
                    (Some(p), Some(drill), vec![])
                }
                None => (None, None, vec![]),
            }
        }
        Feature::Draft(x) => {
            let (anchor, axis, refs) = placed_faces(d, id, x.base, &x.faces);
            match hinge(d, id, x) {
                Some((c, u, _)) => (Some(c), Some(u), refs),
                None => (anchor, axis, refs),
            }
        }
        // no handle: the middle of what it made (the kernel's
        // `centre_of`), its guides as the app lights them
        Feature::Loft(l) => {
            // its curve rows, what each came to, then its guides, each saying
            // which guide it is part of as the build read them
            let mut refs = crate::surfaces::loft_rows(d, id, &o.data);
            let failed;
            let read_of: &[cad_features::Met] = match d.results.ok(id).map(|b| &**b) {
                Some(Built::Solid { met, .. }) => met.get(l.profiles.len()..).unwrap_or(&[]),
                _ => {
                    failed = guides_read(d, id, &o.data);
                    &failed
                }
            };
            let mut rims = crate::surfaces::Rims::new();
            for (k, g) in l.guides.iter().enumerate() {
                let read = read_of.get(k);
                // one a row, as the box has them: a 3D sketch's curve too, which
                // `placed_curves` leaves out
                let mut rows = placed_curves(d, id, o.data.base(), std::slice::from_ref(g), true);
                if rows.is_empty() {
                    rows.push(pf::PlacedRef {
                        element: ref_of(d, id, o.data.base(), g),
                        points: crate::surfaces::points_of(d, id, g, &mut rims),
                        problem: None,
                        label: None,
                        body: None,
                        met: None,
                        joined: false,
                        section: None,
                        tension: None,
                    });
                }
                for mut r in rows {
                    r.joined = read.is_some_and(|m| m.joined);
                    r.section = read.and_then(|m| m.section);
                    refs.push(r);
                }
            }
            (tool_centre(d, id), Some([0.0, 0.0, 1.0]), refs)
        }
        // where its profile is (the kernel's `sweeps._centre`), its path's
        // curves as the app lights them (none for a whole sketch)
        Feature::Sweep(s) => (
            sweep_centre(d, id, s),
            Some([0.0, 0.0, 1.0]),
            placed_curves(d, id, o.data.base(), &s.path, false),
        ),
        // where its sheet is, square to its sketch
        Feature::BaseFlange(_) => (tool_centre(d, id), Some([0.0, 0.0, 1.0]), vec![]),
        Feature::EdgeFlange(x) => crate::sheets::handle(d, id, x),
        Feature::Hem(x) => crate::sheets::corners_handle(d, id, x.base, &x.edges),
        Feature::NormalCut(_) | Feature::SketchedBend(_) | Feature::Jog(_) | Feature::Tab(_) => {
            (None, Some([0.0, 0.0, 1.0]), vec![])
        }
        Feature::BreakCorner(x) => crate::sheets::corners_handle(d, id, x.base, &x.edges),
        Feature::CornerRelief(x) => crate::sheets::corners_handle(d, id, x.base, &x.corners),
        Feature::BendNotch(x) => crate::sheets::corners_handle(d, id, x.base, &x.bends),
        Feature::ClosedCorner(x) => crate::sheets::corners_handle(d, id, x.base, &x.faces),
        f @ (Feature::Cut(_)
        | Feature::Thicken(_)
        | Feature::OffsetSurface(_)
        | Feature::DeleteFace(_)
        | Feature::ExtendSurface(_)
        | Feature::RepairSurface(_)
        | Feature::SplitSurface(_)) => crate::surfaceops::handle(d, id, f),
        f => crate::surfaces::handle(d, id, f).unwrap_or((None, None, vec![])),
    }
}

/// The middle of the box of what a feature made of its own (its tool): a
/// loft's handle, where it has none (the kernel's `centre_of`).
pub(crate) fn tool_centre(d: &Doc, id: ObjectId) -> Option<[f64; 3]> {
    let Some(Built::Solid { tool: Some(t), .. }) = d.results.last_good(id).map(|b| &**b) else {
        return None;
    };
    let (low, high) = t.shape.bound_box().ok()?;
    Some([
        0.5 * (low[0] + high[0]),
        0.5 * (low[1] + high[1]),
        0.5 * (low[2] + high[2]),
    ])
}

/// Where a sweep's profile is (the kernel's `sweeps._centre`): inside the
/// biggest region picked, the middle of its sketch's curves, or of the
/// face.
fn sweep_centre(d: &Doc, id: ObjectId, s: &Sweep) -> Option<[f64; 3]> {
    let middle = |lo: [f64; 3], hi: [f64; 3]| {
        [
            0.5 * (lo[0] + hi[0]),
            0.5 * (lo[1] + hi[1]),
            0.5 * (lo[2] + hi[2]),
        ]
    };
    match &s.profile {
        Profile::Regions {
            sketch,
            regions,
            bounds,
        } if !regions.is_empty() => {
            region_anchor(d, *sketch, &regions_held(d, *sketch, regions, bounds))
        }
        Profile::Sketch(sketch) | Profile::Regions { sketch, .. } => {
            let w = d.results.ok(*sketch)?.wires()?;
            let (low, high) = w.shape.bound_box().ok()?;
            Some(middle(low, high))
        }
        Profile::Face {
            face: Pick::Element { target },
        } => {
            let target = found(d, id, target);
            let bodies = d.bodies(Upto::Before(id));
            let b = bodies.get(target.body)?;
            let i = cad_topo::resolve(&target.reference, &b.shape).one()?;
            let f = b.shape.topology.faces[i as usize - 1];
            Some(middle(f.low, f.high))
        }
        Profile::Curves { rows, .. } => curves_frame(d, id, rows, None).0,
        Profile::Face { .. } | Profile::Curve(_) => None,
    }
}

/// An extrude of curves' arrow: the middle of their box
/// and the way it goes, a direction picked or as they lie, read as the build
/// reads them (`cad_features::curves_extrude_frame`), so the arrow is
/// the way it builds; Z from the origin where they cannot be read.
/// An extrude's arrow once its direction and start are taken: along the direction picked, turned to its profile's
/// normal's side, and moved along it to where it starts, as the build
/// takes them (`cad_features::extrude`'s `way_of`, `started`). As it
/// was where the view cannot place them.
fn started_frame(
    d: &Doc,
    id: ObjectId,
    e: &Extrude,
    anchor: Option<[f64; 3]>,
    normal: [f64; 3],
) -> (Option<[f64; 3]>, [f64; 3]) {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let unit = |v: [f64; 3]| {
        let l = dot(v, v).sqrt();
        if l > 1e-12 { v.map(|c| c / l) } else { v }
    };
    let n = unit(normal);
    let mut way = n;
    if let Some((_, v)) = e.direction.as_ref().and_then(|p| line_of(d, id, p)) {
        let v = unit(v);
        let along = dot(v, n);
        if along.abs() > 1e-6 {
            way = if along < 0.0 { v.map(|c| -c) } else { v };
        }
    }
    let Some(at) = anchor else {
        return (None, way);
    };
    let shift = match &e.start {
        cad_features::Start::Sketch => 0.0,
        cad_features::Start::Offset { distance } => distance / dot(way, n),
        cad_features::Start::Plane { plane } => match line_of(d, id, plane) {
            Some((origin, facing)) if dot(way, unit(facing)).abs() > 1e-9 => {
                let facing = unit(facing);
                let off = [origin[0] - at[0], origin[1] - at[1], origin[2] - at[2]];
                dot(off, facing) / dot(way, facing)
            }
            _ => 0.0,
        },
    };
    let moved = [
        at[0] + way[0] * shift,
        at[1] + way[1] * shift,
        at[2] + way[2] * shift,
    ];
    (Some(moved), way)
}

fn curves_frame(
    d: &Doc,
    id: ObjectId,
    rows: &[cad_features::Meeting],
    along: Option<&Pick>,
) -> (Option<[f64; 3]>, [f64; 3]) {
    let before = cad_features::Bodies(d.bodies(Upto::Before(id)).iter().cloned().collect());
    let sketch = |s: ObjectId| match d.model.doc.get(s).map(|o| &o.data) {
        Some(Feature::Sketch(sk)) => Some(cad_features::placed::as_built(
            sk,
            d.results.ok(s).map(|b| &**b),
        )),
        _ => None,
    };
    let wires = |s: ObjectId| d.results.ok(s).and_then(|b| b.wires().cloned());
    let datum = |x: ObjectId| d.results.ok(x).and_then(|b| b.datum().cloned());
    let curve = |c: ObjectId| match d.model.doc.get(c).map(|o| &o.data) {
        Some(Feature::ProjectedCurve(_) | Feature::Bridge(_)) => {
            d.results.ok(c).and_then(|b| match &**b {
                Built::Solid { tool, .. } => tool.clone(),
                _ => None,
            })
        }
        _ => None,
    };
    let cx = cad_features::Cx::new(&before, &sketch, &wires)
        .with_datums(&datum)
        .with_curves(&curve);
    match cad_features::curves_extrude_frame(id.0, &cx, rows, along) {
        Some((centre, way)) => (Some(centre), way),
        None => (None, [0.0, 0.0, 1.0]),
    }
}

/// How a Loft's or a Velar's guide rows read, one a row, when its build failed: a failed build says nothing of them, and the box would
/// number every row a guide while the failure's message numbers them as the
/// build read them. Empty for any other feature, or where they cannot be read.
pub(crate) fn guides_read(d: &Doc, id: ObjectId, f: &Feature) -> Vec<cad_features::Met> {
    let before = cad_features::Bodies(d.bodies(Upto::Before(id)).iter().cloned().collect());
    let sketch = |s: ObjectId| match d.model.doc.get(s).map(|o| &o.data) {
        Some(Feature::Sketch(sk)) => Some(cad_features::placed::as_built(
            sk,
            d.results.ok(s).map(|b| &**b),
        )),
        _ => None,
    };
    let wires = |s: ObjectId| d.results.ok(s).and_then(|b| b.wires().cloned());
    let datum = |x: ObjectId| d.results.ok(x).and_then(|b| b.datum().cloned());
    let curve = |c: ObjectId| match d.model.doc.get(c).map(|o| &o.data) {
        Some(Feature::ProjectedCurve(_) | Feature::Bridge(_)) => {
            d.results.ok(c).and_then(|b| match &**b {
                Built::Solid { tool, .. } => tool.clone(),
                _ => None,
            })
        }
        _ => None,
    };
    let cx = cad_features::Cx::new(&before, &sketch, &wires)
        .with_datums(&datum)
        .with_curves(&curve);
    match f {
        Feature::Loft(l) if !l.guides.is_empty() => cad_features::loft_guides_read(&cx, l),
        Feature::Fill(x) if x.velar && !x.guides.is_empty() => {
            cad_features::velar::velar_guides_read(id.0, x, &cx)
        }
        _ => vec![],
    }
}

/// A loft's guides or a sweep's path as the app names and lights them
/// (the kernel's `loftguides.placed`, `sweeps.placed_path`): each pick as
/// `ref_of` names it, with points along its curves where they are now;
/// a whole sketch's only where `wholes` (a sweep's whole sketch is no
/// curve of its own to light).
fn placed_curves(
    d: &Doc,
    id: ObjectId,
    base: Option<ObjectId>,
    picks: &[Pick],
    wholes: bool,
) -> Vec<pf::PlacedRef> {
    // each edge as the view draws it (`lit_edge`)
    let along = |s: &cad_occt::Shape, edges: &mut dyn Iterator<Item = u32>| {
        let mut out = vec![];
        for e in edges {
            out.extend(lit_edge(s, e));
        }
        out
    };
    let mut refs = vec![];
    for p in picks {
        let points = match p {
            Pick::Sketch { sketch } => {
                if !wholes {
                    continue;
                }
                match d.results.ok(*sketch).and_then(|b| b.wires()) {
                    Some(w) => along(&w.shape, &mut (1..=w.edges.len() as u32)),
                    None => vec![],
                }
            }
            Pick::Curve { sketch, tag } => match d.results.ok(*sketch).and_then(|b| b.wires()) {
                Some(w) => {
                    let e = w.index_of(Kind::Edge, cad_features::curve_edge_id(sketch.0, *tag));
                    along(&w.shape, &mut e.into_iter())
                }
                None => vec![],
            },
            Pick::Element { target } => {
                let target = found(d, id, target);
                let bodies = d.bodies(Upto::Before(id));
                match bodies.get(target.body) {
                    Some(b) => {
                        let e = cad_topo::resolve(&target.reference, &b.shape).one();
                        along(&b.shape.shape, &mut e.into_iter())
                    }
                    None => vec![],
                }
            }
            _ => continue,
        };
        refs.push(pf::PlacedRef {
            element: ref_of(d, id, base, p),
            points,
            problem: None,
            label: None,
            body: None,
            met: None,
            joined: false,
            section: None,
            tension: None,
        });
    }
    refs
}

/// Binds the feature's inputs named in `expressions` to the variables and
/// unbinds the rest (an input left out is a value again).
fn bind_inputs(
    m: &mut cad_model::Model<Feature>,
    id: ObjectId,
    expressions: &pf::Expressions,
) -> Result<(), RpcError> {
    let had: Vec<String> = m
        .doc
        .get(id)
        .map(|o| o.bindings.exprs.keys().cloned().collect())
        .unwrap_or_default();
    for path in had.iter().filter(|p| !expressions.contains_key(*p)) {
        m.bind(id, path, None).map_err(|e| refuse(e.0))?;
    }
    for (path, text) in expressions {
        m.bind(id, path, Some(text)).map_err(|e| refuse(e.0))?;
        keep_way(m, id, path)?;
    }
    Ok(())
}

/// A spacing or an angle goes the way its call's number says: a minus there
/// turns it round (`reversed`) and leaves the size. Bound, its number is what
/// the expression comes to, minus and all, so where that is a minus it is
/// turned once more, back to the way the call said; the expression's sign
/// changing later turns it from there.
fn keep_way(m: &mut cad_model::Model<Feature>, id: ObjectId, path: &str) -> Result<(), RpcError> {
    let turned = m.doc.get(id).is_some_and(|o| {
        o.data.reversed(path).is_some()
            && cad_model::Data::number(&o.data, path).is_some_and(|v| v < 0.0)
    });
    if turned {
        m.set(id, |o| {
            if let Some(r) = o.data.reversed_mut(path) {
                *r = !*r;
            }
        })
        .map_err(|e| refuse(e.text()))?;
    }
    Ok(())
}

/// `feature.create`: the feature read from its
/// tool's call by input, param and option id (`calls`).
pub fn create(e: &mut Engine, mut p: pf::CreateParams) -> Answer {
    p.call = crate::calls::current_feature(p.call)?;
    // an Import reads its file first and reports as it goes
    if p.call.tool == cad_tools::IMPORT.id {
        return crate::import::create(e, p);
    }
    let d = e.doc_mut(p.doc)?;
    let feature = feature_of_call(d, &p.call, None)?;
    let expressions = crate::calls::paths(&feature, &p.call, &p.expressions)?;
    let face = crate::calls::hole_face(&p.call);
    let r = create_built(e, p.doc, feature, p.label, p.scope, &expressions, face)?;
    with_verdicts(e, p.doc, &p.call, r)
}

/// A create's or an update's answer with what the engine says of each of
/// the call's picks (`calls::verdicts`): the build's refused picks where it
/// failed, its references' problems.
/// What feature `id`'s last build found changed (its id there, but another
/// kind of thing now), each named as the part before it names it now, as
/// its call names its picks.
fn changed_now(d: &Doc, id: ObjectId) -> Vec<pf::ElementRef> {
    let Some(Ok(built)) = d.results.get(id).map(|b| &b.result) else {
        return vec![];
    };
    let base = d.model.doc.get(id).and_then(|o| o.data.base());
    built
        .changed()
        .into_iter()
        .map(|t| ref_of(d, id, base, &Pick::Element { target: t.clone() }))
        .collect()
}

fn with_verdicts(
    e: &Engine,
    doc: cad_core::ids::DocId,
    call: &pf::ToolCall,
    mut r: pf::FeatureResult,
) -> Answer {
    let d = e.doc(doc)?;
    let id = d.object_id(&r.feature).ok();
    let refused = id
        .and_then(|id| d.results.get(id))
        .and_then(|b| b.result.as_ref().err())
        .map_or(&[][..], |e| e.refused.as_slice());
    let changed = id.map_or_else(Vec::new, |id| changed_now(d, id));
    // a body it is limited to that is gone since
    let lost: Vec<pf::PlacedRef> = r
        .only
        .iter()
        .filter(|x| x.problem.is_some())
        .cloned()
        .collect();
    let asked = crate::calls::verdicts(call, &r.refs, &lost, refused, &changed);
    // the feature's own call names each pick as its references do (an edge
    // on its body, where the request named it on the part): where one of
    // its inputs holds as many picks as the request's, what it says of each
    // is said of the request's (`calls::places`)
    let mut own = id
        .and_then(|id| call_now(d, id, &r.refs))
        .map(|c| crate::calls::verdicts(&c, &r.refs, &lost, refused, &changed))
        .unwrap_or_default();
    r.verdicts = asked
        .into_iter()
        .map(|(input, said)| match own.remove(&input) {
            Some(by_own) if by_own.len() == said.len() => {
                let both = said
                    .into_iter()
                    .zip(crate::calls::places(call, &input))
                    .map(|(a, k)| match &by_own[k] {
                        o if o.is_ok() => a,
                        o => o.clone(),
                    })
                    .collect();
                (input, both)
            }
            _ => (input, said),
        })
        .collect();
    plain(r)
}

/// What a new feature's object is called before its number.
fn object_word(f: &Feature) -> &'static str {
    match f {
        Feature::Extrude(_) => "Extrude",
        Feature::Fillet(_) => "Fillet",
        Feature::Chamfer(_) => "Chamfer",
        Feature::Revolve(_) => "Revolve",
        Feature::Combine(_) => "Combine",
        Feature::Mirror(_) => "Mirror",
        Feature::Shell(_) => "Shell",
        Feature::Draft(_) => "Draft",
        Feature::Hole(_) => "Hole",
        Feature::DeleteBody(_) => "DeleteBody",
        Feature::MoveBodies(_) => "Move",
        Feature::Scale(_) => "Scale",
        Feature::LinearPattern(_) => "LinearPattern",
        Feature::CircularPattern(_) => "CircularPattern",
        Feature::Datum(x) => datum_word(x),
        Feature::Loft(_) => "Loft",
        Feature::Sweep(_) => "Sweep",
        Feature::Import(_) => "Import",
        Feature::BaseFlange(_) => "BaseFlange",
        Feature::EdgeFlange(_) => "EdgeFlange",
        Feature::Hem(_) => "Hem",
        Feature::NormalCut(_) => "NormalCut",
        Feature::BreakCorner(_) => "BreakCorner",
        Feature::CornerRelief(_) => "CornerRelief",
        Feature::BendNotch(_) => "BendNotch",
        Feature::SketchedBend(_) => "SketchedBend",
        Feature::Jog(_) => "Jog",
        Feature::Tab(_) => "Tab",
        Feature::ClosedCorner(_) => "ClosedCorner",
        f @ (Feature::Boundary(_)
        | Feature::Fill(_)
        | Feature::Knit(_)
        | Feature::Bridge(_)
        | Feature::ProjectedCurve(_)) => {
            crate::surfaces::object_name(f).expect("a surface tool's name")
        }
        f @ (Feature::Cut(_)
        | Feature::Thicken(_)
        | Feature::OffsetSurface(_)
        | Feature::DeleteFace(_)
        | Feature::ExtendSurface(_)
        | Feature::RepairSurface(_)
        | Feature::SplitSurface(_)) => {
            crate::surfaceops::object_word(f).expect("one of its features")
        }
        Feature::Sketch(_)
        | Feature::Component(_)
        | Feature::Mate(_)
        | Feature::ComponentPattern(_)
        | Feature::Base(_) => {
            unreachable!("a spec is never a sketch, a component, a mate or the Base")
        }
    }
}

/// Whether a feature was told to cut: it is named for what it was told, then
/// for what it built (a cut found).
fn told_to_cut(f: &Feature) -> bool {
    match f {
        Feature::Extrude(x) => x.operation == Operation::Cut,
        Feature::Revolve(r) => r.operation == Operation::Cut,
        Feature::Thicken(t) => t.result == cad_features::ThickenResult::Cut,
        Feature::Loft(l) => l.operation == Operation::Cut,
        Feature::Sweep(s) => s.operation == Operation::Cut,
        _ => false,
    }
}

/// The object's name, before its number, and the label a tool gives a new
/// `feature`, for one that is put in by no request of its own.
pub(crate) fn names_for(d: &Doc, feature: &Feature) -> (String, String) {
    let base = base_of(feature, told_to_cut(feature)).unwrap_or_default();
    (object_word(feature).to_owned(), label_for(d, &base))
}

/// A feature made at the rollback bar, one undo step: what a create
/// goes on to.
fn create_built(
    e: &mut Engine,
    doc: cad_core::ids::DocId,
    mut feature: Feature,
    label: Option<String>,
    scope: pf::Scope,
    expressions: &pf::Expressions,
    hole_face: Option<pf::ElementRef>,
) -> Result<pf::FeatureResult, RpcError> {
    let cancel = e.cancel.clone();
    let d = e.doc_mut(doc)?;
    let at = d.at_bar();
    // a Velar previewed coarse
    crate::surfaces::previewing(&mut feature, scope);
    decided(d, &mut feature, Upto::Bar);
    // a hole's places on a face go in a sketch of its own
    let positions = crate::hole_positions::plan(d, &feature, Upto::Bar, hole_face.as_ref())?;
    let name = object_word(&feature);
    let base = base_of(&feature, told_to_cut(&feature)).expect("a spec is never a sketch");
    let undo = kind_word(&feature);
    let named = label.is_some();
    let label = label.unwrap_or_else(|| label_for(d, &base));
    let name = crate::base::free_name(&d.model.doc, name);
    let hide = used_up(d, &feature);
    let (id, report) = d.step_built(
        undo,
        &cancel,
        |m| {
            let mut feature = feature;
            let before = crate::hole_positions::make(m, positions, &mut feature, at)?;
            let id = m.add(&name, &label, feature, Some(at + before));
            // made now: a merge of it keeps each body it takes in, where one
            // saved before builds as it was saved
            m.set(id, cad_features::made_now)
                .map_err(|e| refuse(e.text()))?;
            m.set_tip(Some(id));
            // used up, an absorbed sketch hides
            for sketch in hide {
                m.set(sketch, |o| o.visible = false)
                    .map_err(|e| refuse(e.text()))?;
            }
            // put in above others: what comes after on its body builds on it
            crate::part::rechain(m);
            bind_inputs(m, id, expressions)?;
            Ok(id)
        },
        |d, id| {
            if !named {
                rename_for_kind(d, *id, Some(&base));
            }
        },
    )?;
    Ok(result(d, id, &report, &cancel))
}

/// A feature's kind as its undo step and the refusals say it (the
/// kernel's `_undo_name`).
pub(crate) fn kind_word(f: &Feature) -> &'static str {
    match f {
        Feature::Extrude(_) => "Extrude",
        Feature::Fillet(_) => "Fillet",
        Feature::Chamfer(_) => "Chamfer",
        Feature::Revolve(_) => "Revolve",
        Feature::Combine(_) => "Combine",
        Feature::Mirror(_) => "Mirror",
        Feature::Shell(_) => "Shell",
        Feature::Draft(_) => "Draft",
        Feature::Hole(_) => "Hole",
        Feature::DeleteBody(_) => "Delete Body",
        Feature::MoveBodies(_) => "Move/Copy Bodies",
        Feature::Scale(_) => "Scale",
        Feature::LinearPattern(_) => "Linear Pattern",
        Feature::CircularPattern(_) => "Circular Pattern",
        Feature::Datum(x) => datum_word(x),
        Feature::Loft(_) => "Loft",
        Feature::Sweep(_) => "Sweep",
        Feature::Import(_) => "Import",
        Feature::Base(_) => "Collapse",
        Feature::BaseFlange(_) => "Base Flange",
        Feature::EdgeFlange(_) => "Edge Flange",
        Feature::Hem(_) => "Hem",
        Feature::NormalCut(_) => "Normal Cut",
        Feature::BreakCorner(_) => "Break Corner",
        Feature::CornerRelief(_) => "Corner Relief",
        Feature::BendNotch(_) => "Bend Notch",
        Feature::SketchedBend(_) => "Sketched Bend",
        Feature::Jog(_) => "Jog",
        Feature::Tab(_) => "Tab",
        Feature::ClosedCorner(_) => "Closed Corner",
        f @ (Feature::Boundary(_)
        | Feature::Fill(_)
        | Feature::Knit(_)
        | Feature::Bridge(_)
        | Feature::ProjectedCurve(_)) => crate::surfaces::kind_word(f).unwrap_or("Feature"),
        f @ (Feature::Cut(_)
        | Feature::Thicken(_)
        | Feature::OffsetSurface(_)
        | Feature::DeleteFace(_)
        | Feature::ExtendSurface(_)
        | Feature::RepairSurface(_)
        | Feature::SplitSurface(_)) => {
            crate::surfaceops::undo_word(f).expect("one of its features")
        }
        Feature::Sketch(_) => "Sketch",
        Feature::Component(_) => "Component",
        Feature::Mate(_) => "Mate",
        Feature::ComponentPattern(_) => "Component Pattern",
    }
}

/// The kind a tool's call makes, as [`kind_word`] says it; none for a tool
/// this engine does not build.
fn tool_word(call: &pf::ToolCall) -> Option<&'static str> {
    Some(match call.tool.as_str() {
        "feature.extrude" => "Extrude",
        "feature.fillet" if call.chosen(&cad_tools::FILLET, "type") == Some("chamfer") => "Chamfer",
        "feature.fillet" => "Fillet",
        "feature.revolve" => "Revolve",
        "feature.combine" => "Combine",
        "feature.mirror" => "Mirror",
        "feature.shell" => "Shell",
        "feature.draft" => "Draft",
        "feature.hole" => "Hole",
        "feature.delete_body" => "Delete Body",
        "feature.move_bodies" => "Move/Copy Bodies",
        "feature.linear_pattern" => "Linear Pattern",
        "feature.circular_pattern" => "Circular Pattern",
        "feature.plane" => "Plane",
        "feature.axis" => "Axis",
        "feature.point" => "Point",
        "feature.loft" => "Loft",
        "feature.sweep" => "Sweep",
        "feature.import" => "Import",
        "feature.base_flange" => "Base Flange",
        "feature.edge_flange" => "Edge Flange",
        "feature.hem" => "Hem",
        "feature.normal_cut" => "Normal Cut",
        "feature.break_corner" => "Break Corner",
        "feature.corner_relief" => "Corner Relief",
        "feature.bend_notch" => "Bend Notch",
        "feature.sketched_bend" => "Sketched Bend",
        "feature.jog" => "Jog",
        "feature.tab" => "Tab",
        "feature.closed_corner" => "Closed Corner",
        "feature.boundary" => "Boundary Surface",
        "feature.velar" => "Velar",
        "feature.knit" => "Knit Surface",
        "feature.projected_curve" => "Projected Curve",
        "feature.bridge_curve" => "Bridge Curve",
        "feature.cut_bodies" => "Cut",
        "feature.thicken" => "Thicken",
        "feature.offset_surface" => "Offset Surface",
        "feature.delete_face" => "Delete Face",
        "feature.extend_surface" => "Extend Surface",
        "feature.repair_surface" => "Repair Surface",
        "feature.split_surface" => "Split Surface",
        _ => return None,
    })
}

/// Whether an edit may turn a feature of kind `was` into one of `now`: a
/// fillet a chamfer and back.
fn same_family(was: &str, now: &str) -> bool {
    was == now
        || matches!((was, now), ("Fillet", "Chamfer") | ("Chamfer", "Fillet"))
        || crate::surfaces::same_family(was, now)
}

/// `feature.update`: the feature read from its
/// tool's call, refused where it would be another kind of feature.
pub fn update(e: &mut Engine, mut p: pf::UpdateParams) -> Answer {
    p.call = crate::calls::current_feature(p.call)?;
    let d = e.doc(p.doc)?;
    let id = d.object_id(&p.feature)?;
    // an Import edited or read anew
    if crate::import::is_import(d, id) {
        return crate::import::update(e, p, id);
    }
    crate::interface::not_a_copy(d, id)?;
    if !d.model.doc.order().contains(&id) {
        return Err(refuse(words::THAT_IS_NOT_A_FEATURE_OF));
    }
    // another kind of feature is refused before it is read: what it would
    // be built from at this place is not its question
    let old = &d.model.doc.get(id).expect("found above");
    if let Some(word) = tool_word(&p.call)
        && !same_family(kind_word(&old.data), word)
    {
        return Err(refuse(words::label_cannot_become_a_word_make(
            &old.label, word,
        )));
    }
    let mut feature = feature_of_call(d, &p.call, Some(id))?;
    // the same call again (a dimension of a sketch it uses was what changed):
    // it was not edited, so it keeps the build it had
    if crate::surfaces::built_before(&old.data)
        && own_call(d, id)
            .and_then(|c| feature_of_call(d, &c, Some(id)))
            .is_ok_and(|own| own == feature)
    {
        feature = old.data.clone();
    }
    let expressions = crate::calls::paths(&feature, &p.call, &p.expressions)?;
    let face = crate::calls::hole_face(&p.call);
    let r = update_built(e, p.doc, id, feature, p.scope, &expressions, face)?;
    with_verdicts(e, p.doc, &p.call, r)
}

/// A feature's call as it is now (`feature.get`'s).
fn own_call(d: &Doc, id: ObjectId) -> Result<ToolCall, RpcError> {
    let (_, _, refs) = handle(d, id, None);
    built_call(d, id, &refs)
}

/// A feature's new build put in its place, one undo step: what an update
/// goes on to.
fn update_built(
    e: &mut Engine,
    doc: cad_core::ids::DocId,
    id: ObjectId,
    mut feature: Feature,
    scope: pf::Scope,
    expressions: &pf::Expressions,
    hole_face: Option<pf::ElementRef>,
) -> Result<pf::FeatureResult, RpcError> {
    let cancel = e.cancel.clone();
    let d = e.doc_mut(doc)?;
    crate::surfaces::previewing(&mut feature, scope);
    decided(d, &mut feature, Upto::Before(id));
    let positions = crate::hole_positions::plan(d, &feature, Upto::Before(id), hole_face.as_ref())?;
    let was = built_base(d, id);
    // rolled back to it while it is edited: it alone builds, what comes
    // after waiting for the commit
    let upto = (scope == pf::Scope::Feature).then_some(id);
    let (_, report) = d.step_built_upto(
        "Edit Feature",
        &cancel,
        upto,
        |m| {
            let mut feature = feature;
            let used = crate::part::absorbed_in(&m.doc);
            crate::hole_positions::keep(m, id, positions, &mut feature)?;
            m.set(id, |o| {
                // a Knit of other surfaces is no longer the one its file had
                if let (Feature::Knit(was), Feature::Knit(is)) = (&o.data, &feature)
                    && was.bodies != is.bodies
                {
                    o.attrs.remove(cad_features::saved_ids::SEWN_APART);
                }
                o.data = feature;
            })
            .map_err(|e| refuse(e.text()))?;
            crate::part::rechain(m);
            crate::part::show_unused(m, &used)?;
            bind_inputs(m, id, expressions)
        },
        |d, _| rename_for_kind(d, id, was.as_deref()),
    )?;
    Ok(result(d, id, &report, &cancel))
}

fn element_ref_of(
    d: &Doc,
    id: ObjectId,
    base: Option<ObjectId>,
    t: &Target,
) -> Option<pf::ElementRef> {
    let base = base?;
    let t = found(d, id, t);
    let bodies = d.bodies(Upto::Through(base));
    let body = bodies.get(t.body)?;
    let local = cad_topo::resolve(&t.reference, &body.shape).one()?;
    let all = bodies.index_in_all(body.id, t.reference.kind, local)?;
    let kind = match t.reference.kind {
        Kind::Face => ElementKind::Face,
        Kind::Edge => ElementKind::Edge,
        Kind::Vertex => ElementKind::Vertex,
    };
    Some(pf::ElementRef {
        object: d.name_of(base),
        element: ElementName::new(kind, all),
    })
}

/// A pick of feature `id` as the protocol names it now: the reverse of
/// `pick_of`, an element at its index on the feature's base as it is.
pub(crate) fn ref_of(d: &Doc, id: ObjectId, base: Option<ObjectId>, p: &Pick) -> pf::ElementRef {
    let plain = |object: &str| pf::ElementRef {
        object: ObjectName(object.into()),
        element: ElementName(String::new()),
    };
    let nearest = |v: [f64; 3], names: [&str; 3], order: [usize; 3]| {
        let k = (0..3)
            .max_by(|a, b| v[*a].abs().total_cmp(&v[*b].abs()))
            .unwrap_or(2);
        names[order.iter().position(|o| *o == k).unwrap_or(0)].to_owned()
    };
    match p {
        Pick::Element { target } => element_ref_of(d, id, base, target).unwrap_or_else(|| {
            lost_ref(
                ObjectName(PART.into()),
                word_of(target.reference.kind),
                target,
            )
        }),
        Pick::Body { body } => plain(crate::part::body_id_name(&d.model.doc, *body).as_str()),
        Pick::Sketch { sketch } => plain(d.name_of(*sketch).as_str()),
        Pick::Curve { sketch, tag } | Pick::SketchPoint { sketch, tag, .. } => {
            let geo = match d.model.doc.get(*sketch).map(|o| &o.data) {
                Some(Feature::Sketch(s)) => s.tags.iter().position(|t| t == tag),
                _ => None,
            };
            let prefix = match p {
                Pick::SketchPoint { at: 0, .. } => "Start",
                Pick::SketchPoint { at: 1, .. } => "End",
                Pick::SketchPoint { .. } => "Mid",
                _ => "Geo",
            };
            match geo {
                Some(g) => pf::ElementRef {
                    object: d.name_of(*sketch),
                    element: ElementName(format!("{prefix}{g}")),
                },
                None => lost_ref(d.name_of(*sketch), "Curve", tag),
            }
        }
        // the standard plane square to the normal (XY's is z)
        Pick::Plane { normal, .. } => plain(&nearest(*normal, PLANES, [2, 1, 0])),
        Pick::Axis { direction, .. } => plain(&nearest(*direction, AXES, [0, 1, 2])),
        Pick::Point { .. } => plain(ORIGIN),
        Pick::Datum { datum } => plain(d.name_of(*datum).as_str()),
        Pick::Curve3d { curve, edge } => crate::surfaces::curve3d_ref(d, *curve, edge),
    }
}

/// Where an extrude of some of a sketch's regions shows its dot when it
/// is edited (`GetResult::anchor`): inside the biggest region picked;
/// found when it is opened, not at every build (the kernel's builds give
/// none).
fn region_anchor(d: &Doc, sketch: ObjectId, regions: &[[f64; 2]]) -> Option<[f64; 3]> {
    let Some(Feature::Sketch(s)) = d.model.doc.get(sketch).map(|o| &o.data) else {
        return None;
    };
    let built = d.results.ok(sketch)?;
    let plane = built.placed().map_or(s.plane, |p| p.plane);
    let wires = built.wires()?;
    cad_features::region_anchor(&plane, wires, regions, &cad_occt::Cancel::new())
}

/// A call with a line's two points (Freestyle Rotate's and Scale's), as `calls::line_of_call` reads them.
fn with_line(c: ToolCall, [from, to]: &[[f64; 3]; 2]) -> ToolCall {
    c.with_param("from_x", from[0])
        .with_param("from_y", from[1])
        .with_param("from_z", from[2])
        .with_param("to_x", to[0])
        .with_param("to_y", to[1])
        .with_param("to_z", to[2])
}

/// A feature as its tool's call, from what it is:
/// `feature.get`'s, each pick named as `refs` (the feature's references as
/// `handle` places them) and the part before it name them. Refused for a
/// sketch, a component or a mate.
fn built_call(d: &Doc, id: ObjectId, refs: &[pf::PlacedRef]) -> Result<ToolCall, RpcError> {
    let call = call_but_only(d, id, refs)?;
    let doc = &d.model.doc;
    let only = doc.get(id).map_or(&[][..], |o| o.data.only());
    Ok(call.with_picks(
        "only",
        only.iter()
            .map(|b| PickRef::whole(crate::part::body_id_name(doc, *b))),
    ))
}

/// The same, whatever bodies it is limited to.
fn call_but_only(d: &Doc, id: ObjectId, refs: &[pf::PlacedRef]) -> Result<ToolCall, RpcError> {
    let o = d
        .model
        .doc
        .get(id)
        .ok_or_else(|| refuse(words::THAT_IS_NOT_A_FEATURE_OF))?;
    let base = o.data.base();
    let pick = |p: &Pick| ref_of(d, id, base, p);
    let picks = |ps: &[Pick]| {
        ps.iter()
            .map(|p| PickRef::from(&pick(p)))
            .collect::<Vec<_>>()
    };
    let body = |p: &Pick| PickRef::whole(pick(p).object);
    // a surface's operation is Auto, as the kernel describes one
    let operation = |surface: bool| {
        if surface {
            pf::Operation::Auto
        } else {
            chosen(d, id).unwrap_or(pf::Operation::Add)
        }
    };
    let picked = || refs.iter().map(|r| PickRef::from(&r.element));
    Ok(match &o.data {
        Feature::Extrude(x) => {
            let mut c = crate::calls::makes_call(
                ToolCall::of(&cad_tools::EXTRUDE),
                x.surface,
                &x.thin,
                chosen(d, id).unwrap_or(pf::Operation::Add),
                x.merge,
            )
            .with_picks(
                "profile",
                crate::calls::profile_picks(d, id, base, &x.profile),
            );
            // curves' direction, where it has one, any
            // other profile's
            if let Profile::Curves {
                along: Some(along), ..
            } = &x.profile
            {
                c = c.with_picks("direction", [PickRef::from(&pick(along))]);
            }
            if let Some(way) = &x.direction {
                c = c.with_picks("direction", [PickRef::from(&pick(way))]);
            }
            // where it starts
            c = match &x.start {
                cad_features::Start::Sketch => c,
                cad_features::Start::Offset { distance } => c
                    .with_choice("start", "offset")
                    .with_param("start_offset", *distance),
                cad_features::Start::Plane { plane } => c
                    .with_choice("start", "plane")
                    .with_picks("start_plane", [PickRef::from(&pick(plane))]),
            };
            c = crate::calls::extrude_end_call(c, &x.end, false, &pick);
            if x.flip {
                c = c.with_switch("flip", true);
            }
            if let Some(s) = &x.second {
                c = crate::calls::extrude_end_call(c.with_switch("second", true), s, true, &pick);
            }
            for (taper, on, angle, outward) in [
                (&x.draft, "draft", "draft", "draft_outward"),
                (&x.second_draft, "draft2", "draft2", "draft2_outward"),
            ] {
                if let Some(t) = taper {
                    c = c
                        .with_switch(on, true)
                        .with_param(angle, t.angle)
                        .with_switch(outward, t.outward);
                }
            }
            c
        }
        Feature::Loft(l) => crate::surfaces::with_skin(
            crate::calls::makes_call(
                ToolCall::of(&cad_tools::LOFT),
                l.surface,
                &l.thin,
                operation(l.surface),
                l.merge,
            )
            .with_picks(
                "profiles",
                l.profiles
                    .iter()
                    .flat_map(|p| crate::calls::section_picks(d, id, base, p)),
            )
            .with_picks(
                "guides",
                crate::calls::with_joins(picks(&l.guides), &l.guide_joins),
            )
            .with_switch("ruled", l.ruled)
            .with_switch("closed", l.closed),
            l.skin,
        ),
        Feature::Sweep(s) => crate::calls::makes_call(
            ToolCall::of(&cad_tools::SWEEP),
            s.surface,
            &s.thin,
            operation(s.surface),
            s.merge,
        )
        .with_picks(
            "profile",
            crate::calls::profile_picks(d, id, base, &s.profile),
        )
        .with_picks("path", picks(&s.path))
        .with_choice("twist", if s.frenet { "natural" } else { "none" }),
        // its edges as the build placed them (calls::call_of answers every
        // fillet and chamfer)
        Feature::Fillet(_) | Feature::Chamfer(_) => crate::calls::call_of(&o.data, refs)
            .expect("calls::call_of answers every fillet and chamfer"),
        Feature::Revolve(r) => {
            let c = crate::calls::makes_call(
                ToolCall::of(&cad_tools::REVOLVE),
                r.surface,
                &r.thin,
                operation(r.surface),
                r.merge,
            )
            .with_picks(
                "profile",
                crate::calls::profile_picks(d, id, base, &r.profile),
            )
            .with_picks("axis", [PickRef::from(&pick(&r.axis))]);
            match r.end {
                RevolveEnd::Blind { angle } => {
                    c.with_choice("end", "one_way").with_param("angle", angle)
                }
                RevolveEnd::MidPlane { angle } => {
                    c.with_choice("end", "mid_plane").with_param("angle", angle)
                }
                RevolveEnd::TwoDirections { angle, second } => c
                    .with_choice("end", "two_directions")
                    .with_param("angle", angle)
                    .with_param("second", second),
            }
        }
        Feature::Combine(c) => ToolCall::of(&cad_tools::COMBINE)
            .with_picks("main", [body(&c.main)])
            .with_picks("bodies", c.bodies.iter().map(body))
            .with_choice(
                "combine",
                match c.operation {
                    CombineOp::Add => "add",
                    CombineOp::Subtract => "subtract",
                    CombineOp::Common => "common",
                },
            ),
        Feature::Mirror(m) => {
            let c = crate::calls::copies_call(ToolCall::of(&cad_tools::MIRROR), d, &m.of, &pick)
                .with_picks("plane", [PickRef::from(&pick(&m.plane))]);
            match m.of {
                MirrorOf::Bodies { .. } => c.with_switch("merge", m.merge),
                MirrorOf::Features { .. } => c,
            }
        }
        // each input's faces placed apart: a face may be found as several,
        // or not at all
        Feature::Shell(x) => ToolCall::of(&cad_tools::SHELL)
            .with_picks(
                "faces",
                placed_faces(d, id, x.base, &x.faces)
                    .2
                    .iter()
                    .map(|r| PickRef::from(&r.element)),
            )
            .with_picks(
                "solid",
                placed_faces(d, id, x.base, &x.solid)
                    .2
                    .iter()
                    .map(|r| PickRef::from(&r.element)),
            )
            .with_picks(
                "follow",
                placed_faces(d, id, x.base, &x.follow)
                    .2
                    .iter()
                    .map(|r| PickRef::from(&r.element)),
            )
            .with_param("thickness", x.thickness)
            .with_choice("walls", if x.outward { "outward" } else { "inward" }),
        Feature::Draft(x) => ToolCall::of(&cad_tools::DRAFT)
            .with_picks(
                "neutral",
                [PickRef::from(&ref_of(d, id, Some(x.base), &x.neutral))],
            )
            .with_picks("faces", picked())
            .with_param("angle", if x.reversed { -x.angle } else { x.angle })
            .with_choice("type", "neutral_plane"),
        Feature::DeleteBody(_) => ToolCall::of(&cad_tools::DELETE_BODY).with_picks(
            "bodies",
            refs.iter()
                .map(|r| PickRef::whole(r.element.object.clone())),
        ),
        // its bodies, what they scale about, and by what
        Feature::Scale(x) => {
            let c = ToolCall::of(&cad_tools::SCALE)
                .with_picks("bodies", x.bodies.iter().map(body))
                .with_switch("uniform", x.uniform);
            // faces and edges scaled on their body
            let c = if x.faces.is_empty() {
                c
            } else {
                c.with_switch("move_faces", true)
                    .with_picks("faces", picked())
            };
            let c = match &x.about {
                cad_features::ScaleAbout::Centroid => c.with_choice("scale_about", "centroid"),
                cad_features::ScaleAbout::Origin => c.with_choice("scale_about", "origin"),
                cad_features::ScaleAbout::Point { point } => c
                    .with_choice("scale_about", "point")
                    .with_picks("point", [PickRef::from(&pick(point))]),
                cad_features::ScaleAbout::Bbox => c.with_choice("scale_about", "bbox"),
                cad_features::ScaleAbout::Median => c.with_choice("scale_about", "median"),
                cad_features::ScaleAbout::Active => c.with_choice("scale_about", "active"),
                cad_features::ScaleAbout::Line { from, to } => {
                    with_line(c.with_choice("scale_about", "line"), &[*from, *to])
                }
            };
            let c = match &x.frame {
                Some(f) => c
                    .with_choice("orientation", "plane")
                    .with_picks("frame", [PickRef::from(&pick(f))]),
                None => c.with_choice("orientation", "world"),
            };
            if x.uniform {
                c.with_param("factor", x.factors[0])
            } else {
                c.with_param("x", x.factors[0])
                    .with_param("y", x.factors[1])
                    .with_param("z", x.factors[2])
            }
        }
        Feature::MoveBodies(x) => {
            let opt = |p: &Option<Pick>| {
                p.iter()
                    .map(|p| PickRef::from(&pick(p)))
                    .collect::<Vec<_>>()
            };
            let c = ToolCall::of(&cad_tools::MOVE_BODIES)
                .with_picks("bodies", x.bodies.iter().map(body))
                .with_switch("copy", x.copy);
            // faces and edges moved on their body
            let c = if x.faces.is_empty() {
                c
            } else {
                c.with_switch("move_faces", true)
                    .with_picks("faces", picked())
            };
            let c = if x.copy {
                c.with_param("count", f64::from(x.count))
            } else {
                c
            };
            // the plane picked its axes go along
            let oriented = |c: ToolCall, frame: &Option<Pick>| match frame {
                Some(f) => c
                    .with_choice("orientation", "plane")
                    .with_picks("frame", [PickRef::from(&pick(f))]),
                None => c.with_choice("orientation", "world"),
            };
            match &x.motion {
                BodyMotion::Translate {
                    by,
                    axis,
                    angle,
                    frame,
                } => {
                    let c = oriented(c, frame)
                        .with_choice("how", "translate")
                        .with_param("dx", by[0])
                        .with_param("dy", by[1])
                        .with_param("dz", by[2])
                        .with_switch("turn_after", axis.is_some());
                    // then turned, an older part's
                    match axis {
                        Some(_) => c
                            .with_picks("turn_axis", opt(axis))
                            .with_param("turn", *angle),
                        None => c,
                    }
                }
                BodyMotion::Along { along, distance } => c
                    .with_choice("how", "along")
                    .with_picks("along", [PickRef::from(&pick(along))])
                    .with_param("distance", *distance),
                BodyMotion::PointToPoint { from, to } => c
                    .with_choice("how", "point_to_point")
                    .with_picks("from", [PickRef::from(&pick(from))])
                    .with_picks("to", [PickRef::from(&pick(to))]),
                BodyMotion::Rotate {
                    axis,
                    about,
                    centre,
                    angle,
                    frame,
                    pivot,
                    line,
                } => {
                    let about = match (line, axis, about) {
                        (Some(_), _, _) => "line",
                        (None, Some(_), _) => "axis",
                        (None, None, World::X) => "x",
                        (None, None, World::Y) => "y",
                        (None, None, World::Z) => "z",
                    };
                    // a move made before pivots turned about the origin
                    let pivot = match pivot {
                        None => "origin",
                        Some(cad_features::Pivot::Bbox) => "bbox",
                        Some(cad_features::Pivot::Median) => "median",
                        Some(cad_features::Pivot::Active) => "active",
                    };
                    let c = oriented(c, frame)
                        .with_choice("how", "rotate")
                        .with_choice("pivot", pivot)
                        .with_choice("about", about)
                        .with_picks("axis", opt(axis))
                        .with_picks("centre", opt(centre))
                        .with_param("angle", *angle);
                    match line {
                        Some(l) => with_line(c, l),
                        None => c,
                    }
                }
            }
        }
        Feature::LinearPattern(p) => {
            let signed = |x: &Direction| if x.reversed { -x.spacing } else { x.spacing };
            let c = crate::calls::copies_call(
                ToolCall::of(&cad_tools::LINEAR_PATTERN),
                d,
                &p.of,
                &pick,
            )
            .with_picks("direction", [PickRef::from(&pick(&p.first.direction))])
            .with_param("spacing", signed(&p.first))
            .with_param("count", f64::from(p.first.count))
            .with_switch("second", p.second.is_some())
            .with_picks(
                "skip",
                p.skip.iter().map(|[i, j]| crate::calls::instance(*i, *j)),
            );
            match &p.second {
                Some(s) => c
                    .with_picks("direction2", [PickRef::from(&pick(&s.direction))])
                    .with_param("spacing2", signed(s))
                    .with_param("count2", f64::from(s.count)),
                None => c,
            }
        }
        Feature::CircularPattern(p) => {
            crate::calls::copies_call(ToolCall::of(&cad_tools::CIRCULAR_PATTERN), d, &p.of, &pick)
                .with_picks("axis", [PickRef::from(&pick(&p.axis))])
                .with_param("count", f64::from(p.count))
                .with_param("angle", if p.reversed { -p.angle } else { p.angle })
                .with_switch("equal", p.equal)
                .with_picks("skip", p.skip.iter().map(|i| crate::calls::instance(*i, 0)))
        }
        Feature::Hole(h) => {
            // at a sketch's points, or clicked on a face (its places kept in a
            // sketch of its own, said as where they are on the face)
            let on_face = |face: &cad_features::Target, points: Vec<[f64; 3]>| {
                let face = pick(&Pick::Element {
                    target: face.clone(),
                });
                points
                    .into_iter()
                    .map(|p| PickRef {
                        at: Some(p),
                        ..PickRef::from(&face)
                    })
                    .collect::<Vec<_>>()
            };
            let positions = match &h.at {
                HoleAt::Sketch { sketch } => vec![PickRef::whole(d.name_of(*sketch))],
                HoleAt::Positions { sketch } => match crate::hole_positions::clicks(d, *sketch) {
                    Some((face, points)) => on_face(&face, points),
                    None => vec![PickRef::whole(d.name_of(*sketch))],
                },
                HoleAt::Face { face, points } => {
                    let frame = flat_frame(d, found(d, id, face), Upto::Before(id));
                    on_face(
                        face,
                        frame.map_or_else(Vec::new, |fr| {
                            points
                                .iter()
                                .map(|p| cad_features::on_frame(&fr, *p))
                                .collect()
                        }),
                    )
                }
            };
            let c = ToolCall::of(&cad_tools::HOLE)
                .with_picks("positions", positions)
                .with_choice(
                    "hole",
                    match h.kind {
                        HoleKind::Simple => "simple",
                        HoleKind::Counterbore => "counterbore",
                        HoleKind::Countersink => "countersink",
                        HoleKind::Tapped => "tapped",
                    },
                )
                .with_choice("size", &h.size)
                .with_choice(
                    "fit",
                    match h.fit {
                        HoleFit::Close => "close",
                        HoleFit::Normal => "normal",
                        HoleFit::Loose => "loose",
                    },
                );
            match h.end {
                HoleEnd::Blind { depth } => {
                    c.with_choice("end", "blind").with_param("depth", depth)
                }
                HoleEnd::ThroughAll => c.with_choice("end", "through_all"),
            }
        }
        Feature::Datum(x) => crate::refgeom::call_from(d, id, x).0,
        Feature::Import(x) => crate::import::call_from(d, id, x),
        f @ (Feature::BaseFlange(_)
        | Feature::EdgeFlange(_)
        | Feature::Hem(_)
        | Feature::NormalCut(_)
        | Feature::BreakCorner(_)
        | Feature::CornerRelief(_)
        | Feature::BendNotch(_)
        | Feature::SketchedBend(_)
        | Feature::Jog(_)
        | Feature::Tab(_)
        | Feature::ClosedCorner(_)) => {
            crate::sheets::call_from(d, id, f, refs).expect("a sheet tool's call")
        }
        f @ (Feature::Boundary(_)
        | Feature::Fill(_)
        | Feature::Knit(_)
        | Feature::Bridge(_)
        | Feature::ProjectedCurve(_)) => {
            crate::surfaces::call_from(d, id, f).expect("a surface tool's call")
        }
        f @ (Feature::Cut(_)
        | Feature::Thicken(_)
        | Feature::OffsetSurface(_)
        | Feature::DeleteFace(_)
        | Feature::ExtendSurface(_)
        | Feature::RepairSurface(_)
        | Feature::SplitSurface(_)) => {
            crate::surfaceops::call_from(d, id, f, refs).expect("one of its features")
        }
        Feature::Sketch(_) => return Err(refuse(words::label_is_a_sketch(&o.label))),
        Feature::Component(_) | Feature::Mate(_) | Feature::ComponentPattern(_) => {
            return Err(refuse(words::label_is_no_feature(&o.label)));
        }
        // its bodies are kept as they are: nothing to edit
        Feature::Base(_) => {
            return Err(refuse(words::label_keeps_its_bodies_with_no(&o.label)));
        }
    })
}

/// The call `feature.get` answers for a feature: its fillet's or chamfer's
/// edges as its build placed them (`calls::call_of`), else as it is.
pub(crate) fn call_now(d: &Doc, id: ObjectId, refs: &[pf::PlacedRef]) -> Option<ToolCall> {
    let o = d.model.doc.get(id)?;
    crate::calls::call_of(&o.data, refs).or_else(|| built_call(d, id, refs).ok())
}

pub fn get(e: &mut Engine, p: pf::GetParams) -> Answer {
    let d = e.doc(p.doc)?;
    let id = d.object_id(&p.feature)?;
    if crate::import::is_import(d, id) {
        return crate::import::get(e, p, id);
    }
    // what a surface's tensions can do is its build's to say, and a file keeps
    // only what it built
    if d.model
        .doc
        .get(id)
        .is_some_and(|o| crate::surfaces::has_tensions(&o.data))
    {
        let cancel = e.cancel.clone();
        e.doc_mut(p.doc)?.tell_again(&cancel, id);
    }
    let d = e.doc(p.doc)?;
    let o = d.model.doc.get(id).expect("found above");
    let (anchor, axis, refs) = handle(d, id, Some(&e.cancel));
    let anchor = match &o.data {
        Feature::Extrude(Extrude {
            profile:
                Profile::Regions {
                    sketch,
                    regions,
                    bounds,
                },
            ..
        }) => region_anchor(d, *sketch, &regions_held(d, *sketch, regions, bounds)).or(anchor),
        _ => anchor,
    };
    let base = o.data.base();
    let only = only_refs(d, id);
    // its tool's call, as its contract has it
    let built = built_call(d, id, &refs)?;
    // a reference plane's, axis's or point's handle, and what it lost
    let (anchor, axis, lost) = match &o.data {
        Feature::Datum(x) => {
            let (_, lost) = crate::refgeom::call_from(d, id, x);
            match crate::refgeom::handle(d, id, x) {
                Some((a, z)) => (Some(a), Some(z), lost),
                None => (anchor, axis, lost),
            }
        }
        Feature::DeleteBody(_) => (anchor, axis, vec![]),
        // a body it was given that the part before it no longer has, an edge or a curve likewise
        f => {
            let data = serde_json::to_value(f).unwrap_or_default();
            let mut lost = lost_bodies(d, id, &data);
            lost.extend(lost_picks(d, id, base, &data));
            lost.extend(only.iter().filter(|r| r.problem.is_some()).cloned());
            (anchor, axis, lost)
        }
    };
    let reach = match &o.data {
        Feature::Extrude(x) => reach_of(d, id, x),
        _ => vec![],
    };
    // a dress-up's edges the part before it no longer has: where they were
    let missing = match &o.data {
        Feature::Fillet(f) => missing_edges(d, id, f.base, &f.edges),
        Feature::Chamfer(c) => missing_edges(d, id, c.base, &c.edges),
        _ => vec![],
    };
    // its call, its expressions by param id: a
    // fillet's or a chamfer's edges as the build placed them
    let call = crate::calls::call_of(&o.data, &refs).or(Some(built));
    let expressions = match &call {
        Some(c) => crate::calls::params_of(&o.data, &o.bindings.exprs, c),
        None => o.bindings.exprs.clone(),
    };
    // what each of its picks is now: lost, refused by its last build, used
    let refused = match d.results.get(id).map(|b| &b.result) {
        Some(Err(e)) => e.refused.as_slice(),
        _ => &[],
    };
    let changed = changed_now(d, id);
    let verdicts = call.as_ref().map_or_else(Default::default, |c| {
        crate::calls::verdicts(c, &refs, &lost, refused, &changed)
    });
    plain(pf::GetResult {
        feature: d.name_of(id),
        label: o.label.clone(),
        base: base.map(|b| d.name_of(b)),
        refs,
        only,
        missing,
        lost,
        expressions,
        call,
        anchor: anchor.unwrap_or([0.0; 3]),
        axis: axis.unwrap_or([0.0, 0.0, 1.0]),
        pivot: match &o.data {
            Feature::Draft(x) => hinge(d, id, x).map(|(_, _, p)| p),
            Feature::CircularPattern(p) => line_of(d, id, &p.axis).map(|(q, _)| q),
            Feature::MoveBodies(x) => move_handle(d, id, x).and_then(|h| h.2),
            _ => None,
        },
        found: vec![],
        file: None,
        pieces: crate::surfaceops::pieces_of(d, id),
        reach,
        verdicts,
        named_before: names_before(d, id),
    })
}

/// `feature.set_tip`: the bar under `feature` (none: before every
/// feature), or with `before` just before it (between it and the sketches
/// it absorbed). One undo step, Roll Back.
pub fn set_tip(e: &mut Engine, p: pf::SetTipParams) -> Answer {
    let cancel = e.cancel.clone();
    let d = e.doc_mut(p.doc)?;
    let tip = match &p.feature {
        None => None,
        Some(name) => {
            let id = d.object_id(name)?;
            let order = d.model.doc.order();
            let Some(at) = order.iter().position(|&o| o == id) else {
                return Err(refuse(words::id_is_not_a_feature(d.label_of(id))));
            };
            if p.before {
                at.checked_sub(1).map(|i| order[i])
            } else {
                Some(id)
            }
        }
    };
    if p.before && p.feature.is_none() {
        return Err(refuse(words::ROLL_BACK_BEFORE_WHICH_FEATURE));
    }
    d.step("Roll Back", |m| {
        m.set_tip(tip);
        Ok(())
    })?;
    d.rebuild(&cancel);
    plain(crate::tree::tree(d))
}

/// `feature.move`: a row of the tree, with the sketches only it absorbed,
/// just after the row `after` (none: first), one undo step ("Reorder
/// Fillet1"), the part built anew in the new order. With `through`, the
/// rows from it through that one go together in their order (a folder
/// dragged; "Reorder 4 Features"). Refused, nothing
/// changed, with why: as the app's `Part::move_run_to` says (what they
/// use, what uses them, the bar), or where a feature that builds now would
/// fail (tried in a step, then kept or taken back).
pub fn move_feature(e: &mut Engine, p: pf::MoveParams) -> Answer {
    let cancel = e.cancel.clone();
    let d = e.doc_mut(p.doc)?;
    d.no_session()?;
    let state = crate::tree::tree(d);
    let part = state.part.as_ref().expect("a part's tree has its part");
    let rows: Vec<&ObjectName> = part.features.iter().map(|f| &f.name).collect();
    let lead = d.object_id(&p.feature)?;
    // the row it is under: a sketch its feature absorbed
    let under = |n: &ObjectName| {
        part.features
            .iter()
            .find(|f| f.children.contains(n))
            .and_then(|f| d.object_id(&f.name).ok())
            .map(|id| d.label_of(id))
    };
    if !rows.contains(&&p.feature) {
        return Err(refuse(match under(&p.feature) {
            Some(row) => words::lead_moves_with_row_which_uses(d.label_of(lead), &row),
            None => words::lead_moves_with_the_feature_it(d.label_of(lead)),
        }));
    }
    // the run's last row: itself, or `through`
    let last = p.through.clone().unwrap_or_else(|| p.feature.clone());
    let (Some(from), Some(to)) = (
        rows.iter().position(|r| **r == p.feature),
        rows.iter().position(|r| **r == last),
    ) else {
        return Err(refuse(words::last_is_not_a_row_of(&last)));
    };
    if to < from {
        return Err(refuse(words::A_RUN_OF_ROWS_GOES_FROM));
    }
    if let Some(a) = &p.after
        && !rows.contains(&a)
    {
        let after = d.object_id(a)?;
        return Err(refuse(match under(a) {
            Some(row) => words::after_is_under_row_which_uses(d.label_of(after), &row),
            None => words::after_is_not_a_row_of(d.label_of(after)),
        }));
    }
    if p.after.as_ref() == Some(&p.feature) {
        return plain(state);
    }
    let run: Vec<ObjectId> = rows[from..=to]
        .iter()
        .map(|r| d.object_id(r))
        .collect::<Result<_, _>>()?;
    // the Base stays first: never moved, nothing put before it
    if let Some((base, _)) = crate::base::base_of(&d.model.doc) {
        if run.contains(&base) {
            return Err(refuse(words::base_is_always_first_in_the(d.label_of(base))));
        }
        if p.after.is_none() {
            return Err(refuse(words::nothing_goes_before_base_it_is(
                d.label_of(base),
            )));
        }
    }
    let slot = match &p.after {
        None => 0,
        Some(a) => rows
            .iter()
            .position(|r| *r == a)
            .map_or(rows.len(), |i| i + 1),
    };
    let after_row = match part.move_run_to(&p.feature, &last, slot) {
        cad_core::document::MoveTo::Stays => return plain(state),
        cad_core::document::MoveTo::Refused(why) => return Err(refuse(why)),
        cad_core::document::MoveTo::After(row) => row,
    };
    // the objects that move: the row's absorbed sketches, then its lead;
    // they go after the last object of the row before them
    let under = crate::part::absorbed(d);
    let row_objects = |lead: ObjectId| -> Vec<ObjectId> {
        let mut v: Vec<ObjectId> = under
            .iter()
            .filter(|(_, by)| **by == lead)
            .map(|(s, _)| *s)
            .collect();
        v.push(lead);
        v
    };
    let group: Vec<ObjectId> = run.iter().flat_map(|r| row_objects(*r)).collect();
    let after_object = match &after_row {
        None => None,
        Some(row) => {
            let r = d.object_id(row)?;
            row_objects(r)
                .into_iter()
                .max_by_key(|x| d.model.doc.order().iter().position(|o| o == x))
        }
    };
    let failing: std::collections::BTreeSet<ObjectId> =
        d.results.failed().map(|(id, _)| id).collect();
    // what the step and a refusal call what moves: the row, or how many
    let what = if run.len() > 1 {
        format!("{} Features", run.len())
    } else {
        d.label_of(lead)
    };
    let name = format!("Reorder {what}");
    // and a refusal, in the user's language
    let shown = if run.len() > 1 {
        words::count_features(run.len())
    } else {
        cad_words::Text::verbatim(d.label_of(lead))
    };
    d.model
        .begin(&name)
        .map_err(|_| refuse(crate::doc::FINISH_FIRST))?;
    // the app's step that goes with it, in the same undo step: the folders
    // a row dragged into one or out changed
    if let Some(n) = p.library_step {
        d.model
            .set_attr(crate::objects::LIBRARY_STEP, Some(serde_json::json!(n)));
    }
    let moved = d
        .model
        .move_objects(&group, after_object)
        .map_err(|e| refuse(e.text()));
    let moved = match moved {
        Ok(m) => m,
        Err(err) => {
            let _ = d.model.abort();
            return Err(err);
        }
    };
    if !moved {
        // the app's step alone, kept where there is one
        if p.library_step.is_some() {
            d.model.commit().map_err(|e| refuse(e.text()))?;
            d.modified = true;
        } else {
            let _ = d.model.abort();
        }
        return plain(crate::tree::tree(d));
    }
    crate::part::rechain(&mut d.model);
    d.rebuild(&cancel);
    let built: std::collections::BTreeSet<ObjectId> = d.model.doc.built().iter().copied().collect();
    let broke: Vec<ObjectId> = d
        .model
        .doc
        .order()
        .iter()
        .copied()
        .filter(|id| {
            built.contains(id)
                && !failing.contains(id)
                && d.results
                    .get(*id)
                    .is_some_and(|b| matches!(&b.result, Err(e) if e.is_failure()))
        })
        .collect();
    if !broke.is_empty() {
        let why = |id: ObjectId| {
            d.results
                .get(id)
                .and_then(|b| b.result.as_ref().err())
                .map_or_else(|| words::IT_DOES_NOT_BUILD.into(), |e| e.summary.clone())
        };
        let mine = broke.iter().find(|id| group.contains(id)).copied();
        let message = match mine {
            Some(m) if run.len() == 1 => {
                words::lead_cannot_go_there_it_would(d.label_of(lead), why(m))
            }
            // one of a run: that one named
            Some(m) => words::what_cannot_go_there_m_would(d.label_of(m), shown, why(m)),
            None => {
                let labels: Vec<String> = broke.iter().map(|id| d.label_of(*id)).collect();
                words::what_cannot_go_there_labels_would(
                    why(broke[0]),
                    cad_model::listed(&labels),
                    shown,
                )
            }
        };
        let _ = d.model.abort();
        d.rebuild(&cancel);
        return Err(refuse(message));
    }
    let kept = d.model.history.open.as_ref().is_some_and(|s| !s.is_empty());
    d.model.commit().map_err(|e| refuse(e.text()))?;
    d.modified |= kept;
    plain(crate::tree::tree(d))
}

/// Whether `n` is the part's own: itself, its origin, its standard planes
/// and axes, which are never left out of a build.
pub(crate) fn is_own(n: &ObjectName) -> bool {
    let n = n.as_str();
    n == PART || n == ORIGIN || PLANES.contains(&n) || AXES.contains(&n)
}

/// `feature.suppress` (Suppress and
/// Unsuppress): `features` left out of the build or put back, one undo
/// step ("Suppress Fillet1", "Unsuppress 3 Features"), the part built
/// anew. Left out, what does not build without one is suppressed with it
/// (the rebuild's `Suppressed::With`), never failed. Put back, one
/// suppressed with another puts that one back too, a feature's parents
/// coming back with it, until each builds or fails on its
/// own. The part's own planes, axes and origin are always there.
pub fn suppress(e: &mut Engine, p: pf::SuppressParams) -> Answer {
    let cancel = e.cancel.clone();
    let d = e.doc_mut(p.doc)?;
    d.no_session()?;
    if p.features.is_empty() {
        return Err(refuse(if p.suppressed {
            words::WHICH_FEATURES_ARE_SUPPRESSED
        } else {
            words::WHICH_FEATURES_ARE_PUT_BACK
        }));
    }
    let own = is_own;
    let mut ids: Vec<ObjectId> = vec![];
    for name in &p.features {
        if own(name) {
            return Err(refuse(words::THE_STANDARD_PLANES_AXES_AND_ORIGIN));
        }
        let id = d.object_id(name)?;
        // the Base is the part's bodies themselves
        if p.suppressed && crate::base::base_of(&d.model.doc).is_some_and(|(b, _)| b == id) {
            return Err(refuse(words::id_keeps_the_parts_bodies_it(d.label_of(id))));
        }
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    // suppressed here: its own flag, or left out of the configuration
    // showing
    let changes = ids.iter().any(|id| {
        let flag = d
            .model
            .doc
            .get(*id)
            .is_some_and(|o| o.suppressed || o.left_out);
        if p.suppressed {
            !flag
        } else {
            d.suppressed(*id).is_some()
        }
    });
    if !changes {
        return plain(crate::tree::tree(d));
    }
    let verb = if p.suppressed {
        "Suppress"
    } else {
        "Unsuppress"
    };
    let name = match ids.as_slice() {
        [one] => format!("{verb} {}", d.label_of(*one)),
        many => format!("{verb} {} Features", many.len()),
    };
    d.model
        .begin(&name)
        .map_err(|_| refuse(crate::doc::FINISH_FIRST))?;
    // each pass puts back at least one the user suppressed: as many passes
    // as there are objects at most
    // always in the configuration showing: the flag with one configuration, left out or put back
    // there with more (`Model::suppress_here`)
    let mut todo = ids.clone();
    for _ in 0..=d.model.doc.len() {
        if let Err(err) = d.model.suppress_here(&todo, p.suppressed) {
            let _ = d.model.abort();
            d.rebuild(&cancel);
            return Err(refuse(err.0));
        }
        d.rebuild(&cancel);
        if p.suppressed {
            break;
        }
        let mut with: Vec<ObjectId> = vec![];
        for id in &ids {
            if let Some(cad_model::Suppressed::With(root)) = d.suppressed(*id)
                && d.model
                    .doc
                    .get(root)
                    .is_some_and(|o| o.suppressed || o.left_out)
                && !with.contains(&root)
            {
                with.push(root);
            }
        }
        if with.is_empty() {
            break;
        }
        todo = with;
    }
    let kept = d.model.history.open.as_ref().is_some_and(|s| !s.is_empty());
    d.model.commit().map_err(|e| refuse(e.text()))?;
    d.modified |= kept;
    plain(crate::tree::tree(d))
}

/// The sketches `feature` is made of, used up and so hidden as it is made (a
/// loft's profiles and guides, a sweep's profile and path: the kernel's
/// `show_unused_sketches`); in Free mode none: the Curves stay shown, Hide
/// and Show the user's alone. A script's
/// feature hides them too.
pub(crate) fn used_up(d: &Doc, feature: &Feature) -> Vec<ObjectId> {
    if crate::free::is_free(&d.model.doc) {
        return Vec::new();
    }
    match feature {
        Feature::Extrude(x) => x.profile.sketches(),
        Feature::Revolve(r) => r.profile.sketches(),
        Feature::BaseFlange(x) => x.profile.sketch().into_iter().collect(),
        Feature::NormalCut(x) => x.profile.sketch().into_iter().collect(),
        Feature::SketchedBend(x) => x.profile.sketch().into_iter().collect(),
        Feature::Jog(x) => x.profile.sketch().into_iter().collect(),
        Feature::Tab(x) => x.profile.sketch().into_iter().collect(),
        Feature::Hole(Hole {
            at: HoleAt::Sketch { sketch },
            ..
        }) => vec![*sketch],
        Feature::Loft(l) => l.sketches(),
        Feature::Sweep(s) => s.sketches(),
        f => crate::surfaces::sketches(f)
            .unwrap_or_else(|| crate::surfaceops::absorbs(f).into_iter().collect()),
    }
}

#[cfg(test)]
mod detail_tests {
    use super::detail_said;

    /// OCCT's exception, its type and message, goes; the app's lines stay,
    /// and the bridge's own sentence too unless the message has it.
    #[test]
    fn a_details_occt_words_go_to_the_log() {
        let (kept, occt) = detail_said(
            "StdFail_NotDone: BRep_API: command not done",
            "It does not fit",
        );
        assert_eq!((kept.as_str(), occt.len()), ("", 1));
        let (kept, occt) = detail_said(
            "edges 2: it is gone\ngp_VectorWithNullMagnitude: gp_Vec::Normalize() - vector has zero norm\nan unknown C++ exception",
            "x",
        );
        assert_eq!(kept, "edges 2: it is gone");
        assert_eq!(occt.len(), 2);
        let own =
            "Standard_Failure: cad-occt: The fill could not make a surface inside these edges";
        assert_eq!(
            detail_said(own, "This feature could not be built").0,
            "The fill could not make a surface inside these edges"
        );
        assert_eq!(
            detail_said(own, "The fill could not make a surface inside these edges").0,
            ""
        );
        // the surfaces' sentence for the user, which the message carries
        let said = "Standard_Failure: cad: A curve stops inside a face";
        assert_eq!(
            detail_said(said, "A curve stops inside a face"),
            (String::new(), vec![])
        );
        assert_eq!(detail_said(said, "x").0, "A curve stops inside a face");
        // sent by its id, it is kept in English
        let by_id = r#"Standard_Failure: cad: {"id":"occt-surfaces-a-curve-stops-inside-a-face"}"#;
        assert_eq!(
            detail_said(by_id, "x").0,
            "A curve stops inside a face. Draw it to the edge, or turn on Extend."
        );
        assert_eq!(
            detail_said(
                by_id,
                "A curve stops inside a face. Draw it to the edge, or turn on Extend."
            )
            .0,
            ""
        );
        // a line of the app's with a colon is not taken for OCCT's
        assert_eq!(
            detail_said("copies_only 1: not a body", "x").0,
            "copies_only 1: not a body"
        );
    }
}
