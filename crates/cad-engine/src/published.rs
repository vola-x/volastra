//! A part's published result: its bodies at the bar, each with its element
//! ids and a version, as what uses the part takes it. An assembly's engine
//! never hosts the parts it uses: it holds their results, read from a
//! part's `.vola` without rebuilding it (`results/`), or sent live by the
//! part's own engine through the app (`part.result`, only the bodies whose
//! version the asker lacks).
//!
//! The numbering of a result is the part's own: its bodies in order, `Face6`
//! counting through them, as `PartBodies::locate` counts.
//!
//! An assembly publishes itself the same way (`assembly::publish`): its
//! components' bodies, each moved to where it sits and with the same element
//! ids. To what uses it, a rigid sub-assembly is a part of many bodies, so
//! its meshes, its picks, what mates find again in it and what goes over
//! between engines need nothing of their own.

use crate::doc::Doc;
use crate::part::Upto;
use crate::{Answer, Engine, fail};
use cad_core::assembly::{InnerComponent, PartConfiguration};
use cad_core::document::ConfigurationStatus;
use cad_core::ids::{ConfigurationId, ElementKind, ObjectName};
use cad_core::properties::BodyRole;
use cad_features::Body;
use cad_files::BodyResult;
use cad_model::ObjectId;
use cad_occt::Shape;
use cad_protocol::envelope::{AttachmentMeta, DType, ErrorCode, RpcError};
use cad_protocol::methods::drawing as pd;
use cad_protocol::methods::part as pp;
use cad_topo::{Kind, NamedShape};
use cad_words::engine::published as words;
use rayon::prelude::*;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// One body of a published result.
#[derive(Clone)]
pub struct PublishedBody {
    pub id: u64,
    /// What the part calls it (`Body::id`).
    pub name: ObjectName,
    /// As the part's tree names it.
    pub label: String,
    /// This state of it: the same version is the same shape.
    pub version: String,
    pub kind: String,
    pub shape: NamedShape,
    /// A sheet metal body's flat as a drawing draws it, when what it came
    /// from had one (a drawing's ask, a file's `results/<body>.flat`).
    pub flat: Option<Arc<cad_protocol::methods::drawing::PublishedFlat>>,
    /// The material and finish the user gave it, by name: what an assembly
    /// shows it in. None from another engine (the app has
    /// the part open, and knows them).
    pub material: Option<String>,
    pub finish: Option<String>,
    /// The body it was made from (`Body::from`), as the part names it: an
    /// assembly shows what the part's display state sets of that one on this
    /// one too.
    pub from: Option<ObjectName>,
    /// A piece of the part, or its own part: Split Part
    /// offers the latter. A modelling helper is never published.
    pub role: BodyRole,
    /// An assembly's: what it is drawn from.
    pub mesh_of: Option<pp::MeshOf>,
}

/// A part's result as a user of it holds it.
#[derive(Clone, Default)]
pub struct Published {
    pub label: String,
    pub path: Option<PathBuf>,
    pub uid: Option<String>,
    /// The save it was read from; none when it came live from the part's
    /// own engine or document.
    pub stamp: Option<String>,
    pub bodies: Vec<PublishedBody>,
    /// An assembly's: what is in it, in the order of `bodies`.
    pub inner: Option<Vec<InnerComponent>>,
    /// A part's bodies hidden as its file or open document has it, by name:
    /// what a component of it starts with. A part sent live has none: the app
    /// knows those and says them as it goes in (`assembly.insert`'s `hidden`).
    pub hidden: Vec<ObjectName>,
    /// Its `display_states` and `materials` sections as its file or open
    /// document has them, unread: what an assembly shows of it
    /// (`LinkedPart`); its own materials and finishes beside
    /// the latter ([`looks_of`]).
    pub display_states: Option<serde_json::Value>,
    /// An assembly's `exploded_views` section, unread.
    pub exploded: Option<serde_json::Value>,
    pub materials: Option<serde_json::Value>,
    /// An assembly's: what it shows of each part its components use, as its
    /// own tree says them (`Assembly::parts`), so an assembly using it shows
    /// what is inside it as it does.
    pub linked: std::collections::BTreeMap<String, cad_core::assembly::LinkedPart>,
    /// Which of its configurations it was asked for as:
    /// what its user's link names; none: its default.
    pub configuration: Option<ConfigurationId>,
    /// Its configurations, in its order; empty: it has one.
    pub configurations: Vec<PartConfiguration>,
    /// The one of them this is: `configuration` where it has it, else its
    /// default.
    pub used: Option<ConfigurationId>,
    /// A configuration that was not showing and not kept, built apart for
    /// this user: the fingerprint of the document as it, so the next look
    /// builds it again only when that changed.
    pub built_from: Option<u128>,
    /// What its properties come to as `used`, by key,
    /// empty where it has none: an assembly's BOM and drawings read them.
    pub properties: std::collections::BTreeMap<String, String>,
    /// Its bodies' numbers as `used`, by body name.
    pub numbers: cad_files::BodyNumbers,
    /// [`cad_core::assembly::LinkedPart::body_checks`].
    pub body_checks: Option<cad_core::properties::BodyChecks>,
    /// An algorithmic part's: the set of arguments this is.
    pub algo: Option<PublishedSet>,
    /// What its bodies are where they are not pieces of it, by lasting id, in every configuration: [`settle`] applies them.
    pub roles: std::collections::BTreeMap<u64, BodyRole>,
    /// The sketches and planes it offers to other parts as `used`, and what it
    /// uses of theirs; an assembly's, those of every part in it, at any
    /// depth, for whatever asks for one by its key.
    pub interface: crate::interface::Held,
    /// What its Hole features made as `used`, for a drawing's callouts; none:
    /// read from a file from before they were kept.
    pub holes: Option<Vec<pd::PublishedHole>>,
    /// An assembly's: [`cad_core::assembly::LinkedPart::moves`].
    pub moves: bool,
    /// An assembly's, where something moves or a use of it is flexible: what
    /// moves in it and what holds that.
    pub joints: Option<Arc<cad_core::assembly::Joints>>,
    /// A flexible use's own result: what it was made of.
    pub flexed: Option<crate::assembly::flexible::Flexed>,
}

/// What the document's bodies are where they are not pieces of it: every body the part says anything of.
pub(crate) fn doc_roles(
    doc: &cad_model::Document<cad_features::Feature>,
) -> std::collections::BTreeMap<u64, BodyRole> {
    let vars = doc.variables();
    let mut ids: Vec<cad_model::ObjectId> = vars.bodies.roles.keys().copied().collect();
    ids.extend(vars.bodies.own.keys().copied());
    for c in &vars.configurations.list {
        ids.extend(c.bodies.keys().copied());
    }
    ids.into_iter()
        .map(|id| (id.0, vars.body_role(id)))
        .filter(|(_, r)| *r != BodyRole::Part)
        .collect()
}

/// The roles as a file keeps them ([`cad_files::CadFile::roles`]).
pub(crate) fn roles_written(
    roles: &std::collections::BTreeMap<u64, BodyRole>,
) -> std::collections::BTreeMap<u64, String> {
    roles
        .iter()
        .filter_map(|(id, r)| {
            let t = serde_json::to_value(r).ok()?;
            Some((*id, t.as_str()?.to_owned()))
        })
        .collect()
}

/// The roles a file keeps; one it does not know is a piece.
fn roles_read(
    roles: &std::collections::BTreeMap<u64, String>,
) -> std::collections::BTreeMap<u64, BodyRole> {
    roles
        .iter()
        .filter_map(|(id, t)| Some((*id, serde_json::from_value(t.as_str().into()).ok()?)))
        .collect()
}

/// Each body's role as `p.roles` says, a helper left
/// out, so its mesh, its list and every count of them agree; its own part
/// only where it is a solid of a part of several.
pub(crate) fn settle(mut p: Published) -> Published {
    if p.inner.is_some() {
        return p;
    }
    let solids = p.bodies.iter().filter(|b| b.kind != "surface").count();
    for b in &mut p.bodies {
        b.role = match p.roles.get(&b.id).copied().unwrap_or_default() {
            BodyRole::Own if b.kind == "surface" || solids < 2 => BodyRole::Part,
            r => r,
        };
    }
    p.bodies.retain(|b| b.role != BodyRole::Helper);
    p
}

/// An algorithmic part's set as its user holds it.
#[derive(Clone, Debug, Default)]
pub struct PublishedSet {
    /// The script it was built from, by its stamp: the same script and set
    /// is the same result, never built again. Empty: sent live.
    pub stamp: String,
    /// The values a use names to get it: those not at their default, each
    /// regular ([`cad_core::algo::use_values`]), so it keys as the
    /// use's link does.
    pub asked: std::collections::BTreeMap<String, serde_json::Value>,
    pub set: cad_core::algo::SetUse,
}

impl PublishedSet {
    /// Of what a set came to, built from the script `stamp`.
    pub fn of_built(stamp: String, built: &cad_core::algo::SetBuilt) -> PublishedSet {
        PublishedSet {
            stamp,
            asked: cad_core::algo::use_values(&built.declared, &built.values).unwrap_or_default(),
            set: cad_core::algo::SetUse {
                declared: built.declared.clone(),
                values: built.values.clone(),
                base_number: built.base_number.clone(),
                part_number: built.part_number.clone(),
                description: built.description.clone(),
                failed: None,
            },
        }
    }
}

impl Published {
    /// Whether it is the set of arguments `asked` names (none: a part that
    /// has none, or an algorithmic part's defaults).
    pub fn asks(&self, asked: &std::collections::BTreeMap<String, serde_json::Value>) -> bool {
        match &self.algo {
            Some(a) => &a.asked == asked,
            None => asked.is_empty(),
        }
    }

    /// An algorithmic part's set kept as its result: what it is said to be,
    /// its part number and description its properties, so a BOM's line and a
    /// drawing read them as a part's.
    pub fn with_set(mut self, set: PublishedSet) -> Published {
        for (key, value) in [
            ("part_number", &set.set.part_number),
            ("description", &set.set.description),
        ] {
            if let Some(v) = value {
                self.properties.insert(key.into(), v.clone());
            }
        }
        self.algo = Some(set);
        self
    }

    /// Which body element `index` of `kind` of the whole part is on, and
    /// its index on that body.
    pub fn locate(&self, kind: Kind, index: u32) -> Option<(&PublishedBody, u32)> {
        let mut at = index;
        for b in &self.bodies {
            let n = b.shape.elements(kind).len() as u32;
            if at >= 1 && at <= n {
                return Some((b, at));
            }
            at = at.checked_sub(n)?;
        }
        None
    }

    /// [`Self::locate`]'s body, by its place among them all.
    pub fn body_at(&self, kind: Kind, index: u32) -> Option<usize> {
        let (found, _) = self.locate(kind, index)?;
        self.bodies.iter().position(|b| std::ptr::eq(b, found))
    }

    /// Where element `local` of `kind` of `body` is in the whole part.
    pub fn index_in_all(&self, body: u64, kind: Kind, local: u32) -> Option<u32> {
        let mut before = 0;
        for b in &self.bodies {
            if b.id == body {
                return Some(before + local);
            }
            before += b.shape.elements(kind).len() as u32;
        }
        None
    }

    pub fn versions(&self) -> Vec<String> {
        self.bodies.iter().map(|b| b.version.clone()).collect()
    }

    /// Whether what it says of itself differs from `other`, bodies the same: a
    /// save, a name in it. Nothing to mesh or solve again.
    pub fn reads_differently(&self, other: &Published) -> bool {
        let set = |p: &Published| p.algo.as_ref().map(|a| (a.asked.clone(), a.set.clone()));
        self.stamp != other.stamp
            || set(self) != set(other)
            || self.inner != other.inner
            || self.configurations != other.configurations
            || self.interface != other.interface
            || self.moves != other.moves
            || self.joints != other.joints
            || self
                .bodies
                .iter()
                .zip(&other.bodies)
                .any(|(a, b)| a.label != b.label)
    }
}

/// A protocol element's kind as naming's.
pub fn kind_of(kind: ElementKind) -> Kind {
    match kind {
        ElementKind::Face => Kind::Face,
        ElementKind::Edge => Kind::Edge,
        ElementKind::Vertex => Kind::Vertex,
    }
}

/// The name a part goes by: the one its file gives itself (the PDM's
/// `item.vola`), else its file's, else its own. An algorithmic part's file is
/// its script alone, with no name in it, and in Imbrex's cache every file is
/// called `item`: it goes by its document's name, which the app sets to its
/// item's title.
pub(crate) fn part_label(d: &Doc) -> String {
    if d.algo {
        return d.label.clone();
    }
    crate::files::own_name(&d.data)
        .or_else(|| {
            d.path
                .as_deref()
                // one an assembly keeps in its file: named for nobody to read
                .filter(|p| !cad_core::assembly::kept_inside(p))
                .and_then(Path::file_stem)
                .map(|s| s.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| d.label.clone())
}

/// A body's version: its lasting id and the build its state came from.
pub(crate) fn version_of(body: u64, built: u128) -> String {
    format!("{body:x}-{built:x}")
}

/// The versions a document's bodies were last published under, by which shape
/// each was ([`NamedShape::mark`]). An edit builds every feature after it
/// again, or takes it as built from other inputs, and most of the bodies are
/// the very shapes they were: each keeps the version it had, so what uses the
/// part is sent, and meshes, only the bodies the edit changed.
///
/// Only what is sent goes by it. A file keeps the version its build gives, the
/// one an open of it gives again.
#[derive(Default)]
pub(crate) struct Versions(Mutex<HashMap<ObjectId, VecDeque<(u128, String)>>>);

impl Versions {
    /// How many shapes of a body are remembered: enough for an undo or two, and
    /// a feature moved up and down the rollback bar.
    const EACH: usize = 8;

    /// The version `b` was published under as the shape it is, else `new`,
    /// which it is remembered by.
    fn of(&self, b: &Body, new: String) -> String {
        let mark = b.shape.mark();
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let known = all.entry(b.id).or_default();
        if let Some((_, version)) = known.iter().find(|(m, _)| *m == mark) {
            return version.clone();
        }
        if known.len() == Self::EACH {
            known.pop_front();
        }
        known.push_back((mark, new.clone()));
        new
    }
}

/// What a user of a part reads of its looks (`LinkedPart::materials`): its
/// `materials` section, the entries its bodies use as it sees them, with its
/// own entries (`own_looks`) beside them. The section has only those the
/// configuration showing at the save uses, so a material of the part's own
/// that another configuration gives its bodies was found nowhere, and an
/// assembly drew them in none. Unread where neither reads.
pub(crate) fn looks_of(
    materials: Option<&serde_json::Value>,
    own: Option<&serde_json::Value>,
) -> Option<serde_json::Value> {
    use cad_core::materials::Library;
    let read = |v: Option<&serde_json::Value>| {
        v.and_then(|v| serde_json::from_value::<Library>(v.clone()).ok())
    };
    let Some(own) = read(own).filter(|o| !o.is_empty()) else {
        return materials.cloned();
    };
    // an entry in both is the part's own already: the section has it as the
    // part sees it
    let joined = read(materials).unwrap_or_default().with_own(&own);
    serde_json::to_value(joined)
        .ok()
        .or_else(|| materials.cloned())
}

/// The bodies a part's `view` section saved as hidden (the app's `PartView`,
/// its `body:` keys beside its sketches' and planes').
fn hidden_in_view(view: Option<&serde_json::Value>) -> Vec<ObjectName> {
    view.and_then(|v| v.get("hidden"))
        .and_then(serde_json::Value::as_array)
        .map(|keys| {
            keys.iter()
                .filter_map(|k| k.as_str()?.strip_prefix("body:"))
                .map(|n| ObjectName(n.to_owned()))
                .collect()
        })
        .unwrap_or_default()
}

/// The result of a part or an assembly open in this engine, as it is now.
pub fn of_doc(d: &Doc) -> Published {
    if d.assembly.is_some() {
        return crate::assembly::publish(d, None);
    }
    let bodies = d.bodies(Upto::Bar);
    let namer = crate::bodies::Namer::new(d);
    settle(Published {
        roles: doc_roles(&d.model.doc),
        label: part_label(d),
        path: d.path.clone(),
        uid: Some(d.uid.clone()),
        stamp: None,
        bodies: bodies
            .iter()
            .map(|b| {
                (
                    b,
                    crate::bodies::looks(&d.model.doc, &d.results.built, b.id),
                )
            })
            .map(|(b, looks)| PublishedBody {
                role: Default::default(),
                mesh_of: None,
                id: b.id.0,
                name: crate::part::body_id_name(&d.model.doc, b.id),
                label: namer.label(b),
                version: d.versions.of(
                    b,
                    version_of(
                        b.id.0,
                        crate::base::built_key(&d.model.doc, b, d.built_as(b.changed_by)),
                    ),
                ),
                kind: if b.shape.topology.solids > 0 {
                    "solid".into()
                } else {
                    "surface".into()
                },
                shape: b.shape.clone(),
                flat: None,
                // its own, or a copy's original's
                material: looks.0,
                finish: looks.1,
                from: crate::bodies::from_name(&d.model.doc, &d.results.built, b),
            })
            .collect(),
        inner: None,
        hidden: starts_hidden(d.data.get("view"), d.data.get("display_states")),
        display_states: d.data.get("display_states").cloned(),
        exploded: None,
        materials: looks_of(d.data.get("materials"), d.data.get("own_looks")),
        linked: Default::default(),
        configuration: None,
        configurations: configurations_of(d),
        used: showing_of(d),
        built_from: None,
        properties: d.model.doc.variables().property_values(None),
        numbers: crate::body_numbers::numbers_as(d, None),
        body_checks: d
            .assembly
            .is_none()
            .then(|| crate::body_numbers::checks(d).unwrap_or_default()),
        algo: None,
        interface: crate::interface::items(d),
        holes: Some(crate::hole_callouts::holes_as(
            &d.model.doc,
            &d.results.built,
        )),
        moves: false,
        joints: None,
        flexed: None,
    })
}

/// A document's configurations as what uses it lists them.
pub(crate) fn configurations_of(d: &Doc) -> Vec<PartConfiguration> {
    let all = d.model.configurations();
    // how each stands: a part's as it was last built, an assembly's as the
    // parts it uses stand
    let of_assembly = d.assembly.is_some().then(|| crate::assembly::statuses(d));
    let vars = d.model.doc.variables();
    all.list
        .iter()
        .enumerate()
        .map(|(at, c)| PartConfiguration {
            id: c.id,
            name: c.name.clone(),
            default: c.id == all.default,
            status: match &of_assembly {
                Some(statuses) => statuses.get(&c.id).copied(),
                None => (all.many() && at < crate::configurations::STATUSES)
                    .then(|| crate::configurations::status(d, c.id)),
            },
            part_number: (at < crate::configurations::STATUSES).then(|| {
                vars.property_values(all.many().then_some(c.id))
                    .remove("part_number")
                    .map(|n| n.trim().to_owned())
                    .unwrap_or_default()
            }),
            numbers: if d.assembly.is_none() && at < crate::configurations::STATUSES {
                crate::body_numbers::numbers_as(d, all.many().then_some(c.id))
            } else {
                Default::default()
            },
            display_only: c.display_only,
        })
        .collect()
}

pub(crate) fn showing_of(d: &Doc) -> Option<ConfigurationId> {
    let all = d.model.configurations();
    all.many().then_some(all.showing)
}

/// Which of `list` a link naming `asked` uses: that one where the part has
/// it, else its default.
pub(crate) fn used_of(
    list: &[PartConfiguration],
    asked: Option<ConfigurationId>,
) -> Option<ConfigurationId> {
    asked
        .filter(|id| list.iter().any(|c| c.id == *id))
        .or_else(|| list.iter().find(|c| c.default).map(|c| c.id))
}

/// A body of `fresh`, the document as one of its configurations, built as
/// `built` has it.
fn body_as(
    d: &Doc,
    fresh: &cad_model::Document<cad_features::Feature>,
    built: &crate::configurations::BuiltAs,
    b: &cad_features::Body,
    materials: &std::collections::BTreeMap<cad_model::ObjectId, Option<String>>,
    flats: bool,
) -> PublishedBody {
    let fingerprint = crate::base::built_key(
        fresh,
        b,
        built.get(&b.changed_by).map_or(0, |x| x.fingerprint),
    );
    // a sheet body's flat there, worked out once for this state of it
    let flat = flats
        .then(|| d.flats_as.of(fresh, b, &version_of(b.id.0, fingerprint)))
        .flatten();
    PublishedBody {
        role: Default::default(),
        mesh_of: None,
        id: b.id.0,
        name: crate::part::body_id_name(fresh, b.id),
        label: crate::bodies::plain_label(fresh, b),
        version: version_of(b.id.0, fingerprint ^ (u128::from(d.rebuilds) << 64)),
        kind: if b.shape.topology.solids > 0 {
            "solid".into()
        } else {
            "surface".into()
        },
        shape: b.shape.clone(),
        flat,
        material: crate::bodies::material_as(fresh, built, b.id, materials),
        finish: crate::bodies::looks(fresh, built, b.id).1,
        from: crate::bodies::from_name(fresh, built, b),
    }
}

/// The result of a part open in this engine as the configuration a link
/// names (`asked`; none: its default), as it is now. The
/// one showing is the document. Another comes from where it is kept: its
/// results here, or its bodies in the file, read now. One that is out of
/// date is used, so it is built: apart, in a copy of the results, sharing
/// every result it has in common with what is built, and what `held` was
/// built from says whether to build it again. Nothing of the document
/// changes. An assembly is as it shows.
pub fn of_doc_as(
    d: &Doc,
    asked: Option<ConfigurationId>,
    held: Option<&Published>,
    flats: bool,
) -> Published {
    // what its bodies are, a helper left out
    settle(of_doc_as_built(d, asked, held, flats))
}

/// [`of_doc_as`], every body kept.
fn of_doc_as_built(
    d: &Doc,
    asked: Option<ConfigurationId>,
    held: Option<&Published>,
    flats: bool,
) -> Published {
    let mut p = of_doc(d);
    p.configuration = asked;
    if d.assembly.is_some() {
        return p;
    }
    let all = d.model.configurations();
    let Some(want) = used_of(&p.configurations, asked) else {
        return p;
    };
    p.used = Some(want);
    if want == all.showing {
        return p;
    }
    p.properties = d.model.doc.variables().property_values(Some(want));
    p.numbers = crate::body_numbers::numbers_as(d, Some(want));
    p.interface = Default::default();
    p.holes = None;
    let Some(fresh) = d.model.configuration_fresh(Some(want)) else {
        return p;
    };
    let fingerprint = fresh.fingerprint();
    let materials = all
        .get(want)
        .map(|c| c.materials.clone())
        .unwrap_or_default();
    let folded = |built: &crate::configurations::BuiltAs| -> Vec<PublishedBody> {
        crate::part::fold(&fresh, built, Upto::Bar)
            .iter()
            .map(|b| body_as(d, &fresh, built, b, &materials, flats))
            .collect()
    };
    let kept = d.built.get(&want).filter(|k| k.fingerprint == fingerprint);
    match kept.map(|k| &k.stored) {
        Some(crate::configurations::Stored::Here(built)) => {
            p.bodies = folded(built);
            p.interface = crate::interface::items_as(&fresh, built, d.data.get("view"));
            p.holes = Some(crate::hole_callouts::holes_as(&fresh, built));
            return p;
        }
        Some(crate::configurations::Stored::File {
            path,
            stamp,
            bodies,
        }) => {
            if let Ok(bodies) = kept_bodies(path, want.0, Some(stamp), bodies, &p.bodies, held) {
                p.bodies = bodies;
                p.interface = crate::interface::read_back(&crate::interface::of_file(path, want.0));
                p.holes = holes_read(&holes_of_file(path, want.0));
                return p;
            }
        }
        _ => {}
    }
    // built for this user before, from the same
    if let Some(h) = held.filter(|h| h.built_from == Some(fingerprint) && h.used == Some(want)) {
        p.bodies = h.bodies.clone();
        p.interface = h.interface.clone();
        p.holes = h.holes.clone();
        p.built_from = Some(fingerprint);
        return p;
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
                upto: None,
                timings: None,
                watch: None,
            },
        )
    };
    match &d.pool {
        Some(pool) => pool.install(go),
        None => go(),
    };
    p.bodies = folded(&results.built);
    p.interface = crate::interface::items_as(&fresh, &results.built, d.data.get("view"));
    p.holes = Some(crate::hole_callouts::holes_as(&fresh, &results.built));
    p.built_from = Some(fingerprint);
    p
}

/// The bodies a file keeps of configuration `id`, listed as `entries`: one
/// with entries of its own read from them, one without is the body of that
/// version among `main` (the configuration the file's `results/` is). A
/// body `held` has in that version is kept, not read again.
fn kept_bodies(
    path: &Path,
    id: u64,
    stamp: Option<&str>,
    entries: &[cad_files::BodyEntry],
    main: &[PublishedBody],
    held: Option<&Published>,
) -> Result<Vec<PublishedBody>, cad_words::Text> {
    let have = |version: &str| {
        held.and_then(|h| h.bodies.iter().find(|x| x.version == version))
            .or_else(|| main.iter().find(|x| x.version == version))
    };
    let wanted = |name: &str| {
        entries.iter().any(|b| {
            have(&b.version).is_none()
                && (name == format!("{}.bin", b.name)
                    || name == format!("{}.ids", b.name)
                    || name == format!("{}.flat", b.name))
        })
    };
    let read = if entries.iter().all(|b| have(&b.version).is_some()) {
        Default::default()
    } else {
        cad_files::read_configuration(path, id, stamp, &wanted).map_err(|e| e.text())?
    };
    let mut out = vec![];
    for b in entries {
        let mut body = match have(&b.version) {
            Some(x) => x.clone(),
            None => {
                let shape = read
                    .get(&format!("{}.bin", b.name))
                    .ok_or(words::A_BODY_IT_LISTS_IS_MISSING)?;
                let ids = read
                    .get(&format!("{}.ids", b.name))
                    .ok_or(words::A_BODY_IT_LISTS_IS_MISSING)?;
                let mut body = body_of(
                    b.id,
                    b.name.clone(),
                    b.label.clone(),
                    b.version.clone(),
                    b.kind.clone(),
                    shape,
                    ids,
                )?;
                // a sheet body's flat in this configuration
                body.flat = read
                    .get(&format!("{}.flat", b.name))
                    .and_then(|f| flat_of_bytes(f));
                body
            }
        };
        body.label = b.label.clone();
        body.material = b.material.clone();
        body.finish = b.finish.clone();
        body.from = b.from.clone().map(ObjectName);
        out.push(body);
    }
    Ok(out)
}

/// The shapes of `entries`, bodies the file at `path` keeps of configuration
/// `id` as saved with `stamp`, in their order: each from the configuration's
/// own entries, else from the file's results of the same version (the
/// configuration showing at the save had the same). What the checks of body
/// numbers weigh of a configuration kept and not read.
pub(crate) fn kept_shapes(
    path: &Path,
    id: u64,
    stamp: &str,
    entries: &[&cad_files::BodyEntry],
) -> Result<Vec<cad_topo::NamedShape>, cad_words::Text> {
    let own_names = |n: &str| {
        entries
            .iter()
            .any(|b| n == format!("{}.bin", b.name) || n == format!("{}.ids", b.name))
    };
    let read =
        cad_files::read_configuration(path, id, Some(stamp), &own_names).map_err(|e| e.text())?;
    let own = |b: &cad_files::BodyEntry| {
        Some((
            read.get(&format!("{}.bin", b.name))?,
            read.get(&format!("{}.ids", b.name))?,
        ))
    };
    let elsewhere: Vec<&str> = entries
        .iter()
        .filter(|b| own(b).is_none())
        .map(|b| b.version.as_str())
        .collect();
    let main = if elsewhere.is_empty() {
        vec![]
    } else {
        // only the versions wanted: every other body is taken as held
        let read = cad_files::read_results(path, &|b| !elsewhere.contains(&b.version.as_str()))
            .map_err(|e| e.text())?;
        if read.meta.stamp != stamp {
            return Err(words::IT_WAS_SAVED_SINCE.into());
        }
        read.results
    };
    entries
        .iter()
        .map(|b| {
            let (shape, ids) = match own(b) {
                Some((shape, ids)) => (shape.as_slice(), ids.as_slice()),
                None => main
                    .iter()
                    .find(|r| {
                        !b.version.is_empty() && r.version == b.version && !r.shape.is_empty()
                    })
                    .map(|r| (r.shape.as_slice(), r.ids.0.as_slice()))
                    .ok_or_else(|| cad_words::Text::from(words::A_BODY_IT_LISTS_IS_MISSING))?,
            };
            let shape = Shape::from_binary(shape).map_err(|e| words::its_shape_is_damaged_e(&e))?;
            crate::files::named_from(shape, ids)
        })
        .collect()
}

/// `of_doc` with each sheet metal body's flat, worked out first where it is
/// not yet for this state of the body (a drawing's ask, a save).
pub fn of_doc_with_flats(e: &mut Engine, doc: cad_core::ids::DocId) -> Result<Published, RpcError> {
    if e.doc(doc)?.assembly.is_none() {
        crate::sheets::flats_ready(e, doc)?;
    }
    let d = e.doc(doc)?;
    let mut published = of_doc(d);
    if d.assembly.is_none() {
        let bodies = d.bodies(Upto::Bar);
        for p in &mut published.bodies {
            if let Some(b) = bodies.iter().find(|b| b.id.0 == p.id) {
                p.flat = crate::sheets::published_flat(e, d, b).map(Arc::new);
            }
        }
    }
    Ok(published)
}

/// A body from its bytes (`results/<body>` of a file, or an attachment).
fn body_of(
    id: u64,
    name: String,
    label: String,
    version: String,
    kind: String,
    shape: &[u8],
    ids: &[u8],
) -> Result<PublishedBody, cad_words::Text> {
    let shape = Shape::from_binary(shape).map_err(|e| words::its_shape_is_damaged_e(&e))?;
    let shape = crate::files::named_from(shape, ids)?;
    Ok(PublishedBody {
        role: Default::default(),
        mesh_of: None,
        id,
        name: ObjectName(name),
        label,
        version,
        kind,
        shape,
        flat: None,
        material: None,
        finish: None,
        from: None,
    })
}

/// A flat as a file or another engine sent it; one that does not read is
/// none, its view saying so.
fn flat_of_bytes(bytes: &[u8]) -> Option<Arc<cad_protocol::methods::drawing::PublishedFlat>> {
    serde_json::from_slice(bytes).ok().map(Arc::new)
}

/// Why a file gives no part's result.
#[derive(Debug)]
pub enum Unread {
    /// An assembly file: its result is worked out from it
    /// (`assembly::read_sub`), not kept in it.
    Assembly,
    /// In the engine's words.
    Why(cad_words::Text),
}

/// The result a part file keeps as the configuration a link names
/// (`asked`; none: its default), read without the rest of it. The configuration that was showing when it was saved
/// is the file's `results/`; another the file kept is read from its own
/// entries; one it did not keep (out of date when it was saved) is built
/// from the file's model, apart, as [`of_doc_as`] builds one.
pub fn of_file_as(
    path: &Path,
    asked: Option<ConfigurationId>,
    held: Option<&Published>,
    flats: bool,
) -> Result<Published, Unread> {
    // what its bodies are, a helper left out
    of_file_as_read(path, asked, held, flats).map(settle)
}

/// [`of_file_as`], every body kept.
fn of_file_as_read(
    path: &Path,
    asked: Option<ConfigurationId>,
    held: Option<&Published>,
    flats: bool,
) -> Result<Published, Unread> {
    let mut p = of_file(path, held)?;
    p.configuration = asked;
    let Some(want) = used_of(&p.configurations, asked) else {
        return Ok(p);
    };
    if p.used == Some(want) {
        return Ok(p);
    }
    p.used = Some(want);
    let listed = cad_files::read_configurations(path)
        .map_err(|e| Unread::Why(e.text()))?
        .1;
    // what its properties come to there, as the file keeps them
    if let Some(c) = listed.iter().find(|c| c.id == want.0) {
        p.properties = c.properties.clone();
        p.numbers = c.numbers.clone();
        p.interface = crate::interface::read_back(&c.interface);
        p.holes = holes_read(&c.holes);
    }
    if let Some(c) = listed
        .iter()
        .find(|c| c.id == want.0 && !c.fingerprint.is_empty())
        && let Ok(bodies) = kept_bodies(path, c.id, p.stamp.as_deref(), &c.bodies, &p.bodies, held)
    {
        p.bodies = bodies;
        return Ok(p);
    }
    // baked beside it: what a release made of that
    // configuration of this very save, read whole
    let beside = path.with_file_name(cad_files::baked_name(want.0));
    if beside.is_file()
        && let Ok((meta, baked)) = cad_files::read_configurations(&beside)
        && !meta.stamp.is_empty()
        && Some(meta.stamp.as_str()) == p.stamp.as_deref()
        && let Some(c) = baked.iter().find(|c| c.id == want.0)
        && let Ok(bodies) = kept_bodies(&beside, c.id, None, &c.bodies, &[], held)
    {
        p.bodies = bodies;
        return Ok(p);
    }
    // not kept: the file's model, built as that configuration
    let file = cad_files::read(path).map_err(|e| Unread::Why(e.text()))?;
    let doc = crate::files::from_file(cad_core::ids::DocId(0), file, path).map_err(Unread::Why)?;
    let built = of_doc_as(&doc, Some(want), held, flats);
    p.bodies = built.bodies;
    p.interface = built.interface;
    p.holes = built.holes;
    p.built_from = built.built_from;
    if p.properties.is_empty() {
        p.properties = built.properties;
    }
    if p.numbers.is_empty() {
        p.numbers = built.numbers;
    }
    Ok(p)
}

/// The holes a file keeps of a part ([`cad_files::CadFile::holes`]); none in
/// one from before them.
fn holes_read(holes: &serde_json::Value) -> Option<Vec<pd::PublishedHole>> {
    serde_json::from_value(holes.clone()).ok()
}

/// The same of its configuration `id`, as the file keeps them.
pub(crate) fn holes_of_file(path: &Path, id: u64) -> serde_json::Value {
    cad_files::read_configurations(path)
        .ok()
        .and_then(|(_, listed)| listed.into_iter().find(|c| c.id == id))
        .map(|c| c.holes)
        .unwrap_or_default()
}

/// `p` with its holes, where the file it was read from is from before they
/// were kept: from the file's model, as it was built, its bodies left as they
/// are. Only a part that has any is opened for them.
pub(crate) fn with_holes(mut p: Published, path: &Path) -> Published {
    if p.holes.is_none() {
        p.holes = holes_of_model(path, p.used);
    }
    p
}

/// The holes of the part at `path` as its configuration `asked` (none: its
/// default), where its file is from before they were kept. None of one whose
/// file keeps them: what uses it has them from there.
pub(crate) fn older_holes(
    path: &Path,
    asked: Option<ConfigurationId>,
) -> Option<Vec<pd::PublishedHole>> {
    // no body is needed
    let read = cad_files::read_results(path, &|_| true).ok()?;
    match holes_read(&read.holes) {
        Some(_) => None,
        None => holes_of_model(path, asked),
    }
}

/// The holes of a part read from its file's model, built where the file's
/// own results say nothing of them.
fn holes_of_model(path: &Path, asked: Option<ConfigurationId>) -> Option<Vec<pd::PublishedHole>> {
    let file = cad_files::read(path).ok()?;
    let model = file.document.value().ok()?;
    if !model.to_string().contains(r#""kind":"hole""#) {
        return Some(vec![]);
    }
    let mut doc = crate::files::from_file(cad_core::ids::DocId(0), file, path).ok()?;
    of_doc_as(&doc, asked, None, false).holes.or_else(|| {
        // a configuration not showing, whose bodies are kept without them
        doc.built.clear();
        of_doc_as(&doc, asked, None, false).holes
    })
}

/// The result a part file keeps, read without the rest of it; a body whose
/// version `held` has already is kept, not read again.
pub fn of_file(path: &Path, held: Option<&Published>) -> Result<Published, Unread> {
    let have = |b: &cad_files::BodyEntry| {
        !b.version.is_empty()
            && held.is_some_and(|h| h.bodies.iter().any(|x| x.version == b.version))
    };
    let cad_files::ResultsRead {
        meta,
        results,
        section,
        view,
        display_states,
        materials,
        own_looks,
        configurations,
        properties,
        numbers,
        body_checks,
        roles,
        interface,
        holes,
    } = cad_files::read_results(path, &have).map_err(|e| Unread::Why(e.text()))?;
    if meta.kind == "assembly" {
        return Err(Unread::Assembly);
    }
    // a file saved before they were kept, or before bodies' roles, whose checks numbered every solid: as an open of
    // this save found them, where one did; else none, and an Add opens it
    let body_checks = body_checks
        .filter(|_| roles.is_some())
        .and_then(|v| serde_json::from_value(v).ok())
        .or_else(|| crate::results_cache::checks_kept(&meta.uid, &meta.stamp));
    if meta.kind != "part" {
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        return Err(Unread::Why(words::name_is_not_a_part(&name)));
    }
    // the same shape, under the name the part gives it now: a rename is no new
    // version
    let kept = |r: &BodyResult| {
        r.shape.is_empty().then(|| {
            held.and_then(|h| h.bodies.iter().find(|x| x.version == r.version))
                .map(|x| PublishedBody {
                    label: r.label.clone(),
                    ..x.clone()
                })
        })
    };
    let bodies: Vec<Result<PublishedBody, cad_words::Text>> = results
        .par_iter()
        .map(|r| {
            if let Some(Some(b)) = kept(r) {
                return Ok(b);
            }
            // a file from before versions: named by its bytes
            let version = if r.version.is_empty() {
                format!("b{:x}", xxhash_rust::xxh3::xxh3_128(&r.shape))
            } else {
                r.version.clone()
            };
            body_of(
                r.id,
                r.name.clone(),
                r.label.clone(),
                version,
                r.kind.clone(),
                &r.shape,
                &r.ids.0,
            )
        })
        .collect();
    let mut out = Vec::with_capacity(bodies.len());
    for (b, r) in bodies.into_iter().zip(&results) {
        let mut b = b.map_err(|why| {
            let file = path.file_name().map(|s| s.to_string_lossy().into_owned());
            Unread::Why(words::file_could_not_be_read(file.unwrap_or_default(), why))
        })?;
        b.flat = r.flat.as_ref().and_then(|f| flat_of_bytes(&f.0));
        b.material = r.material.clone();
        b.finish = r.finish.clone();
        b.from = r.from.clone().map(ObjectName);
        out.push(b);
    }
    let named = section
        .as_ref()
        .and_then(|s| s.get("name"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned);
    // what its bodies are, a helper left out
    Ok(settle(Published {
        roles: roles.as_ref().map(roles_read).unwrap_or_default(),
        label: named
            .or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .unwrap_or_default(),
        path: Some(path.to_owned()),
        uid: (!meta.uid.is_empty()).then_some(meta.uid),
        stamp: Some(meta.stamp),
        bodies: out,
        inner: None,
        hidden: starts_hidden(view.as_ref(), display_states.as_ref()),
        display_states,
        exploded: None,
        materials: looks_of(materials.as_ref(), own_looks.as_ref()),
        linked: Default::default(),
        configuration: None,
        used: configurations
            .iter()
            .find(|c| c.showing)
            .map(|c| ConfigurationId(c.id)),
        configurations: configurations
            .iter()
            .enumerate()
            .map(|(at, c)| PartConfiguration {
                id: ConfigurationId(c.id),
                name: c.name.clone(),
                default: c.default,
                // as the file keeps it: the one that was showing is its
                // `results/`, another is there when it was built at the save
                status: Some(if !c.showing && c.fingerprint.is_empty() {
                    ConfigurationStatus::OutOfDate
                } else if c.failed > 0 {
                    ConfigurationStatus::Fails
                } else {
                    ConfigurationStatus::Built
                }),
                // as the file kept it; one kept before it was: not said
                part_number: (!c.properties.is_empty()).then(|| {
                    c.properties
                        .get("part_number")
                        .map(|n| n.trim().to_owned())
                        .unwrap_or_default()
                }),
                // the first of a long list only, as an open part says them
                numbers: if at < crate::configurations::STATUSES {
                    c.numbers.clone()
                } else {
                    Default::default()
                },
                display_only: c.display_only,
            })
            .collect(),
        built_from: None,
        properties,
        numbers,
        body_checks,
        algo: None,
        interface: crate::interface::read_back(&interface),
        holes: holes_read(&holes),
        moves: false,
        joints: None,
        flexed: None,
    }))
}

/// What a component of a part starts with hidden in it: nothing where the
/// part has display states (a new use shows the part's default, which the
/// app applies as it draws it), else what its file saved as
/// hidden.
fn starts_hidden(
    view: Option<&serde_json::Value>,
    display_states: Option<&serde_json::Value>,
) -> Vec<ObjectName> {
    match display_states {
        Some(_) => vec![],
        None => hidden_in_view(view),
    }
}

/// `part.result`: the part or assembly as it is now, each body the asker
/// lacks with its bytes.
pub fn result(e: &mut Engine, p: pp::ResultParams) -> Answer {
    // an algorithmic part as a set of arguments
    if let Some(values) = &p.arguments
        && e.doc(p.doc)?.algo
    {
        let (published, set) = crate::algo::published_as(e, p.doc, values)?;
        return answer(&published, &p.have, None, Some(set));
    }
    // a configuration that is not showing and is out of date is used now:
    // built here, kept, so the part says it built and the next ask finds it
    let other = {
        let d = e.doc(p.doc)?;
        let all = d.model.configurations();
        d.assembly.is_none()
            && used_of(&configurations_of(d), p.configuration).is_some_and(|w| w != all.showing)
    };
    if other
        && !e.doc(p.doc)?.app_open
        && let Some(want) = used_of(&configurations_of(e.doc(p.doc)?), p.configuration)
    {
        let _ = crate::configurations::build(
            e,
            cad_protocol::methods::configuration::IdParams {
                doc: p.doc,
                id: want,
            },
        );
    }
    let published = if other {
        of_doc_as(e.doc(p.doc)?, p.configuration, None, p.flats)
    } else if p.flats {
        of_doc_with_flats(e, p.doc)?
    } else {
        of_doc(e.doc(p.doc)?)
    };
    let mut published = published;
    if p.joints && published.joints.is_none() && e.doc(p.doc)?.assembly.is_some() {
        let joints = crate::assembly::flexible::joints_of(e.doc(p.doc)?);
        published.joints = Some(Arc::new(joints));
    }
    answer(&published, &p.have, p.configuration, None)
}

/// `part.result`'s answer of `published`: each body the asker, holding
/// `have`, lacks with its bytes.
pub(crate) fn answer(
    published: &Published,
    have: &[String],
    configuration: Option<ConfigurationId>,
    arguments: Option<cad_core::algo::SetBuilt>,
) -> Answer {
    let lacks: Vec<&PublishedBody> = published
        .bodies
        .iter()
        .filter(|b| !have.contains(&b.version))
        .collect();
    // each body's bytes on the pool: a part of many bodies, an edit of one
    // sends that one, a first ask sends all
    type Bytes = Result<(Vec<u8>, Vec<u8>), String>;
    let bytes: Vec<Bytes> = lacks
        .par_iter()
        .map(|b| {
            let shape = b.shape.shape.to_binary().map_err(|e| e.to_string())?;
            Ok((shape, crate::files::ids_json(&b.shape)))
        })
        .collect();
    let mut attachments = Vec::with_capacity(bytes.len() * 2);
    for (b, made) in lacks.iter().zip(bytes) {
        let (shape, ids) = made.map_err(|raw| RpcError {
            data: Some(serde_json::json!({ "raw": raw })),
            ..RpcError::new(ErrorCode::KernelError, words::THE_PARTS_RESULT_COULD_NOT_BE)
        })?;
        attachments.push(attachment(format!("{}.shape", b.version), shape));
        attachments.push(attachment(format!("{}.ids", b.version), ids));
    }
    let answer = pp::PartResult {
        label: published.label.clone(),
        path: published.path.clone(),
        uid: published.uid.clone(),
        bodies: published
            .bodies
            .iter()
            .map(|b| pp::ResultBody {
                role: b.role,
                id: b.id,
                name: b.name.clone(),
                label: b.label.clone(),
                version: b.version.clone(),
                kind: b.kind.clone(),
                sent: !have.contains(&b.version),
                flat: b.flat.as_deref().cloned(),
                mesh_of: b.mesh_of.clone(),
            })
            .collect(),
        inner: published.inner.clone(),
        configuration,
        configurations: published.configurations.clone(),
        used: used_of(&published.configurations, configuration),
        properties: published.properties.clone(),
        numbers: published.numbers.clone(),
        arguments,
        interface: published.interface.whole(),
        holes: published.holes.clone().unwrap_or_default(),
        moves: published.moves,
        joints: published.joints.as_deref().cloned(),
    };
    Ok((serde_json::json!(answer), attachments))
}

fn attachment(name: String, bytes: Vec<u8>) -> (AttachmentMeta, Vec<u8>) {
    (
        AttachmentMeta {
            name,
            dtype: DType::U8,
            shape: vec![bytes.len() as u64],
            len: bytes.len() as u64,
        },
        bytes,
    )
}

/// A result another engine sent, with its attachments in order; a body not
/// sent is the one `held` has of that version.
pub fn from_wire(
    r: pp::PartResult,
    attachments: Vec<Vec<u8>>,
    held: Option<&Published>,
) -> Result<Published, RpcError> {
    let damaged =
        |why: cad_words::Text| fail(ErrorCode::InvalidParams, words::a_parts_result_why(why));
    let mut kept: HashMap<&str, &PublishedBody> = HashMap::new();
    if let Some(h) = held {
        for b in &h.bodies {
            kept.insert(b.version.as_str(), b);
        }
    }
    let mut sent = attachments.chunks_exact(2);
    // each body with the bytes it came with, if it came with any
    type Wanted<'a> = (&'a pp::ResultBody, Option<&'a [Vec<u8>]>);
    let mut wanted: Vec<Wanted> = vec![];
    for b in &r.bodies {
        if b.sent {
            let pair = sent
                .next()
                .ok_or_else(|| damaged(words::CAME_WITHOUT_ITS_BYTES.into()))?;
            wanted.push((b, Some(pair)));
        } else {
            wanted.push((b, None));
        }
    }
    let bodies: Vec<Result<PublishedBody, cad_words::Text>> = wanted
        .par_iter()
        .map(|(b, pair)| match pair {
            Some(pair) => body_of(
                b.id,
                b.name.0.clone(),
                b.label.clone(),
                b.version.clone(),
                b.kind.clone(),
                &pair[0],
                &pair[1],
            ),
            None => kept
                .get(b.version.as_str())
                .map(|x| PublishedBody {
                    label: b.label.clone(),
                    ..(*x).clone()
                })
                .ok_or_else(|| words::names_version_that_is_not_held(&b.version)),
        })
        .collect();
    let mut out = Vec::with_capacity(bodies.len());
    for (b, w) in bodies.into_iter().zip(&r.bodies) {
        let mut b = b.map_err(damaged)?;
        b.flat = w.flat.clone().map(Arc::new);
        b.role = w.role;
        b.mesh_of = w.mesh_of.clone();
        out.push(b);
    }
    // as the part's engine settled them
    let roles = out
        .iter()
        .filter(|b| !b.role.is_piece())
        .map(|b| (b.id, b.role))
        .collect();
    let set = r
        .arguments
        .as_ref()
        .map(|s| PublishedSet::of_built(String::new(), s));
    let p = Published {
        roles,
        label: r.label,
        path: r.path,
        uid: r.uid,
        stamp: None,
        bodies: out,
        inner: r.inner,
        hidden: vec![],
        display_states: None,
        exploded: None,
        materials: None,
        linked: Default::default(),
        configuration: r.configuration,
        configurations: r.configurations,
        used: r.used,
        built_from: None,
        properties: r.properties,
        numbers: r.numbers,
        body_checks: None,
        algo: None,
        interface: r.interface.into(),
        holes: Some(r.holes),
        moves: r.moves,
        joints: r.joints.map(Arc::new),
        flexed: None,
    };
    Ok(match set {
        Some(set) => p.with_set(set),
        None => p,
    })
}
