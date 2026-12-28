//! Reference geometry on the engine's side:
//! the protocol's Plane, Axis and Point specs made into the feature
//! library's `Datum` and back, their references named as the protocol
//! names them, the handles the app's tool and its edit read, what the tree
//! lists (`Part.planes`, `axes`, `points`), the references' bases kept by
//! the timeline (as a sketch's on a face are), and a sketch's support on a
//! reference plane.
//!
//! A datum reads the model as it is before it, as a sketch does: a
//! reference picked on the part at the bar, or on a later feature, is
//! found again on the bodies before it by its reference; one only what
//! comes after it has is refused, saying so. References that do not fit
//! the method are refused before anything is made, in the method's words
//! (the attacher's table); a placement that cannot be had (three points in
//! a line, planes that never meet) is a datum that fails.

use crate::doc::{AXES, Doc, ORIGIN, PART, PLANES};
use crate::part::Upto;
use crate::refuse;
use cad_core::document::{RefAxis, RefPlane, RefPoint};
use cad_core::ids::{ElementKind, ElementName, ObjectName};
use cad_features::attach::{self, AxisMethod, Frame, Method, PlaneMethod, PointMethod};
use cad_features::datum::{self, DatumKind, DatumRef, Lost, Placed, Reads, Standard};
use cad_features::{Datum, Feature, Target};
use cad_model::{Model, ObjectId};
use cad_protocol::RpcError;
use cad_protocol::methods::feature as pf;
use cad_protocol::methods::feature::{PickRef, ToolCall};
use cad_topo::{Kind, Reference};
use cad_words::engine::refgeom as words;
use std::collections::BTreeMap;

/// A datum's kind, when `id` is one.
pub(crate) fn kind_of(d: &Doc, id: ObjectId) -> Option<DatumKind> {
    match d.model.doc.get(id).map(|o| &o.data) {
        Some(Feature::Datum(x)) => Some(x.kind()),
        _ => None,
    }
}

/// Where datum `id` is: as it built, or where its last good build put it
/// (a datum that fails now shows there, its card saying why it does not
/// follow); none when it never built.
pub(crate) fn placed(d: &Doc, id: ObjectId) -> Option<Placed> {
    d.results.last_good(id).and_then(|b| b.datum().cloned())
}

/// Where datum `id` is, only when it built now.
pub(crate) fn placed_now(d: &Doc, id: ObjectId) -> Option<Placed> {
    d.results.ok(id).and_then(|b| b.datum().cloned())
}

/// Whether `object` comes before position `at` of the timeline (a new
/// datum's at the bar).
fn comes_before(d: &Doc, object: ObjectId, at: usize) -> bool {
    d.model
        .doc
        .order()
        .iter()
        .position(|o| *o == object)
        .is_some_and(|i| i < at)
}

/// The timeline's position a datum (`id`, none for a new one at the bar)
/// reads the model before.
fn position(d: &Doc, id: Option<ObjectId>) -> usize {
    match id {
        Some(id) => d
            .model
            .doc
            .order()
            .iter()
            .position(|o| *o == id)
            .unwrap_or(d.at_bar()),
        None => d.at_bar(),
    }
}

pub(crate) fn standard_named(object: &str) -> Option<Standard> {
    Some(match object {
        o if o == PLANES[0] => Standard::XyPlane,
        o if o == PLANES[1] => Standard::XzPlane,
        o if o == PLANES[2] => Standard::YzPlane,
        o if o == AXES[0] => Standard::XAxis,
        o if o == AXES[1] => Standard::YAxis,
        o if o == AXES[2] => Standard::ZAxis,
        o if o == ORIGIN => Standard::Origin,
        _ => return None,
    })
}

pub(crate) fn standard_name(s: Standard) -> &'static str {
    match s {
        Standard::XyPlane => PLANES[0],
        Standard::XzPlane => PLANES[1],
        Standard::YzPlane => PLANES[2],
        Standard::XAxis => AXES[0],
        Standard::YAxis => AXES[1],
        Standard::ZAxis => AXES[2],
        Standard::Origin => ORIGIN,
    }
}

fn kind_of_element(k: ElementKind) -> Kind {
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

/// A reference as the protocol names it, made lasting for datum `me` (none:
/// a new one at the bar).
fn ref_from(d: &Doc, r: &pf::ElementRef, me: Option<ObjectId>) -> Result<DatumRef, RpcError> {
    let at = position(d, me);
    let object = r.object.as_str();
    let element = r.element.as_str();
    if element.is_empty() {
        if let Some(which) = standard_named(object) {
            return Ok(DatumRef::Standard { which });
        }
        let id = d
            .model
            .doc
            .by_name(object)
            .map(|o| o.id)
            .ok_or_else(|| refuse(words::A_REFERENCE_IT_IS_PLACED_BY))?;
        let label = d.label_of(id);
        match d.model.doc.get(id).map(|o| &o.data) {
            Some(Feature::Datum(_)) => {
                if Some(id) == me || !comes_before(d, id, at) {
                    return Err(refuse(words::label_is_made_after_it_so(&label)));
                }
                return Ok(DatumRef::Datum { datum: id });
            }
            // a curve in space places it by its edge
            Some(Feature::ProjectedCurve(_) | Feature::Bridge(_)) => {
                return Err(refuse(words::label_is_a_curve_pick_its(&label)));
            }
            _ => {
                return Err(refuse(words::label_is_not_a_plane_an(&label)));
            }
        }
    }
    // a sketch's curve or point, by its tag (construction too)
    if let Some(o) = d.model.doc.by_name(object)
        && let Feature::Sketch(s) = &o.data
    {
        if !comes_before(d, o.id, at) {
            return Err(refuse(words::label_is_made_after_it_so(&o.label)));
        }
        let number = |prefix: &str| {
            element
                .strip_prefix(prefix)
                .and_then(|n| n.parse::<usize>().ok())
        };
        let tag = |n: usize| {
            s.tags
                .get(n)
                .copied()
                .ok_or_else(|| refuse(words::that_is_no_longer_in_label(&o.label)))
        };
        if let Some(n) = number("Geo") {
            let tag = tag(n)?;
            return Ok(match crate::features::is_point(s, n) {
                true => DatumRef::Point {
                    sketch: o.id,
                    tag,
                    at: 0,
                },
                false => DatumRef::Curve { sketch: o.id, tag },
            });
        }
        for (prefix, which) in [("Start", 0u8), ("End", 1), ("Mid", 2), ("Center", 2)] {
            if let Some(n) = number(prefix) {
                return Ok(DatumRef::Point {
                    sketch: o.id,
                    tag: tag(n)?,
                    at: which,
                });
            }
        }
        return Err(refuse(words::PICK_A_CURVE_OR_A_POINT));
    }
    // a curve in space's edge, which no body has
    if let Some(p) = crate::surfaces::curve3d(d, r, me) {
        return match p? {
            cad_features::Pick::Curve3d {
                curve,
                edge: Some(edge),
            } => Ok(DatumRef::Curve3d { curve, edge }),
            _ => Err(refuse(words::PICK_A_CURVES_EDGE)),
        };
    }
    // a body's face, edge or vertex, on the part before it
    let (kind, index) = r
        .element
        .parse()
        .map(|(k, i)| (kind_of_element(k), i))
        .ok_or_else(|| refuse(words::THAT_CANNOT_PLACE_IT_PICK_A))?;
    let upto = if object == PART {
        match me {
            Some(f) => Upto::Before(f),
            None => Upto::Bar,
        }
    } else {
        Upto::Through(d.object_id(&r.object)?)
    };
    let word = match kind {
        Kind::Face => words::FACE,
        Kind::Edge => words::EDGE,
        Kind::Vertex => words::VERTEX,
    };
    let gone = || refuse(words::that_word_is_not_on_the(word));
    let named = d.bodies(upto);
    let (body, local) = named.locate(kind, index).ok_or_else(gone)?;
    let target = Target {
        body: body.id,
        reference: Reference::to(&body.shape, kind, local).ok_or_else(gone)?,
    };
    // found again on the bodies before the datum
    let before = d.bodies(match me {
        Some(f) => Upto::Before(f),
        None => Upto::Bar,
    });
    let after = || refuse(words::that_word_is_made_by_a(word));
    let was = before.get(target.body).ok_or_else(after)?;
    let verdict = cad_topo::resolve(&target.reference, &was.shape);
    let local = match verdict.one() {
        Some(i) => i,
        None if verdict.all().len() > 1 => {
            return Err(refuse(words::that_word_was_split_by_a(word)));
        }
        None => return Err(after()),
    };
    Ok(DatumRef::Element {
        target: Target {
            body: was.id,
            reference: Reference::to(&was.shape, kind, local).ok_or_else(after)?,
        },
        base: Some(was.changed_by),
    })
}

/// What the feature library reads a datum's references through, on the
/// engine's results as they are.
fn with_reads<T>(d: &Doc, f: impl FnOnce(&Reads<'_>) -> T) -> T {
    let read = |o: ObjectId| d.results.effective(o).cloned();
    let failed = |o: ObjectId| {
        d.results
            .get(o)
            .and_then(|b| b.result.as_ref().err())
            .map(|e| e.message.clone())
    };
    let sketch = |o: ObjectId| crate::sketch_model::current(d, o);
    f(&Reads {
        read: &read,
        failed: &failed,
        sketch: &sketch,
        last: &[],
    })
}

/// A Plane, Axis or Point spec as the feature library's datum, for datum
/// `me` (none: a new one at the bar); none for any other spec. Its
/// references must be there before it and fit its method, else it is
/// refused in the method's words; nothing is made.
pub(crate) fn datum_of(
    d: &Doc,
    method: Method,
    refs: &[pf::ElementRef],
    value: f64,
    me: Option<ObjectId>,
) -> Result<Feature, RpcError> {
    (|| {
        if !value.is_finite() {
            return Err(refuse(words::value_is_not_a_number(value)));
        }
        let refs = refs
            .iter()
            .map(|r| ref_from(d, r, me))
            .collect::<Result<Vec<_>, _>>()?;
        let before = me.and_then(|id| match &d.model.doc.get(id)?.data {
            Feature::Datum(x) => Some(x),
            _ => None,
        });
        let x = Datum {
            fixed: None,
            // a script's planes stay as they were: its file is the script
            // alone and says nothing of when it was written, so one written
            // before that changed would have its planes turned
            axes: (!d.algo)
                .then(|| Datum::axes_after(method, before))
                .flatten(),
            method,
            refs,
            value: if matches!(
                method,
                Method::Plane(PlaneMethod::Offset | PlaneMethod::Angle)
            ) {
                value
            } else {
                0.0
            },
        };
        // each reference as the table reads it now: one that gives nothing
        // is said, one of the wrong kind refused in the method's words
        let inputs = with_reads(d, |reads| datum::inputs_of(&x, reads));
        let mut ready = vec![];
        for i in inputs {
            match i {
                Ok(i) => ready.push(i),
                Err(Lost::Gone(why) | Lost::Failed(why)) => return Err(refuse(why)),
            }
        }
        attach::check(method, &ready).map_err(refuse)?;
        // an axis or a point that cannot be placed is refused; a plane is
        // made and fails, saying why, as the kernel's DatumPlane does
        if !matches!(method, Method::Plane(_))
            && let Err(why) = attach::place(method, &ready, x.value)
        {
            log::debug!("{why}");
            return Err(refuse(words::IT_CANNOT_BE_PLACED_BY_THOSE));
        }
        Ok(Feature::Datum(x))
    })()
}

/// The bodies as feature `base` leaves them, each fold once.
#[derive(Default)]
struct Throughs<'a> {
    folds: BTreeMap<ObjectId, crate::part::PartBodies<'a>>,
}

/// A datum's reference as the protocol names it now: a body's element on
/// the part as the feature that left its body so leaves it (what
/// `ref_from` reads back), a sketch's curve or point by its number now, a
/// plane, axis or point by its object; one lost as it was last named, or
/// by its id.
fn ref_name<'a>(
    d: &'a Doc,
    throughs: &mut Throughs<'a>,
    found: &[(Target, Target)],
    r: &DatumRef,
) -> (pf::ElementRef, bool) {
    let plain = |object: ObjectName| pf::ElementRef {
        object,
        element: ElementName(String::new()),
    };
    match r {
        DatumRef::Standard { which } => (plain(ObjectName(standard_name(*which).into())), false),
        DatumRef::Datum { datum } => {
            let gone = d.model.doc.get(*datum).is_none();
            (plain(d.name_of(*datum)), gone)
        }
        DatumRef::Element { target, base } => {
            let target = found
                .iter()
                .find(|(made, _)| made == target)
                .map_or(target, |(_, now)| now);
            let named = base.and_then(|base| {
                let folds = throughs
                    .folds
                    .entry(base)
                    .or_insert_with(|| d.bodies(Upto::Through(base)));
                let body = folds.get(target.body)?;
                let local = cad_topo::resolve(&target.reference, &body.shape).one()?;
                let all = folds.index_in_all(body.id, target.kind(), local)?;
                Some(pf::ElementRef {
                    object: d.name_of(base),
                    element: ElementName::new(element_kind(target.kind()), all),
                })
            });
            match named {
                Some(n) => (n, false),
                None => {
                    let hex = target.reference.id.hex();
                    (
                        pf::ElementRef {
                            object: d.name_of(base.unwrap_or(target.body)),
                            element: ElementName(format!(
                                "?{}{}",
                                target.kind().word(),
                                &hex[..12.min(hex.len())]
                            )),
                        },
                        true,
                    )
                }
            }
        }
        DatumRef::Curve3d { curve, edge } => {
            let gone = crate::surfaces::curve3d_edge(d, *curve, edge).is_none();
            let named = crate::surfaces::curve3d_ref(d, *curve, &Some(edge.clone()));
            (named, gone)
        }
        DatumRef::Curve { sketch, tag } | DatumRef::Point { sketch, tag, .. } => {
            let at = match d.model.doc.get(*sketch).map(|o| &o.data) {
                Some(Feature::Sketch(s)) => s.tags.iter().position(|t| t == tag),
                _ => None,
            };
            let prefix = match r {
                DatumRef::Point { at: 0, .. } => "Start",
                DatumRef::Point { at: 1, .. } => "End",
                DatumRef::Point { .. } => "Mid",
                _ => "Geo",
            };
            match at {
                Some(i) => (
                    pf::ElementRef {
                        object: d.name_of(*sketch),
                        element: ElementName(format!("{prefix}{i}")),
                    },
                    false,
                ),
                None => (
                    pf::ElementRef {
                        object: d.name_of(*sketch),
                        element: ElementName(format!("?{prefix}{tag}")),
                    },
                    true,
                ),
            }
        }
    }
}

/// A datum's call as it makes it again now (`feature.get`), and its
/// references lost (`GetResult::lost`): each named as it is now.
pub(crate) fn call_from(d: &Doc, id: ObjectId, x: &Datum) -> (pf::ToolCall, Vec<pf::PlacedRef>) {
    let found = d.results.last_good(id).map_or(&[][..], |b| b.refs());
    let lost_now = lost_refs(d, id, x);
    let mut throughs = Throughs::default();
    let mut refs = vec![];
    let mut lost = vec![];
    for (k, r) in x.refs.iter().enumerate() {
        let (name, gone) = ref_name(d, &mut throughs, found, r);
        if gone || lost_now.contains(&k) {
            lost.push(pf::PlacedRef {
                element: name.clone(),
                points: vec![],
                problem: Some(cad_words::Text::verbatim(pf::LOST_MISSING)),
                label: None,
                body: None,
                met: None,
                joined: false,
                section: None,
                tension: None,
            });
        }
        refs.push(name);
    }
    let picks = || refs.iter().map(PickRef::from);
    let call = match x.method {
        Method::Plane(method) => {
            let c = ToolCall::of(&cad_tools::REF_PLANE)
                .with_choice(
                    "plane_method",
                    &crate::calls::said(serde_json::json!(method)),
                )
                .with_picks("refs", picks());
            match method {
                PlaneMethod::Offset => c.with_param("offset", x.value),
                PlaneMethod::Angle => c.with_param("angle", x.value),
                _ => c,
            }
        }
        Method::Axis(method) => {
            let input = match method {
                AxisMethod::Line => "line",
                AxisMethod::TwoPlanes => "planes",
                AxisMethod::Cylinder => "round",
                AxisMethod::TwoPoints => "points",
            };
            ToolCall::of(&cad_tools::REF_AXIS)
                .with_choice(
                    "axis_method",
                    &crate::calls::said(serde_json::json!(method)),
                )
                .with_picks(input, picks())
        }
        Method::Point(method) => {
            let input = match method {
                PointMethod::Vertex => "vertex",
                PointMethod::ArcCentre => "arc",
                PointMethod::FaceCentre => "face",
            };
            ToolCall::of(&cad_tools::REF_POINT)
                .with_choice(
                    "point_method",
                    &crate::calls::said(serde_json::json!(method)),
                )
                .with_picks(input, picks())
        }
    };
    (call, lost)
}

/// Which of a datum's references give nothing now (by their place in its
/// list): what its build lost.
fn lost_refs(d: &Doc, id: ObjectId, x: &Datum) -> Vec<usize> {
    if d.results.ok(id).is_some() {
        return vec![];
    }
    with_reads(d, |reads| datum::inputs_of(x, reads))
        .iter()
        .enumerate()
        .filter(|(_, i)| matches!(i, Err(Lost::Gone(_))))
        .map(|(k, _)| k)
        .collect()
}

/// Where a datum's handle goes when its tool edits it (`feature.get`, the
/// kernel's): a plane's origin and normal, an offset one's on what it is
/// offset from; an axis's point and direction; a point's place and its
/// frame's z. Its last good place where it fails now.
pub(crate) fn handle(d: &Doc, id: ObjectId, x: &Datum) -> Option<([f64; 3], [f64; 3])> {
    let p = placed(d, id)?;
    let f = p.frame;
    Some(match x.method {
        Method::Plane(PlaneMethod::Offset) => (
            [
                f.origin[0] - f.z[0] * x.value,
                f.origin[1] - f.z[1] * x.value,
                f.origin[2] - f.z[2] * x.value,
            ],
            f.z,
        ),
        _ => (f.origin, f.z),
    })
}

/// What a datum's build answers (`FeatureResult`, the kernel's `arrow`):
/// an axis its point and direction, a point its place and up; a plane
/// nothing.
pub(crate) fn arrow(d: &Doc, id: ObjectId, x: &Datum) -> Option<([f64; 3], [f64; 3])> {
    let p = placed_now(d, id)?;
    match x.kind() {
        DatumKind::Plane => None,
        DatumKind::Axis => Some((p.frame.origin, p.frame.z)),
        DatumKind::Point => Some((p.frame.origin, [0.0, 0.0, 1.0])),
    }
}

/// The made planes, axes and points before the bar, as the tree lists
/// them after the part's own: each where it is, or where it last was when
/// it fails now (its card says so); one that never built, or suppressed,
/// is left out.
pub(crate) fn listed(d: &Doc) -> (Vec<RefPlane>, Vec<RefAxis>, Vec<RefPoint>) {
    let (mut planes, mut axes, mut points) = (vec![], vec![], vec![]);
    for id in d.model.doc.built() {
        let Some(o) = d.model.doc.get(*id) else {
            continue;
        };
        let Feature::Datum(x) = &o.data else {
            continue;
        };
        // suppressed, it is not there to draw or pick
        if d.suppressed(*id).is_some() {
            continue;
        }
        let Some(p) = placed(d, *id) else {
            continue;
        };
        let f = p.frame;
        let name = ObjectName(o.name.clone());
        match x.kind() {
            DatumKind::Plane => planes.push(RefPlane {
                name,
                kept_label: o.label.clone(),
                frame: [f.origin, f.x, f.y, f.z],
                standard: None,
                id: Some(o.id.0),
            }),
            DatumKind::Axis => axes.push(RefAxis {
                name,
                kept_label: o.label.clone(),
                origin: f.origin,
                direction: f.z,
                standard: false,
            }),
            DatumKind::Point => points.push(RefPoint {
                name,
                kept_label: o.label.clone(),
                at: f.origin,
                standard: false,
            }),
        }
    }
    (planes, axes, points)
}

/// Each datum reads each body as the feature just before it left it: its
/// references' bases derived again from the timeline, as `part::rechain`
/// derives the features' and `sketch_model::rebase` a sketch's (none where
/// nothing before the datum makes the body: it is missing). In the open
/// step; what changed, by id.
pub(crate) fn rebase(m: &mut Model<Feature>) -> Vec<ObjectId> {
    let order: Vec<ObjectId> = m.doc.order().to_vec();
    let mut last: BTreeMap<ObjectId, ObjectId> = BTreeMap::new();
    // a join's result is the whole part after it: a body it made beside
    // its own (a mirror's image, a pattern's copy) is in it too
    let mut last_join: Option<ObjectId> = None;
    let mut moves: Vec<(ObjectId, Datum)> = vec![];
    for &id in &order {
        let Some(o) = m.doc.get(id) else {
            continue;
        };
        match &o.data {
            Feature::Datum(x) => {
                let mut want = x.clone();
                for r in &mut want.refs {
                    if let DatumRef::Element { target, base } = r {
                        *base = last.get(&target.body).copied().or(last_join);
                    }
                }
                if want != *x {
                    moves.push((id, want));
                }
            }
            Feature::Sketch(_) => {}
            // the Base keeps many: each its own after it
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
        let _ = m.set(id, |o| o.data = Feature::Datum(want));
    }
    changed
}

/// The rows a datum is placed by (`Feature::uses`): the rows of the
/// sketches and the other datums it takes, and of the bodies its elements
/// are on.
pub(crate) fn uses(x: &Datum) -> Vec<ObjectId> {
    let mut out = vec![];
    for r in &x.refs {
        let id = match r {
            DatumRef::Standard { .. } => continue,
            DatumRef::Datum { datum } => *datum,
            DatumRef::Element { target, .. } => target.body,
            DatumRef::Curve { sketch, .. } | DatumRef::Point { sketch, .. } => *sketch,
            DatumRef::Curve3d { curve, .. } => *curve,
        };
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// A sketch's plane on reference plane `id` (`sketch.create`,
/// `sketch.set_support`), for a sketch at `sketch` (none: a new one at the
/// bar): its frame, as FreeCAD's FlatFace puts a sketch on a plane object
/// (its own frame: the normal its z, the origin its own, the x its x).
/// Refused when it is made after the sketch, or is no plane.
pub(crate) fn sketch_plane(
    d: &Doc,
    id: ObjectId,
    sketch: Option<ObjectId>,
) -> Result<Frame, RpcError> {
    let label = d.label_of(id);
    match kind_of(d, id) {
        Some(DatumKind::Plane) => {}
        Some(_) | None => return Err(refuse(words::label_is_not_a_plane(&label))),
    }
    if let Some(s) = sketch
        && !comes_before(d, id, position(d, Some(s)))
    {
        return Err(refuse(words::that_is_made_after_label_of(d.label_of(s))));
    }
    placed(d, id)
        .map(|p| p.frame)
        .ok_or_else(|| refuse(words::label_did_not_build_fix_it(&label)))
}
