//! `interface.*` and `assembly.interface` (draft): the
//! sketches, planes, axes, points and surfaces a part offers, and its copies of other
//! parts' (`cad_core::interface`).
//!
//! Both are notes on the part's own objects (attributes, so no fingerprint
//! and no kept result changes with them). A copy is an ordinary sketch on a
//! plane that does not move, or a plane held where it is, so everything that
//! takes a sketch or a plane takes it, and it builds with no other file; a
//! copy of a surface is an Import whose kept copy is the surface itself, its elements' ids made from those it has in the part it
//! is from, so what is built on it finds them after an Update. It
//! changes only when the app sends its item again (`interface.use`); until
//! its link is broken nothing else edits it ([`not_a_copy`]).

use crate::doc::Doc;
use crate::part::Upto;
use crate::{Answer, Engine, plain, refuse};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use cad_core::assembly::Placement;
use cad_core::ids::ObjectName;
use cad_core::interface::{
    InterfaceKind, InterfaceOrigin, InterfaceRow, InterfaceSource, InterfaceUse, PartInterface,
    PartSources, update_refused, use_refused, way_back,
};
use cad_features::attach::Method;
use cad_features::import::{FileRef, Import, ImportBody, import_body};
use cad_features::{Body, Datum, DatumKind, Feature, Frame, Plane, Sketch};
use cad_model::{Document, Object, ObjectId};
use cad_occt::Shape;
use cad_protocol::RpcError;
use cad_protocol::interface::{
    ApplyParams, ApplyResult, BreakParams, DrawnSurface, InterfaceItem, OfferParams, OfferedAs,
    OfferedParams, OfferedResult, ReadParams, ReadResult, UseItem, UseParams, UseResult,
    WholeInterface,
};
use cad_protocol::sketch::{GeoId, GeometryItem, SketchOp, SketchState, Space};
use cad_topo::NamedShape;
use cad_words::engine::interface as words;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

/// The attribute of a sketch or plane the part offers (`true`).
const OFFERED: &str = "interface";
/// The attribute of a copy: its [`InterfaceOrigin`].
const ORIGIN: &str = "interface_from";

fn offered(o: &Object<Feature>) -> bool {
    o.attrs.contains_key(OFFERED)
}

/// Where a copy is from; none: the part's own object.
pub(crate) fn origin_of(o: &Object<Feature>) -> Option<InterfaceOrigin> {
    serde_json::from_value(o.attrs.get(ORIGIN)?.clone()).ok()
}

/// Whether `o` is a copy of another part's item.
pub(crate) fn is_copy(o: &Object<Feature>) -> bool {
    o.attrs.contains_key(ORIGIN)
}

/// Refuses an edit of a copy of another part's item: it is changed in the
/// part it is from, or once its link is broken.
pub(crate) fn not_a_copy(d: &Doc, id: ObjectId) -> Result<(), RpcError> {
    match d.model.doc.get(id).and_then(|o| Some((o, origin_of(o)?))) {
        Some((o, from)) => Err(refuse(words::label_is_from_part(
            &o.label,
            &from.source.label,
        ))),
        None => Ok(()),
    }
}

/// The part's interface as its state says it.
pub(crate) fn of_part(d: &Doc) -> PartInterface {
    let doc = &d.model.doc;
    let mut offers: Vec<ObjectName> = doc
        .order()
        .iter()
        .filter_map(|id| doc.get(*id))
        .filter(|o| offered(o) && !is_copy(o))
        .map(|o| ObjectName(o.name.clone()))
        .collect();
    offers
        .extend(surfaces(doc, &d.bodies(Upto::Bar)).map(|b| crate::part::body_id_name(doc, b.id)));
    PartInterface {
        offers,
        uses: uses_of(doc),
    }
}

/// The surface bodies among `bodies` that `doc` offers to other parts.
fn surfaces<'a>(
    doc: &Document<Feature>,
    bodies: &'a crate::part::PartBodies<'a>,
) -> impl Iterator<Item = &'a Body> + use<'a> {
    let offered = crate::bodies::offered(doc);
    bodies
        .iter()
        .filter(move |b| offered.contains(&b.id) && b.shape.topology.solids == 0)
}

/// How many surfaces' items are kept ([`surface_item`]).
const SURFACES_KEPT: usize = 32;

/// A surface's key and bytes, by the body's version: what an item is asked for
/// at every save and every edit of its part, worked out once for each shape.
static SURFACES: Mutex<Vec<(String, String, String)>> = Mutex::new(Vec::new());

/// The surface body `b`, `version` this state of it, as an item.
fn surface_item(doc: &Document<Feature>, b: &Body, version: String) -> Option<Arc<InterfaceItem>> {
    let kept = SURFACES.lock().ok().and_then(|s| {
        s.iter()
            .find(|(v, ..)| *v == version)
            .map(|(_, key, bytes)| (key.clone(), bytes.clone()))
    });
    let (key, bytes) = match kept {
        Some(k) => k,
        None => {
            let bytes = cad_features::base::encode(&b.shape).ok()?;
            let made = (surface_key(&b.shape.shape), BASE64.encode(bytes));
            if let Ok(mut s) = SURFACES.lock() {
                if s.len() >= SURFACES_KEPT {
                    s.remove(0);
                }
                s.push((version, made.0.clone(), made.1.clone()));
            }
            made
        }
    };
    Some(Arc::new(InterfaceItem {
        row: InterfaceRow {
            id: b.id.0,
            label: crate::bodies::plain_label(doc, b),
            kind: InterfaceKind::Surface,
            key,
            size: None,
        },
        surface: Some(bytes),
        ..InterfaceItem::default()
    }))
}

/// A surface's key: a hash of its elements' measures to nine figures, so one
/// built again to the same shape is not a change.
fn surface_key(shape: &Shape) -> String {
    use cad_occt::Kind;
    let all = cad_occt::rematch::Elements::of(shape);
    let mut said = String::new();
    // a length to a millionth of a millimetre at best, a big one to nine figures
    let mut say = |x: f64| {
        let x = if x.abs() < 1e-6 { 0.0 } else { x };
        said.push_str(&format!("{x:.8e} "));
    };
    for kind in [Kind::Face, Kind::Edge, Kind::Vertex] {
        say(f64::from(all.count(kind)));
        for i in 1..=all.count(kind) {
            if let Ok(m) = all.measure(kind, i) {
                say(f64::from(m.geometry));
                say(m.size);
                m.centre.iter().for_each(|x| say(*x));
            }
        }
    }
    format!("{:032x}", xxhash_rust::xxh3::xxh3_128(said.as_bytes()))
}

/// The bytes of a surface item, its shape read back.
fn surface_of(item: &InterfaceItem) -> Option<NamedShape> {
    let bytes = BASE64.decode(item.surface.as_ref()?).ok()?;
    cad_features::base::decode(&bytes).ok()
}

/// A surface as the view draws it: coarse, since it is only shown and picked by
/// its edges.
fn drawn(item: &InterfaceItem) -> Option<Box<DrawnSurface>> {
    let shape = surface_of(item)?.shape;
    let (low, high) = cad_occt::rematch::bound_box(&shape).ok()??;
    let size = (0..3)
        .map(|k| (high[k] - low[k]).powi(2))
        .sum::<f64>()
        .sqrt();
    let mesh = cad_features::mesh_shape_for_drawing(
        &shape,
        (size / 2000.0).max(0.01),
        &cad_occt::Cancel::default(),
    )
    .ok()?;
    let at = |p: &[f32]| [p[0], p[1], p[2]];
    let mut points = mesh.edge_positions.chunks_exact(3).map(at);
    Some(Box::new(DrawnSurface {
        triangles: mesh
            .positions
            .chunks_exact(9)
            .map(|t| [at(&t[..3]), at(&t[3..6]), at(&t[6..])])
            .collect(),
        edges: mesh
            .edge_points
            .iter()
            .map(|n| points.by_ref().take(*n as usize).collect())
            .collect(),
    }))
}

/// What `doc` offers, each item as `built` has it: a sketch on the plane it
/// was built on, a plane where it is. One that is not built (after the bar,
/// suppressed, failed) is not offered now.
fn items_of<'a>(
    doc: &Document<Feature>,
    built: impl Fn(ObjectId) -> Option<&'a cad_features::Built>,
    view: Option<&serde_json::Value>,
) -> Vec<Arc<InterfaceItem>> {
    // the app's: the planes the user sized, by their lasting names
    let sizes = view.and_then(|v| v.get("plane_sizes"));
    let sized = |o: &Object<Feature>, mut item: InterfaceItem| {
        if item.row.kind == InterfaceKind::Plane {
            let size = sizes.and_then(|s| s.get(&o.name));
            item.row.size = size.and_then(|r| serde_json::from_value(r.clone()).ok());
        }
        item
    };
    doc.built()
        .iter()
        .filter_map(|id| doc.get(*id))
        .filter(|o| offered(o) && !o.suppressed && !o.left_out)
        .filter_map(|o| Some(Arc::new(sized(o, item_of(o, built(o.id)?)?))))
        .collect()
}

fn item_of(o: &Object<Feature>, built: &cad_features::Built) -> Option<InterfaceItem> {
    let mut item = InterfaceItem {
        row: InterfaceRow {
            id: o.id.0,
            label: o.label.clone(),
            ..InterfaceRow::default()
        },
        ..InterfaceItem::default()
    };
    match &o.data {
        Feature::Sketch(s) => {
            let s = cad_features::placed::as_built(s, Some(built));
            item.row.kind = match s.state.space.is_some() {
                true => InterfaceKind::SpaceSketch,
                false => InterfaceKind::Sketch,
            };
            item.frame = [
                s.plane.origin,
                s.plane.x_axis,
                s.plane.y_axis,
                s.plane.normal,
            ];
            // its curves alone: a spline's control points mean nothing
            // without the relations that make them its own
            let model = cad_sketch::SketchModel::new(s.state);
            let from = model.state.space.as_deref();
            let mut space = Space::default();
            for (i, (g, tag)) in model.state.geometry.iter().zip(&s.tags).enumerate() {
                if model.is_internal(g.id) {
                    continue;
                }
                item.curves.push(GeometryItem {
                    id: GeoId(item.curves.len() as i32),
                    ..g.clone()
                });
                item.tags.push(*tag);
                if let Some(from) = from {
                    space.geometry.push(from.geometry.get(i)?.clone());
                    space.joined.push(from.joined.get(i).copied().unwrap_or(0));
                    space.drawn.push(from.drawn.get(i).copied().flatten());
                }
            }
            item.space = from.is_some().then(|| Box::new(space));
        }
        Feature::Datum(x) => {
            let f = built.datum()?.frame;
            item.row.kind = match x.kind() {
                DatumKind::Plane => InterfaceKind::Plane,
                DatumKind::Axis => InterfaceKind::Axis,
                DatumKind::Point => InterfaceKind::Point,
            };
            item.frame = [f.origin, f.x, f.y, f.z];
        }
        _ => return None,
    }
    item.row.key = key_of(&item);
    Some(item)
}

/// An item's key: a hash of what it is and where, to a millionth of a
/// millimetre, so a sketch solved again to the same shape is not a change.
fn key_of(item: &InterfaceItem) -> String {
    fn rounded(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Number(n) if n.is_f64() => {
                let x = (n.as_f64().unwrap_or(0.0) * 1e6).round() / 1e6;
                // no minus nought
                *v = serde_json::json!(x + 0.0);
            }
            serde_json::Value::Array(l) => l.iter_mut().for_each(rounded),
            serde_json::Value::Object(m) => m.values_mut().for_each(rounded),
            _ => {}
        }
    }
    // an axis is the same whichever way it is turned about itself, a point
    // whichever way it is turned
    let frame = match item.row.kind {
        InterfaceKind::Axis => vec![item.frame[0], item.frame[3]],
        InterfaceKind::Point => vec![item.frame[0]],
        _ => item.frame.to_vec(),
    };
    let mut v = serde_json::json!([item.row.kind, frame, item.curves, item.tags, item.space]);
    rounded(&mut v);
    // in one order whichever crates this was built with
    v.sort_all_objects();
    format!(
        "{:032x}",
        xxhash_rust::xxh3::xxh3_128(v.to_string().as_bytes())
    )
}

/// A part's interface as an assembly's engine holds it: what it offers, each
/// whole, and its copies of other parts' items.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Held {
    pub items: Vec<Arc<InterfaceItem>>,
    pub uses: Vec<InterfaceUse>,
}

impl Held {
    pub(crate) fn whole(&self) -> WholeInterface {
        WholeInterface {
            items: self.items.iter().map(|i| (**i).clone()).collect(),
            uses: self.uses.clone(),
        }
    }
}

impl From<WholeInterface> for Held {
    fn from(w: WholeInterface) -> Self {
        Self {
            items: w.items.into_iter().map(Arc::new).collect(),
            uses: w.uses,
        }
    }
}

/// The part's interface as it is now.
pub(crate) fn items(d: &Doc) -> Held {
    let doc = &d.model.doc;
    let mut items = items_of(doc, |id| d.results.ok(id).map(|b| &**b), d.data.get("view"));
    items.extend(surfaces(doc, &d.bodies(Upto::Bar)).filter_map(|b| {
        let built = crate::base::built_key(doc, b, d.built_as(b.changed_by));
        surface_item(doc, b, crate::published::version_of(b.id.0, built))
    }));
    Held {
        items,
        uses: uses_of(doc),
    }
}

/// Its interface as one of its configurations, from its document as that
/// configuration and what it built; `view`, the part's view as it is saved.
pub(crate) fn items_as(
    fresh: &Document<Feature>,
    built: &crate::configurations::BuiltAs,
    view: Option<&serde_json::Value>,
) -> Held {
    let mut items = items_of(
        fresh,
        |id| built.get(&id)?.result.as_ref().ok().map(|b| &**b),
        view,
    );
    items.extend(
        surfaces(fresh, &crate::part::fold(fresh, built, Upto::Bar)).filter_map(|b| {
            let of = built.get(&b.changed_by).map_or(0, |x| x.fingerprint);
            let built = crate::base::built_key(fresh, b, of);
            surface_item(fresh, b, crate::published::version_of(b.id.0, built))
        }),
    );
    Held {
        items,
        uses: uses_of(fresh),
    }
}

/// The copies `doc` has of other parts' items, in the timeline's order.
fn uses_of(doc: &Document<Feature>) -> Vec<InterfaceUse> {
    doc.order()
        .iter()
        .filter_map(|id| doc.get(*id))
        .filter_map(|o| {
            Some(InterfaceUse {
                object: ObjectName(o.name.clone()),
                from: origin_of(o)?,
            })
        })
        .collect()
}

/// An interface as a file keeps it, null where there is none, and read back;
/// one that does not read is none.
pub(crate) fn written(held: &Held) -> serde_json::Value {
    let whole = held.whole();
    match whole.is_empty() {
        true => serde_json::Value::Null,
        false => serde_json::to_value(whole).unwrap_or_default(),
    }
}

pub(crate) fn read_back(kept: &serde_json::Value) -> Held {
    match kept.is_null() {
        true => Held::default(),
        false => serde_json::from_value::<WholeInterface>(kept.clone())
            .unwrap_or_default()
            .into(),
    }
}

/// What the file at `path` keeps of configuration `id`'s interface.
pub(crate) fn of_file(path: &std::path::Path, id: u64) -> serde_json::Value {
    cad_files::read_configurations(path)
        .ok()
        .and_then(|(_, listed)| listed.into_iter().find(|c| c.id == id))
        .map(|c| c.interface)
        .unwrap_or_default()
}

/// The part document `doc`, refused for an assembly or an algorithmic part,
/// whose objects are not the user's to mark.
fn part_of(e: &mut Engine, doc: cad_core::ids::DocId) -> Result<&mut Doc, RpcError> {
    let d = e.doc_mut(doc)?;
    if d.assembly.is_some() || d.algo || d.template {
        return Err(refuse(words::ONLY_A_PART_HAS_AN_INTERFACE));
    }
    d.no_session()?;
    Ok(d)
}

/// `interface.offered`: what the part offers in each of its configurations.
pub fn offered_in_each(e: &mut Engine, p: OfferedParams) -> Answer {
    let d = e.doc(p.doc)?;
    let mut out = OfferedResult::default();
    // the last item it offers: nothing after it is wanted
    let last = d
        .model
        .doc
        .order()
        .iter()
        .rev()
        .find(|id| d.model.doc.get(**id).is_some_and(|o| offered(o)))
        .copied();
    // a surface is what everything after it leaves of it: all is wanted
    let surfaces = !crate::bodies::offered(&d.model.doc).is_empty();
    let upto = last.filter(|_| !surfaces);
    if (last.is_some() || surfaces) && d.assembly.is_none() {
        let all = d.model.configurations();
        // a part with one configuration lists none
        if all.list.is_empty() {
            out.configurations.push(OfferedAs {
                configuration: all.default,
                default: true,
                items: items(d).items.iter().map(|i| i.row.clone()).collect(),
            });
        }
        for c in &all.list {
            let held = match c.id == all.showing {
                true => items(d),
                false => held_as(d, c.id, upto),
            };
            out.configurations.push(OfferedAs {
                configuration: c.id,
                default: c.id == all.default,
                items: held.items.iter().map(|i| i.row.clone()).collect(),
            });
        }
    }
    plain(out)
}

/// The part's interface as configuration `want`, not the one showing: as it
/// was built, else built here through `last`, its last item; none: whole.
fn held_as(d: &Doc, want: cad_core::ids::ConfigurationId, last: Option<ObjectId>) -> Held {
    use crate::configurations::Stored;
    let Some(fresh) = d.model.configuration_fresh(Some(want)) else {
        return Held::default();
    };
    let fingerprint = fresh.fingerprint();
    match d
        .built
        .get(&want)
        .filter(|k| k.fingerprint == fingerprint)
        .map(|k| &k.stored)
    {
        Some(Stored::Here(built)) => return items_as(&fresh, built, d.data.get("view")),
        Some(Stored::File { path, .. }) => {
            let kept = read_back(&of_file(path, want.0));
            if !kept.items.is_empty() {
                return kept;
            }
        }
        _ => {}
    }
    let mut results = d.results.clone();
    let mut library = cad_features::Library::after(cad_occt::Cancel::default(), &results);
    library.imports = d.imports.clone();
    let never = || false;
    let mut go = || {
        cad_model::run(
            &fresh,
            &library,
            &mut results,
            &cad_model::Run {
                cancelled: &never,
                progress: None,
                force: false,
                published: None,
                upto: last,
                timings: None,
                watch: None,
            },
        )
    };
    match &d.pool {
        Some(pool) => pool.install(go),
        None => go(),
    };
    items_as(&fresh, &results.built, d.data.get("view"))
}

pub fn offer(e: &mut Engine, p: OfferParams) -> Answer {
    let d = part_of(e, p.doc)?;
    let mut ids = vec![];
    let mut bodies = vec![];
    let already = crate::bodies::offered(&d.model.doc);
    for name in &p.objects {
        let marked = |id: ObjectId| {
            d.model
                .doc
                .get(id)
                .is_some_and(|o| matches!(o.data, Feature::Sketch(_) | Feature::Datum(_)))
        };
        // a surface body goes by its lasting id, which is most often the name
        // of the feature that made it
        let id = match d.object_id(name) {
            Ok(id) if marked(id) => id,
            found => {
                let body = d
                    .bodies(Upto::Bar)
                    .iter()
                    .find(|b| crate::part::body_id_name(&d.model.doc, b.id) == *name)
                    .map(|b| (b.id, b.shape.topology.solids == 0));
                match body {
                    Some((id, true)) => {
                        if p.on {
                            not_a_copy(d, cad_features::maker_of(id))?;
                        }
                        if already.contains(&id) != p.on {
                            bodies.push(id);
                        }
                        continue;
                    }
                    Some((_, false)) => return Err(refuse(words::ONLY_THESE_CAN_BE_ADDED)),
                    None => found?,
                }
            }
        };
        let o = d.model.doc.get(id).expect("found above");
        if p.on {
            not_a_copy(d, id)?;
            match &o.data {
                // Free mode's Curves are the part's own store of curves, not
                // a sketch
                Feature::Sketch(_) if crate::free::curves_of(&d.model.doc) != Some(id) => {}
                Feature::Datum(_) => {}
                _ => return Err(refuse(words::ONLY_THESE_CAN_BE_ADDED)),
            }
        }
        if offered(o) != p.on {
            ids.push(id);
        }
    }
    if !ids.is_empty() || !bodies.is_empty() {
        let step = if p.on {
            "Add to Interface"
        } else {
            "Remove from Interface"
        };
        d.step(step, |m| {
            for id in &ids {
                m.set(*id, |o| {
                    if p.on {
                        o.attrs.insert(OFFERED.into(), true.into());
                    } else {
                        o.attrs.remove(OFFERED);
                    }
                })
                .map_err(|e| refuse(e.text()))?;
            }
            for id in &bodies {
                crate::bodies::change(m, *id, |r| r.interface = p.on);
            }
            Ok(())
        })?;
    }
    plain(crate::tree::tree(d))
}

/// `frame` of the source part, in the part it sits at `at` in.
fn placed(at: &Placement, frame: &[[f64; 3]; 4]) -> [[f64; 3]; 4] {
    let v = |a: [f64; 3]| at.vector(a.into()).to_array();
    [
        at.point(frame[0].into()).to_array(),
        v(frame[1]),
        v(frame[2]),
        v(frame[3]),
    ]
}

/// The copy of a surface as an Import of the part that keeps it, where the part
/// it is from sits, named `label`; `was`: the copy it takes the place of. Its
/// body goes by `name`, the copy's own, so a menu or a row of either is the
/// copy's.
fn surface_copy(
    d: &Doc,
    item: &InterfaceItem,
    at: &Placement,
    (name, label): (&str, &str),
    was: Option<&Import>,
) -> Result<Feature, RpcError> {
    let damaged = || refuse(words::THAT_ITEM_IS_DAMAGED);
    let n = surface_of(item).ok_or_else(damaged)?;
    let m = at.matrix().transpose().to_cols_array();
    let mut rows = [0.0; 12];
    rows.copy_from_slice(&m[..12]);
    let shape = cad_occt::solids::moved(&n.shape, rows).map_err(|_| damaged())?;
    let n = NamedShape::from_parts(shape, n.faces, n.edges, n.vertices, Default::default())
        .map_err(|_| damaged())?;
    let bytes = cad_features::base::encode(&n).map_err(|_| damaged())?;
    let size = bytes.len() as u64;
    let file = FileRef {
        hash: crate::import::keep_file(d, bytes),
        name: label.to_owned(),
        size,
    };
    Ok(Feature::Import(match was {
        Some(was) => Import {
            file,
            reads: was.reads + 1,
            ..was.clone()
        },
        None => Import {
            path: Default::default(),
            file,
            make: Default::default(),
            hidden: true,
            sew: false,
            bodies: vec![ImportBody {
                key: cad_features::import::SURFACE_KEY.into(),
                serial: 1,
                name: name.to_owned(),
                kind: cad_core::document::BodyKind::Surface,
                gone: false,
            }],
            skip: vec![],
            next: 2,
            skipped: vec![],
            lost: vec![],
            reads: 0,
            algo: None,
            fixed: None,
        },
    }))
}

/// The copy of `item` as a feature of the part, its curves' tags kept; none of
/// a surface, which the part keeps a file of ([`surface_copy`]).
fn feature_of(item: &InterfaceItem, at: &Placement) -> Option<Feature> {
    let f = placed(at, &item.frame);
    let datum = |method: Method| {
        Feature::Datum(Datum {
            method,
            refs: vec![],
            value: 0.0,
            fixed: Some(Frame {
                origin: f[0],
                x: f[1],
                y: f[2],
                z: f[3],
            }),
            axes: None,
        })
    };
    Some(match item.row.kind {
        InterfaceKind::Surface => return None,
        InterfaceKind::Plane => datum(Method::Plane(Default::default())),
        InterfaceKind::Axis => datum(Method::Axis(Default::default())),
        InterfaceKind::Point => datum(Method::Point(Default::default())),
        InterfaceKind::SpaceSketch => {
            let space = item.space_at(at).unwrap_or_default();
            let geometry = item
                .curves
                .iter()
                .zip(&space.geometry)
                .map(|(g, shape)| GeometryItem {
                    geometry: shape.top(),
                    ..g.clone()
                })
                .collect();
            Feature::Sketch(Sketch {
                state: SketchState {
                    geometry,
                    space: Some(space),
                    ..SketchState::default()
                },
                tags: item.tags.clone(),
                next_tag: item.tags.iter().max().map_or(1, |t| t + 1),
                ..crate::free::empty_curves()
            })
        }
        InterfaceKind::Sketch => Feature::Sketch(Sketch {
            state: SketchState {
                geometry: item.curves.clone(),
                ..SketchState::default()
            },
            tags: item.tags.clone(),
            next_tag: item.tags.iter().max().map_or(1, |t| t + 1),
            ..Sketch::new(Plane::of(f), serde_json::Value::Null)
        }),
    })
}

/// What a copy is called: the item, and the part it is from.
fn label_of(item: &str, part: &str) -> String {
    format!("{item} ({part})")
}

/// Refuses a part that takes no copies: an assembly, an algorithmic part, one
/// in Free mode.
fn takes_copies(d: &Doc) -> Result<(), RpcError> {
    if d.assembly.is_some() || d.algo || d.template {
        return Err(refuse(words::ONLY_A_PART_HAS_AN_INTERFACE));
    }
    if crate::free::mode_of(&d.model.doc) != cad_core::document::PartMode::Features {
        return Err(refuse(words::NOT_IN_FREE_MODE));
    }
    Ok(())
}

/// Whether an item's curves are all there, each with its tag and, of a 3D
/// sketch, where it is.
fn whole(item: &InterfaceItem) -> bool {
    let n = item.curves.len();
    let space = match item.row.kind {
        InterfaceKind::SpaceSketch => item.space.as_ref().is_some_and(|s| s.geometry.len() == n),
        InterfaceKind::Surface => item.surface.is_some(),
        _ => true,
    };
    item.tags.len() == n && space
}

/// Each sketch among `items` as the part would have it, by the name the app
/// gave it: an open sketch's underlay before there is a copy.
pub(crate) fn sketches(items: &[UseItem]) -> Vec<(ObjectName, Sketch)> {
    items
        .iter()
        .filter(|u| whole(&u.item))
        .filter_map(|u| {
            let at = u.placement.unwrap_or_default();
            match feature_of(&u.item, &at) {
                Some(Feature::Sketch(s)) => Some((u.name.clone(), s)),
                _ => None,
            }
        })
        .collect()
}

/// Refuses `items` in part `doc` where one is of a part that has a copy of this
/// one's, directly or through others: each would build on the other. `parts`:
/// what the app knows other parts have copies of, before what this engine has
/// open, before what the parts' files list; a part none of them has is one with
/// no copies.
fn no_loop(
    e: &Engine,
    doc: cad_core::ids::DocId,
    items: &[UseItem],
    parts: &[PartSources],
) -> Result<(), RpcError> {
    let d = e.doc(doc)?;
    let identity = |d: &Doc| InterfaceSource {
        uid: Some(d.uid.clone()),
        path: d.path.clone(),
        ..InterfaceSource::default()
    };
    let part = identity(d);
    let from = |s: &InterfaceSource| -> Vec<InterfaceSource> {
        if let Some(p) = parts.iter().find(|p| p.part.same_part(s)) {
            return p.from.clone();
        }
        let uses = match e.docs.values().find(|d| identity(d).same_part(s)) {
            Some(d) => uses_of(&d.model.doc),
            None => {
                let kept = s.path.as_deref().map(cad_files::read_interface);
                kept.and_then(Result::ok)
                    .map(|kept| read_back(&kept).uses)
                    .unwrap_or_default()
            }
        };
        PartSources::new(s.clone(), &uses).from
    };
    let mut asked: Vec<&InterfaceSource> = vec![];
    for i in items {
        if asked.iter().any(|s| s.same_part(&i.source)) {
            continue;
        }
        asked.push(&i.source);
        if let Some(way) = way_back(&part, &i.source, from) {
            return Err(refuse(match i.object {
                Some(_) => update_refused(&way),
                None => use_refused(&way),
            }));
        }
    }
    Ok(())
}

/// Runs `f` with all it changes in part `doc` one undo step called `name`, or
/// none of it kept where it fails; within the step the app has open, part of
/// that. The part is built as it is left.
fn together<T>(
    e: &mut Engine,
    doc: cad_core::ids::DocId,
    name: &str,
    f: impl FnOnce(&mut Engine) -> Result<T, RpcError>,
) -> Result<T, RpcError> {
    let cancel = e.cancel.clone();
    let d = e.doc_mut(doc)?;
    let joined = d.app_open.then(|| d.model.savepoint());
    if joined.is_none() {
        d.model
            .begin(name)
            .map_err(|_| refuse(crate::doc::FINISH_FIRST))?;
        d.app_open = true;
    }
    let did = f(e);
    let d = e.doc_mut(doc)?;
    match joined {
        Some(at) if did.is_err() => d.model.rollback(at),
        Some(_) => {}
        None => {
            d.app_open = false;
            let ended = match did.is_ok() {
                true => {
                    let kept = d.model.history.open.as_ref().is_some_and(|s| !s.is_empty());
                    d.modified |= kept;
                    d.model.commit()
                }
                false => d.model.abort(),
            };
            ended.map_err(|e| refuse(e.text()))?;
        }
    }
    d.rebuild(&cancel);
    did
}

/// Puts one item in the part, in its copy or a new one, building nothing.
fn put(d: &mut Doc, p: &UseItem) -> Result<ObjectId, RpcError> {
    if p.source.uid.as_deref() == Some(d.uid.as_str()) {
        return Err(refuse(words::ALREADY_THIS_PARTS_OWN));
    }
    // a tag a curve, each once: what the copy's curves are known by
    let once: BTreeSet<u64> = p.item.tags.iter().copied().collect();
    if once.len() != p.item.curves.len() || !whole(&p.item) {
        return Err(refuse(words::THAT_ITEM_IS_DAMAGED));
    }
    let had = match &p.object {
        Some(name) => {
            let id = d.object_id(name)?;
            let from = d
                .model
                .doc
                .get(id)
                .and_then(|o| origin_of(o))
                .filter(|from| from.item.kind == p.item.row.kind)
                .ok_or_else(|| refuse(words::THAT_IS_NOT_FROM_ANOTHER_PART))?;
            Some((id, from))
        }
        None => None,
    };
    let label = label_of(&p.item.row.label, &p.source.label);
    let placement = p
        .placement
        .or(had.as_ref().map(|(_, from)| from.placement))
        .unwrap_or_default();
    let origin = InterfaceOrigin {
        source: p.source.clone(),
        item: p.item.row.clone(),
        placement,
    };
    let note = serde_json::to_value(&origin).unwrap_or_default();
    let name = match &had {
        Some((id, _)) => d.name_of(*id).0,
        None => crate::base::free_name(&d.model.doc, &p.item.row.label),
    };
    let feature = match feature_of(&p.item, &placement) {
        Some(f) => f,
        None => {
            let was = had
                .as_ref()
                .and_then(|(id, _)| crate::import::import_of(d, *id));
            surface_copy(d, &p.item, &placement, (&name, &label), was)?
        }
    };
    // a surface's body, called what the copy is
    let body = |id: ObjectId| {
        matches!(p.item.row.kind, InterfaceKind::Surface).then(|| import_body(id.0, 1))
    };
    match had {
        Some((id, from)) => {
            // a name the user gave the copy stays
            let was = label_of(&from.item.label, &from.source.label);
            let before = d.model.doc.get(id).map(|o| o.data.clone());
            d.step(&format!("Update {label}"), |m| {
                m.set(id, |o| {
                    if o.label == was {
                        o.label = label.clone();
                    }
                    o.data = feature.clone();
                    o.attrs.insert(ORIGIN.into(), note.clone());
                })
                .map_err(|e| refuse(e.text()))?;
                if let Some(body) = body(id) {
                    crate::bodies::change(m, body, |r| {
                        if r.label.as_ref() == Some(&was) {
                            r.label = Some(label.clone());
                        }
                    });
                }
                // the regions features hold, where its curves took them
                match (&before, &feature) {
                    (Some(Feature::Sketch(a)), Feature::Sketch(b)) => {
                        crate::features::regions_follow(m, id, a, b)
                    }
                    _ => Ok(()),
                }
            })?;
            Ok(id)
        }
        None => {
            // before the part's own features, after the Base and the copies
            // it has: a copy uses nothing of the part, so everything may use it
            let at = d
                .model
                .doc
                .order()
                .iter()
                .take_while(|id| {
                    d.model.doc.get(**id).is_some_and(|o| {
                        matches!(o.data, Feature::Base(_)) || o.attrs.contains_key(ORIGIN)
                    })
                })
                .count();
            d.step(&format!("Use {label}"), |m| {
                let above = m.doc.rollback_index() <= at;
                let id = m.add(&name, &label, feature, Some(at));
                m.set(id, |o| {
                    o.attrs.insert(ORIGIN.into(), note);
                })
                .map_err(|e| refuse(e.text()))?;
                if let Some(body) = body(id) {
                    // what the part is modelled to, no piece of it: an assembly
                    // of the part shows the other part's own there
                    m.set_body_role(&[body], cad_core::properties::BodyRole::Helper);
                    crate::bodies::change(m, body, |r| r.label = Some(label.clone()));
                    crate::part::rechain(m);
                }
                // the bar above it: under the copy, so it is built
                if above {
                    m.set_tip(Some(id));
                }
                Ok(id)
            })
        }
    }
}

pub fn use_item(e: &mut Engine, p: UseParams) -> Answer {
    takes_copies(e.doc(p.doc)?)?;
    no_loop(e, p.doc, &p.items, &p.parts)?;
    let Some(first) = p.items.first() else {
        return plain(UseResult { objects: vec![] });
    };
    let label = label_of(&first.item.row.label, &first.source.label);
    let name = match first.object {
        Some(_) => format!("Update {label}"),
        None => format!("Use {label}"),
    };
    let objects = together(e, p.doc, &name, |e| {
        let d = e.doc_mut(p.doc)?;
        p.items
            .iter()
            .map(|i| put(d, i).map(|id| d.name_of(id)))
            .collect::<Result<Vec<_>, _>>()
    })?;
    plain(UseResult { objects })
}

/// A copy the part has of just this, where it is: a step sent before the app
/// heard of the copy the last one made takes that copy.
fn copy_there(d: &Doc, u: &UseItem) -> Option<ObjectId> {
    let at = u.placement.unwrap_or_default();
    d.model.doc.order().iter().copied().find(|id| {
        d.model
            .doc
            .get(*id)
            .and_then(|o| origin_of(o))
            .is_some_and(|o| {
                o.item.id == u.item.row.id
                    && o.item.key == u.item.row.key
                    && o.source.same(&u.source)
                    && o.placement.near(&at, 1e-9)
            })
    })
}

/// `op` with the items it names as the copies made of them.
fn named(mut op: SketchOp, copies: &[(ObjectName, ObjectName)]) -> SketchOp {
    if let SketchOp::AddExternal { object, .. }
    | SketchOp::Project { object, .. }
    | SketchOp::Intersect { object, .. }
    | SketchOp::Pierce { object, .. } = &mut op
        && let Some((_, copy)) = copies.iter().find(|(n, _)| n == object)
    {
        *object = copy.clone();
    }
    op
}

/// The copy `name` goes, kept for [`put_back`]; one something uses stays.
fn take_out(d: &mut Doc, name: &ObjectName) -> Result<(), RpcError> {
    let Ok(id) = d.object_id(name) else {
        return Ok(());
    };
    let Some(copy) = d
        .model
        .doc
        .get(id)
        .filter(|o| origin_of(o).is_some())
        .map(|o| (**o).clone())
    else {
        return Ok(());
    };
    if !d.model.doc.users(id).is_empty() {
        return Ok(());
    }
    let order = d.model.doc.order();
    let at = order.iter().position(|o| *o == id).unwrap_or(order.len());
    d.step("Undo", |m| m.remove(id).map_err(|e| refuse(e.text())))?;
    d.copies_out.push((copy, at));
    Ok(())
}

/// The copy `name` [`take_out`] took, back where it was; none where it took
/// none of that name.
fn put_back(d: &mut Doc, name: &ObjectName) -> Result<Option<ObjectId>, RpcError> {
    let Some(i) = d
        .copies_out
        .iter()
        .position(|(o, _)| o.name == name.as_str())
    else {
        return Ok(None);
    };
    let (copy, at) = d.copies_out[i].clone();
    let id = d.step("Redo", |m| {
        let above = m.doc.rollback_index() <= at;
        let id = m
            .restore_object(copy, Some(at))
            .map_err(|e| refuse(e.text()))?;
        // the bar above it: under the copy, so it is built
        if above {
            m.set_tip(Some(id));
        }
        Ok(id)
    })?;
    d.copies_out.remove(i);
    Ok(Some(id))
}

pub fn apply(e: &mut Engine, p: ApplyParams) -> Answer {
    let cancel = e.cancel.clone();
    let doc = p.step.doc;
    takes_copies(e.doc(doc)?)?;
    no_loop(e, doc, &p.items, &p.parts)?;
    let name = p.step.name.clone();
    let done = together(e, doc, name.as_str(), |e| {
        let d = e.doc_mut(doc)?;
        let mut copies = vec![];
        for name in &p.back {
            if let Some(id) = put_back(d, name)? {
                d.rebuild_upto(&cancel, id);
            }
        }
        for u in &p.items {
            let id = match copy_there(d, u) {
                Some(id) => id,
                None => {
                    let id = put(d, u)?;
                    d.rebuild_upto(&cancel, id);
                    id
                }
            };
            copies.push((u.name.clone(), d.name_of(id)));
        }
        let mut step = p.step;
        step.ops = step.ops.into_iter().map(|o| named(o, &copies)).collect();
        let step = serde_json::from_value(crate::sketches::apply(e, step)?.0)
            .map_err(|_| refuse(words::THAT_ITEM_IS_DAMAGED))?;
        let d = e.doc_mut(doc)?;
        for name in &p.out {
            take_out(d, name)?;
        }
        Ok(ApplyResult {
            objects: copies.into_iter().map(|(_, c)| c).chain(p.back).collect(),
            step,
        })
    })?;
    plain(done)
}

pub fn break_link(e: &mut Engine, p: BreakParams) -> Answer {
    let d = part_of(e, p.doc)?;
    let mut ids = vec![];
    for name in &p.objects {
        let id = d.object_id(name)?;
        if d.model.doc.get(id).and_then(|o| origin_of(o)).is_none() {
            return Err(refuse(words::THAT_IS_NOT_FROM_ANOTHER_PART));
        }
        ids.push(id);
    }
    d.step("Break Link", |m| {
        for id in ids {
            m.set(id, |o| {
                o.attrs.remove(ORIGIN);
            })
            .map_err(|e| refuse(e.text()))?;
        }
        Ok(())
    })?;
    plain(crate::tree::tree(d))
}

pub fn read(e: &mut Engine, p: ReadParams) -> Answer {
    let d = e.doc(p.doc)?;
    let want: BTreeSet<&str> = p.keys.iter().map(String::as_str).collect();
    plain(ReadResult {
        items: crate::assembly::interfaces(d)
            .into_iter()
            .filter(|i| want.contains(i.row.key.as_str()))
            .map(|i| InterfaceItem {
                drawn: drawn(&i),
                ..(*i).clone()
            })
            .collect(),
    })
}
