//! `doc.save` and `doc.open` of the engine's files (cad-files): a
//! part's `.volapart`, an assembly's `.volaasm`, a drawing's `.voladraw`, each opened by what it holds whatever its name says;
//! and a document recovered from its last save and its journal.
//!
//! A save takes a snapshot of the document on the engine's thread (a moment: values are shared),
//! and makes and writes the file from it on a worker while edits go on. The worker writes the file beside its
//! place; back on the engine's thread the journal that follows the file is started beside the
//! journal, the file is put in place and the new journal takes the old one's place, so a crash at
//! any moment leaves a journal that follows the file there. The answer comes then; the document is
//! its file. Opening reads the file whole or refuses it, and builds nothing: every feature's result
//! comes from the file, under the fingerprint it was built for.

use crate::doc::Doc;
use crate::part::{Upto, fold};
use crate::{Answer, Engine, Later, Reply, plain, refuse};
use cad_features::{Bodies, Body, Built, Feature, Target};
use cad_files::{BodyResult, CadFile, Json, Meta};
use cad_model::journal::{Base, Entry, Journal, JournalWriter};
use cad_model::{Document, History, Model, ObjectId};
use cad_occt::Shape;
use cad_protocol::methods::doc as pdoc;
use cad_topo::NamedShape;
use cad_words::engine::files as words;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The extensions a save may name (cad-brand's): a part's, an
/// assembly's and a drawing's, and Imbrex's store's (`item.vola`, a
/// working copy saved where it is; every document's before each kind had
/// its own). A file opens by what it holds, whatever its extension.
/// A sketch entity template's kind in its file's manifest:
/// a part's document holding one sketch, opened as a template by what it
/// holds, whatever the file is named.
pub const TEMPLATE_KIND: &str = "sketch_entity_template";

pub const EXTENSIONS: [&str; 5] = [
    cad_brand::PART_EXT,
    cad_brand::ASSEMBLY_EXT,
    cad_brand::DRAWING_EXT,
    cad_brand::ALGO_EXT,
    cad_brand::STORE_EXT,
];

/// An algorithmic part's kind in its file's manifest: a
/// part whose features its script makes.
pub const ALGO_KIND: &str = "algorithmic";

/// The extension a document of its kind saves with: an assembly's, a
/// drawing's (the app's `drawing` section in it, as the save gives it or
/// the document keeps it), else a part's.
pub fn extension_of(d: &Doc, data: &BTreeMap<String, Value>) -> &'static str {
    if d.template {
        return cad_brand::ENTITY_TEMPLATE_EXT;
    }
    if d.algo {
        return cad_brand::ALGO_EXT;
    }
    cad_brand::ext_of(if d.assembly.is_some() {
        "assembly"
    } else if data.contains_key("drawing") || d.data.contains_key("drawing") {
        "drawing"
    } else {
        "part"
    })
}

// A named shape's ids as the file keeps them: one form with a Base row's
// blob (`cad_features::named_io`).
use cad_features::named_io::{Ids, IdsRef, ids_ref, named};
pub(crate) use cad_features::named_io::{ids_json, named_from};

/// One piece of the feature cache: which shape of the compound is what.
#[derive(Serialize)]
struct CachedRef<'a> {
    object: ObjectId,
    fingerprint: String,
    /// `wires`, `empty`, `body`, `tool`.
    role: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    body: Option<ObjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    changed_by: Option<ObjectId>,
    /// The body it was made from (`Body::from`).
    #[serde(skip_serializing_if = "Option::is_none")]
    from: Option<ObjectId>,
    /// A sheet metal body's record: an opened part keeps it
    /// without a rebuild.
    #[serde(skip_serializing_if = "Option::is_none")]
    sheet: Option<&'a cad_features::Sheet>,
    child: u32,
    /// The same shape, with the same ids, as the entry at this place of the
    /// index (an extrude's tool is its new body): written once, read once.
    #[serde(skip_serializing_if = "Option::is_none")]
    same_as: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ids: Option<IdsRef<'a>>,
    /// A sketch that reads the model: what it found there (its plane, its
    /// state solved against the model, what it lost), as its build left it.
    #[serde(skip_serializing_if = "Option::is_none")]
    placed: Option<&'a cad_features::Placed>,
    /// A feature's references as its build found them (its first entry's:
    /// their last geometry), so an opened part reads
    /// them as it left them.
    #[serde(skip_serializing_if = "Option::is_none")]
    refs: Option<&'a [(Target, Target)]>,
    /// A reference plane, axis or point: where it is, and its
    /// references as it found them.
    #[serde(skip_serializing_if = "Option::is_none")]
    datum: Option<&'a cad_features::datum::Placed>,
    /// A Velar's guides: how near its fill came to each (its first
    /// entry's), so an opened part says them.
    #[serde(skip_serializing_if = "Option::is_none")]
    gaps: Option<&'a [Option<f64>]>,
    /// A Cut's pieces (its first entry's): each kept
    /// one a body entry, each deleted one a `piece` entry of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pieces: Option<PiecesRecord>,
}

/// A Cut's pieces as the file keeps them: each piece's shape is the
/// entry at `entry` of the feature's (a kept one its body's).
#[derive(Clone, Debug, Serialize, Deserialize)]
struct PiecesRecord {
    sources: Vec<ObjectId>,
    list: Vec<PieceRecord>,
    #[serde(default)]
    lost: Vec<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PieceRecord {
    source: ObjectId,
    #[serde(default)]
    body: Option<ObjectId>,
    id: ObjectId,
    #[serde(default)]
    key: cad_topo::ElementId,
    #[serde(default)]
    points: Vec<usize>,
    entry: u32,
}

/// One piece of the feature cache read back. Its ids stay raw JSON until
/// its shape is named, on the pool: they are nearly all of a big part's
/// index, which read whole on one thread took seconds of its open.
#[derive(Deserialize)]
struct Cached<'a> {
    object: ObjectId,
    fingerprint: String,
    role: String,
    #[serde(default)]
    body: Option<ObjectId>,
    #[serde(default)]
    changed_by: Option<ObjectId>,
    #[serde(default)]
    from: Option<ObjectId>,
    #[serde(default)]
    sheet: Option<cad_features::Sheet>,
    child: u32,
    #[serde(default)]
    same_as: Option<u32>,
    #[serde(default, borrow)]
    ids: Option<&'a serde_json::value::RawValue>,
    #[serde(default)]
    placed: Option<cad_features::Placed>,
    refs: Option<Vec<(Target, Target)>>,
    #[serde(default)]
    datum: Option<cad_features::datum::Placed>,
    #[serde(default)]
    gaps: Option<Vec<Option<f64>>>,
    pieces: Option<PiecesRecord>,
}

/// What a save takes from the document on the engine's thread: values
/// shared, a moment's work, whatever the document does next.
pub struct Snapshot {
    pub doc: Arc<Document<Feature>>,
    pub built: BTreeMap<ObjectId, cad_model::Built<Built>>,
    pub label: String,
    pub uid: String,
    pub data: BTreeMap<String, Value>,
    pub stamp: String,
    /// Every feature's result too (opening builds nothing), or the bodies'
    /// alone.
    pub features: bool,
    /// The app's transaction it was taken in, if one was open.
    pub session: Option<u64>,
    /// The copies of files its Imports keep, by hash.
    pub files: Vec<(String, Arc<[u8]>)>,
    /// Where the document keeps them: a copy the save makes smaller is kept
    /// so ([`cad_features::Imports::packed`]).
    pub imports: cad_features::Imports,
    /// `part` or `assembly`.
    pub kind: &'static str,
    /// Each sheet metal body's flat as a drawing draws it, by the body's
    /// lasting id: a drawing of the part closed reads it.
    pub flats: BTreeMap<u64, Json>,
    /// Each configuration that is not showing and is built as the document
    /// now is: what the file keeps of it.
    pub configurations: Vec<KeptConfiguration>,
    /// Every configuration, in the document's order: the file lists them
    /// all, so what uses the part reads which it has without its model.
    pub listed: Vec<cad_core::document::Configuration>,
    /// Where the flats of those configurations' sheet bodies are worked out,
    /// once each (the document's).
    pub(crate) flats_as: Arc<crate::sheets::FlatsAs>,
    /// Each configuration's bodies' numbers, by its id, and the one
    /// showing's: worked out as the snapshot is taken,
    /// since they read the document's built bodies.
    pub numbers: BTreeMap<u64, cad_files::BodyNumbers>,
    pub numbers_showing: cad_files::BodyNumbers,
    /// What the checks of the bodies' numbers found, over every
    /// configuration (`body_numbers::checks`, kept as the document's state
    /// is told): the file keeps it, so an Add of an assembly reads a part
    /// not open without opening it.
    pub body_checks: Option<cad_core::properties::BodyChecks>,
    /// The sketches and planes it offers to other parts as it is now.
    pub interface: serde_json::Value,
    /// The holes its Hole features made as it is now.
    pub holes: serde_json::Value,
    /// The parts and sub-assemblies an assembly keeps in its own file.
    pub(crate) inside: Option<crate::inside::Taken>,
    /// Each body's name as the part's tree says it, by its lasting id: an
    /// imported body's from its file, a piece's with its number. The save
    /// writes these, so an assembly reading the file names a body as the
    /// part does (every body of a STEP read "Import1").
    pub labels: BTreeMap<u64, String>,
}

/// A configuration that is not showing, as a save takes it.
pub struct KeptConfiguration {
    pub id: u64,
    pub name: String,
    pub fingerprint: u128,
    pub failed: usize,
    pub from: KeptFrom,
}

/// Where what a save writes of a configuration comes from.
pub enum KeptFrom {
    /// Built or shown since the document was opened: the document as that
    /// configuration and every object's result in it, and each varying
    /// body's material there.
    Built {
        doc: Document<Feature>,
        built: Arc<BTreeMap<ObjectId, cad_model::Built<Built>>>,
        materials: BTreeMap<ObjectId, Option<String>>,
    },
    /// Not read since: its entries in the file it was opened from, carried
    /// over as they are.
    File {
        path: PathBuf,
        stamp: String,
        bodies: Arc<Vec<cad_files::BodyEntry>>,
    },
}

impl Snapshot {
    pub fn of(d: &Doc, stamp: String, features: bool) -> Snapshot {
        Snapshot {
            doc: d.model.snapshot(),
            built: d.results.built.clone(),
            label: d.label.clone(),
            uid: d.uid.clone(),
            data: d.data.clone(),
            stamp,
            // an assembly's objects build nothing
            features: features && d.assembly.is_none(),
            session: d.session(),
            files: crate::import::kept_files(d),
            imports: d.imports.clone(),
            kind: if d.assembly.is_some() {
                "assembly"
            } else if d.template {
                TEMPLATE_KIND
            } else if d.algo {
                ALGO_KIND
            } else {
                "part"
            },
            flats: BTreeMap::new(),
            configurations: crate::configurations::to_save(d),
            listed: d.model.configurations().listing(),
            flats_as: d.flats_as.clone(),
            numbers: d
                .model
                .configurations()
                .listing()
                .iter()
                .map(|l| (l.id.0, crate::body_numbers::numbers_as(d, Some(l.id))))
                .collect(),
            numbers_showing: crate::body_numbers::numbers_as(d, None),
            // a part's always, none found an empty one: a file with none is
            // one saved before they were kept
            body_checks: (d.assembly.is_none() && !d.template)
                .then(|| crate::body_numbers::checks(d).unwrap_or_default()),
            interface: match d.assembly {
                Some(_) => Default::default(),
                None => crate::interface::written(&crate::interface::items(d)),
            },
            holes: match d.assembly {
                Some(_) => Default::default(),
                None => holes_written(&d.model.doc, &d.results.built),
            },
            inside: crate::assembly::own_taken(d),
            labels: {
                let namer = crate::bodies::Namer::new(d);
                d.bodies(crate::part::Upto::Bar)
                    .iter()
                    .map(|b| (b.id.0, namer.label(b)))
                    .collect()
            },
        }
    }
}

/// A part's holes as its file keeps them ([`cad_files::CadFile::holes`]).
fn holes_written(
    doc: &Document<Feature>,
    built: &BTreeMap<ObjectId, cad_model::Built<Built>>,
) -> serde_json::Value {
    serde_json::to_value(crate::hole_callouts::holes_as(doc, built)).unwrap_or_default()
}

/// Each sheet metal body's flat for a save, worked out where it is not yet for
/// this state of the body. A save is never refused for one: a flat stopped or
/// not worked out is left out, and a drawing of the part says so.
fn flats_to_save(e: &mut Engine, doc: cad_core::ids::DocId) -> BTreeMap<u64, Json> {
    match crate::published::of_doc_with_flats(e, doc) {
        Ok(p) => p
            .bodies
            .iter()
            .filter_map(|b| Some((b.id, Json::of(b.flat.as_deref()?))))
            .collect(),
        Err(_) => BTreeMap::new(),
    }
}

/// Whether two named shapes are one state of a body: the same shape, placed
/// and oriented the same, with the same ids and derivation. A body a feature
/// passes on is a clone (its tables shared, compared in no time); one read
/// back from an older file has tables of its own, compared by value.
fn same_state(a: &NamedShape, b: &NamedShape) -> bool {
    fn same<T: PartialEq>(a: &Arc<T>, b: &Arc<T>) -> bool {
        Arc::ptr_eq(a, b) || **a == **b
    }
    a.shape.is_equal(&b.shape)
        && same(&a.faces, &b.faces)
        && same(&a.edges, &b.edges)
        && same(&a.vertices, &b.vertices)
        && same(&a.derivation, &b.derivation)
}

/// The features' results of `built` that `only` takes, as `features.bin`
/// and `features.json`: every result in one compound, so what features
/// share is written once, and each state of a body once.
pub(crate) fn features_section(
    built: &BTreeMap<ObjectId, cad_model::Built<Built>>,
    only: &dyn Fn(ObjectId, &cad_model::Built<Built>) -> bool,
) -> Result<(Vec<u8>, Json), cad_words::Text> {
    {
        let mut parts: Vec<&Shape> = vec![];
        let mut index: Vec<CachedRef> = vec![];
        // each body where it was last written whole: a body a later feature
        // passes on unchanged is the same state, and its entry names that
        // one (`same_as`) instead of writing its ids again, nearly all of a
        // part's index where many features follow many bodies
        let mut body_written: HashMap<ObjectId, (u32, &NamedShape)> = HashMap::new();
        for (id, built) in built {
            if !only(*id, built) {
                continue;
            }
            let Ok(r) = &built.result else {
                continue;
            };
            let fingerprint = format!("{:032x}", built.fingerprint);
            fn cached<'a>(
                object: ObjectId,
                fingerprint: &str,
                role: &'static str,
                body: Option<ObjectId>,
                changed_by: Option<ObjectId>,
                child: u32,
                named: Option<&'a NamedShape>,
            ) -> CachedRef<'a> {
                CachedRef {
                    object,
                    fingerprint: fingerprint.to_owned(),
                    role,
                    body,
                    changed_by,
                    from: None,
                    sheet: None,
                    child,
                    same_as: None,
                    ids: named.map(ids_ref),
                    placed: None,
                    refs: None,
                    datum: None,
                    gaps: None,
                    pieces: None,
                }
            }
            let entry = |role, body, changed_by, child, named| {
                cached(*id, &fingerprint, role, body, changed_by, child, named)
            };
            match &**r {
                // a sketch that reads the model (on a face, linked to it)
                // keeps what it found there with its wires
                Built::Sketch {
                    wires: Some(w),
                    placed,
                } => {
                    let mut x = entry("wires", None, None, parts.len() as u32, Some(w));
                    x.placed = placed.as_deref();
                    index.push(x);
                    parts.push(&w.shape);
                }
                Built::Sketch {
                    wires: None,
                    placed,
                } => {
                    let mut x = entry("empty", None, None, u32::MAX, None);
                    x.placed = placed.as_deref();
                    index.push(x);
                }
                // a reference plane, axis or point: where it is, no shape
                Built::Datum(p) => {
                    let mut x = entry("datum", None, None, u32::MAX, None);
                    x.datum = Some(p);
                    index.push(x);
                }
                Built::Solid {
                    bodies,
                    tool,
                    refs,
                    gaps,
                    pieces,
                    ..
                } => {
                    let first = index.len();
                    let mut written: Vec<(u32, &NamedShape)> = vec![];
                    let mut body_at: BTreeMap<ObjectId, u32> = BTreeMap::new();
                    for b in bodies.iter() {
                        body_at.insert(b.id, (index.len() - first) as u32);
                        let before = body_written
                            .get(&b.id)
                            .filter(|(_, was)| same_state(was, &b.shape))
                            .map(|(at, _)| *at);
                        let mut x = match before {
                            Some(at) => {
                                written.push((at, &b.shape));
                                let mut x =
                                    entry("body", Some(b.id), Some(b.changed_by), u32::MAX, None);
                                x.same_as = Some(at);
                                x
                            }
                            None => {
                                let at = index.len() as u32;
                                written.push((at, &b.shape));
                                body_written.insert(b.id, (at, &b.shape));
                                let x = entry(
                                    "body",
                                    Some(b.id),
                                    Some(b.changed_by),
                                    parts.len() as u32,
                                    Some(&b.shape),
                                );
                                parts.push(&b.shape.shape);
                                x
                            }
                        };
                        x.sheet = b.sheet.as_deref();
                        x.from = b.from;
                        index.push(x);
                    }
                    // a Cut's pieces: a kept one is its body's entry, a
                    // deleted one an entry of its own
                    let record = pieces.as_ref().map(|p| {
                        let mut list = vec![];
                        for x in &p.list {
                            let at = match x.body.and_then(|b| body_at.get(&b)) {
                                Some(at) => *at,
                                None => {
                                    let at = (index.len() - first) as u32;
                                    written.push((index.len() as u32, &x.shape));
                                    index.push(entry(
                                        "piece",
                                        None,
                                        None,
                                        parts.len() as u32,
                                        Some(&x.shape),
                                    ));
                                    parts.push(&x.shape.shape);
                                    at
                                }
                            };
                            list.push(PieceRecord {
                                source: x.source,
                                body: x.body,
                                id: x.id,
                                key: x.key,
                                points: x.points.clone(),
                                entry: at,
                            });
                        }
                        PiecesRecord {
                            sources: p.sources.clone(),
                            list,
                            lost: p.lost.clone(),
                        }
                    });
                    if let Some(t) = tool {
                        let same = written.iter().find(|(_, n)| {
                            n.shape.is_same(&t.shape)
                                && n.faces == t.faces
                                && n.edges == t.edges
                                && n.vertices == t.vertices
                        });
                        match same {
                            Some((at, _)) => {
                                let mut x = entry("tool", None, None, u32::MAX, None);
                                x.same_as = Some(*at);
                                index.push(x);
                            }
                            None => {
                                index.push(entry("tool", None, None, parts.len() as u32, Some(t)));
                                parts.push(&t.shape);
                            }
                        }
                    }
                    // a feature that leaves no body and makes no tool (a
                    // Delete Body of the last one) is kept all the same:
                    // opening builds nothing
                    if index.len() == first {
                        index.push(entry("none", None, None, u32::MAX, None));
                    }
                    if !refs.is_empty() {
                        index[first].refs = Some(refs.as_slice());
                    }
                    if !gaps.is_empty() {
                        index[first].gaps = Some(gaps.as_slice());
                    }
                    if let Some(r) = record {
                        index[first].pieces = Some(r);
                    }
                }
            }
        }
        let compound = Shape::compound(parts.iter().copied()).map_err(|e| e.text())?;
        let (shapes, index) = rayon::join(|| compound.to_binary(), || Json::of_list(&index));
        Ok((shapes.map_err(|e| e.text())?, index))
    }
}

/// [`features_section`], none when it is larger than a file can hold (`most`). Its results are there so an open builds nothing: without
/// them the part saves and opens as ever, and its open builds it again.
fn features_kept(
    built: &BTreeMap<ObjectId, cad_model::Built<Built>>,
    only: &dyn Fn(ObjectId, &cad_model::Built<Built>) -> bool,
    most: u64,
) -> Result<Option<(Vec<u8>, Json)>, cad_words::Text> {
    let (shapes, index) = features_section(built, only)?;
    let size = shapes.len().max(index.0.len()) as u64;
    if size > most {
        log::warn!(
            "its features' results are {size} bytes, over the {most} a file holds: left out, \
             so opening it builds it again"
        );
        return Ok(None);
    }
    Ok(Some((shapes, index)))
}

/// The file a snapshot makes: run on a worker thread.
pub fn to_file(s: &Snapshot) -> Result<CadFile, cad_words::Text> {
    to_file_within(s, cad_files::ENTRY_LIMIT)
}

/// [`to_file`], features' results of more than `most` bytes left out.
fn to_file_within(s: &Snapshot, most: u64) -> Result<CadFile, cad_words::Text> {
    let bodies = fold(&s.doc, &s.built, Upto::Bar);
    let body = |b: &Body| -> Result<BodyResult, cad_words::Text> {
        Ok(BodyResult {
            name: crate::part::body_id_name(&s.doc, b.id).0,
            id: b.id.0,
            // the name the user gave it, as the tree says it
            label: s
                .labels
                .get(&b.id.0)
                .cloned()
                .unwrap_or_else(|| crate::bodies::plain_label(&s.doc, b)),
            // what an assembly using the part shows it in:
            // its own, or a copy's original's
            material: crate::bodies::looks(&s.doc, &s.built, b.id).0,
            finish: crate::bodies::looks(&s.doc, &s.built, b.id).1,
            // what it was made from, for an assembly's display states
            from: crate::bodies::from_name(&s.doc, &s.built, b).map(|n| n.0),
            kind: if b.shape.topology.solids > 0 {
                "solid".into()
            } else {
                "surface".into()
            },
            version: crate::published::version_of(
                b.id.0,
                crate::base::built_key(
                    &s.doc,
                    b,
                    s.built.get(&b.changed_by).map_or(0, |x| x.fingerprint),
                ),
            ),
            shape: b.shape.shape.to_binary().map_err(|e| e.text())?,
            ids: Json::of(&ids_ref(&b.shape)),
            flat: s.flats.get(&b.id.0).cloned(),
        })
    };
    // the bodies side by side, and all of them before the features: the
    // compound those are kept in marks each shape it takes as part of
    // another (`TopoDS_Shape::Free`), a body's too, which its bytes say
    let results = bodies.0.par_iter().map(|b| body(b));
    let results = results.collect::<Result<Vec<_>, _>>()?;
    let features = match s.features {
        true => features_kept(&s.built, &|_, _| true, most)?,
        false => None,
    };
    // every configuration listed: the one showing is the file's results,
    // one kept has entries of its own, another is built by whoever uses it
    let mut configurations = vec![];
    // what the properties come to in each: what an
    // assembly using the part reads, without its document
    let vars = s.doc.variables();
    let mut carried = carried_over(s);
    for l in &s.listed {
        let kept = match s.configurations.iter().find(|c| c.id == l.id.0) {
            Some(c) if !l.showing => {
                configuration_results(s, c, carried.remove(&c.id), &results, most)?
            }
            _ => None,
        };
        let mut entry = match kept {
            Some(mut kept) => {
                kept.default = l.default;
                kept
            }
            None => cad_files::ConfigurationResults {
                id: l.id.0,
                name: l.name.clone(),
                default: l.default,
                showing: l.showing,
                fingerprint: String::new(),
                failed: 0,
                bodies: vec![],
                entries: None,
                properties: Default::default(),
                numbers: Default::default(),
                display_only: false,
                interface: Default::default(),
                holes: Default::default(),
            },
        };
        entry.display_only = l.display_only;
        entry.properties = vars.property_values(Some(l.id));
        entry.numbers = s.numbers.get(&l.id.0).cloned().unwrap_or_default();
        configurations.push(entry);
    }
    // an algorithmic part's script as text of its own, a person able to read
    // it in the zip, and its document without it
    let (model, script) = if s.kind == ALGO_KIND {
        (
            std::borrow::Cow::Owned(s.doc.without_attr(crate::algo::SCRIPT)),
            Some(crate::algo::script_in(&s.doc)),
        )
    } else {
        (std::borrow::Cow::Borrowed(&*s.doc), None)
    };
    Ok(CadFile {
        // what its bodies are
        roles: Some(crate::published::roles_written(
            &crate::published::doc_roles(&s.doc),
        )),
        meta: Meta {
            format: cad_files::FORMAT,
            engine: format!("{} {}", crate::NAME, cad_brand::VERSION),
            uid: s.uid.clone(),
            kind: s.kind.into(),
            stamp: s.stamp.clone(),
            geometry: Some(cad_features::GEOMETRY_ENGINE),
        },
        document: Json::of(&DocumentRef {
            label: &s.label,
            model: &model,
        }),
        results,
        features,
        app: s.data.clone(),
        thumbnail: None,
        files: s
            .files
            .iter()
            .map(|(hash, bytes)| (hash.clone(), s.imports.packed(hash, bytes).to_vec()))
            .collect(),
        configurations,
        properties: vars.property_values(None),
        numbers: s.numbers_showing.clone(),
        body_checks: s
            .body_checks
            .as_ref()
            .and_then(|c| serde_json::to_value(c).ok()),
        script,
        // put in as it is written ([`stage_snapshot`])
        inside: BTreeMap::new(),
        interface: s.interface.clone(),
        holes: s.holes.clone(),
    })
}

/// The entries of every configuration a save carries over as it is
/// ([`KeptFrom::File`]), read from its file together, the bodies they all
/// follow in it once. One not here is read by itself: one damaged does not
/// lose the rest.
fn carried_over(s: &Snapshot) -> BTreeMap<u64, BTreeMap<String, Vec<u8>>> {
    let mut of: BTreeMap<(&Path, &str), Vec<u64>> = BTreeMap::new();
    for c in &s.configurations {
        if let KeptFrom::File { path, stamp, .. } = &c.from {
            of.entry((path, stamp)).or_default().push(c.id);
        }
    }
    of.iter()
        .filter(|(_, ids)| ids.len() > 1)
        .filter_map(|((path, stamp), ids)| {
            cad_files::read_kept_configurations(path, ids, Some(stamp)).ok()
        })
        .flatten()
        .collect()
}

/// What the file keeps of one configuration that is not showing: each body
/// unlike the one showing's (`main`, by version), and the features' results
/// unlike its. One carried over from the file it was opened from is none
/// when that file is no longer the one it was (it is then out of date in
/// the new file, and builds when it is shown or used).
fn configuration_results(
    s: &Snapshot,
    c: &KeptConfiguration,
    carried: Option<BTreeMap<String, Vec<u8>>>,
    main: &[BodyResult],
    most: u64,
) -> Result<Option<cad_files::ConfigurationResults>, cad_words::Text> {
    let fingerprint = format!("{:032x}", c.fingerprint);
    let mut entries = BTreeMap::new();
    let bodies = match &c.from {
        KeptFrom::File {
            path,
            stamp,
            bodies,
        } => {
            let read = match carried {
                Some(read) => Ok(read),
                None => cad_files::read_configuration(path, c.id, Some(stamp), &|_| true),
            };
            match read {
                Ok(read) => entries = read,
                Err(_) => return Ok(None),
            }
            // a body that was the one showing's then is its own now unless
            // the one showing still has that version
            for b in bodies.iter() {
                let own = entries.contains_key(&format!("{}.bin", b.name));
                if !own && !main.iter().any(|m| m.version == b.version) {
                    return Ok(None);
                }
            }
            bodies.to_vec()
        }
        KeptFrom::Built {
            doc,
            built,
            materials,
        } => {
            let mut bodies = vec![];
            for b in fold(doc, built, Upto::Bar).iter() {
                let name = crate::part::body_id_name(doc, b.id).0;
                let version = crate::published::version_of(
                    b.id.0,
                    crate::base::built_key(
                        doc,
                        b,
                        built.get(&b.changed_by).map_or(0, |x| x.fingerprint),
                    ),
                );
                if !main.iter().any(|m| m.version == version) {
                    entries.insert(
                        format!("{name}.bin"),
                        b.shape.shape.to_binary().map_err(|e| e.text())?,
                    );
                    entries.insert(format!("{name}.ids"), ids_json(&b.shape));
                    // a sheet body's flat in this configuration, as the one
                    // showing's is kept: a drawing of it closed lays it out
                    if let Some(flat) = s.flats_as.of(doc, b, &version) {
                        entries.insert(format!("{name}.flat"), Json::of(&*flat).0);
                    }
                }
                bodies.push(cad_files::BodyEntry {
                    id: b.id.0,
                    name,
                    label: s
                        .labels
                        .get(&b.id.0)
                        .cloned()
                        .unwrap_or_else(|| crate::bodies::plain_label(doc, b)),
                    kind: if b.shape.topology.solids > 0 {
                        "solid".into()
                    } else {
                        "surface".into()
                    },
                    version,
                    // its own, or a copy's original's
                    material: crate::bodies::material_as(doc, built, b.id, materials),
                    finish: crate::bodies::looks(doc, built, b.id).1,
                    from: crate::bodies::from_name(doc, built, b).map(|n| n.0),
                });
            }
            if s.features {
                // what differs from the one showing's results
                let differs = |id: ObjectId, b: &cad_model::Built<Built>| {
                    s.built
                        .get(&id)
                        .is_none_or(|m| m.fingerprint != b.fingerprint)
                };
                if built
                    .iter()
                    .any(|(id, b)| b.result.is_ok() && differs(*id, b))
                    && let Some((shapes, index)) = features_kept(built, &differs, most)?
                {
                    entries.insert("features.bin".into(), shapes);
                    entries.insert("features.json".into(), index.0);
                }
            }
            bodies
        }
    };
    Ok(Some(cad_files::ConfigurationResults {
        id: c.id,
        name: c.name.clone(),
        default: false,
        showing: false,
        fingerprint,
        failed: c.failed as u64,
        bodies,
        entries: Some(entries),
        properties: Default::default(),
        numbers: Default::default(),
        // the save's own listing says it (`to_file`)
        display_only: false,
        // what it offers to other parts there
        interface: match &c.from {
            KeptFrom::Built { doc, built, .. } => crate::interface::written(
                &crate::interface::items_as(doc, built, s.data.get("view")),
            ),
            KeptFrom::File { path, .. } => crate::interface::of_file(path, c.id),
        },
        holes: match &c.from {
            KeptFrom::Built { doc, built, .. } => holes_written(doc, built),
            KeptFrom::File { path, .. } => crate::published::holes_of_file(path, c.id),
        },
    }))
}

/// `document.json`: the document's name and its model.
#[derive(Serialize)]
struct DocumentRef<'a> {
    label: &'a str,
    model: &'a Document<Feature>,
}

#[derive(Deserialize)]
struct DocumentFile {
    #[serde(default)]
    label: Option<String>,
    model: Option<Document<Feature>>,
}

/// Where a save goes, or why it cannot (said before anything is taken).
fn target_of(d: &Doc, p: &pdoc::SaveParams) -> Result<PathBuf, cad_protocol::RpcError> {
    let target = match (&p.path, &d.path) {
        (Some(path), _) => path.clone(),
        (None, Some(path)) if !p.copy => path.clone(),
        _ => return Err(refuse(words::IT_HAS_NO_FILE_YET_USE)),
    };
    let ours = target
        .extension()
        .and_then(|x| x.to_str())
        .is_some_and(cad_brand::is_doc_ext);
    if !ours {
        let [part, assembly, drawing, algo, _] = EXTENSIONS;
        return Err(refuse(words::this_engine_saves_part_assembly_drawing(
            algo,
            assembly,
            drawing,
            extension_of(d, &p.data),
            part,
            target
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
        )));
    }
    Ok(target)
}

/// What a save's sections replaced: each name and what it held before
/// (what the save put there is its request's).
type Replaced = Vec<(String, Option<Value>)>;

/// `doc.save`: the snapshot now, the file on a worker, put in place and
/// answered back on the engine's thread.
pub fn save(e: &mut Engine, p: pdoc::SaveParams) -> Reply {
    let features = e.options.save_feature_results;
    let cache = e.options.results_cache.clone();
    let flats = flats_to_save(e, p.doc);
    let d = match e.doc_mut(p.doc) {
        Ok(d) => d,
        Err(err) => return Reply::Now(Err(err)),
    };
    // where it goes first: a save refused changes nothing
    let target = match target_of(d, &p) {
        Ok(t) => t,
        Err(err) => return Reply::Now(Err(err)),
    };
    // an algorithmic part's file is its script alone
    if d.algo {
        return crate::algo::save(d, target, p);
    }
    // a template holds one sketch and nothing more
    if d.template
        && let Some(why) = crate::templates::holds_not(d)
    {
        return Reply::Now(Err(refuse(why)));
    }
    let mut replaced: Replaced = vec![];
    for (name, value) in &p.data {
        let before = if value.is_null() {
            d.data.remove(name)
        } else {
            d.data.insert(name.clone(), value.clone())
        };
        replaced.push((name.clone(), before));
    }
    let stamp = uuid::Uuid::now_v7().to_string();
    let mut snapshot = Snapshot::of(d, stamp.clone(), features);
    snapshot.flats = flats;
    // a new document's uid: Save As, a copy
    if let Some(uid) = &p.uid {
        snapshot.uid = uid.clone();
    }
    // the journal starts again from this save, unless it is a copy (an
    // autosave); a transaction open goes with it, in the history, its
    // changes so far in the file
    let rotate = !p.copy && d.journal.is_some();
    let history = rotate.then(|| d.model.history.clone());
    if rotate {
        d.in_flight.push((stamp, vec![]));
    }
    let doc = p.doc;
    let job: Later = Box::new(move || {
        let staged = stage_snapshot(&snapshot, &target);
        // a copy (an autosave) is opened once if ever
        if staged.is_ok() && !p.copy {
            crate::results_cache::keep_failures(
                cache.as_deref(),
                &snapshot.uid,
                &snapshot.stamp,
                &snapshot.built,
            );
        }
        Box::new(move |e: &mut Engine| {
            finish_save(
                e,
                Finishing {
                    doc,
                    p,
                    target,
                    s: snapshot,
                    history,
                    replaced,
                },
                staged,
            )
        })
    });
    Reply::Later(job)
}

/// Writes `d`, a document no tab holds, as the file at `target`, and answers
/// the save's stamp.
pub(crate) fn write_apart(d: &Doc, target: &Path) -> Result<String, cad_words::Text> {
    let s = Snapshot::of(d, uuid::Uuid::now_v7().to_string(), false);
    stage_snapshot(&s, target)?
        .place()
        .map_err(|why| cad_files::written_not(target, cad_words::Text::verbatim(why)).text())?;
    Ok(s.stamp)
}

/// Makes the file of `s` and writes it beside `target`, to be put in place
/// on the engine's thread (its folder made when it is not there yet).
fn stage_snapshot(s: &Snapshot, target: &Path) -> Result<cad_files::Staged, cad_words::Text> {
    let mut file = to_file(s)?;
    // the files it links kept relative to its folder: its model's and the app's sections hold no absolute path, so a
    // file names no folder of this computer and files copied together find
    // each other. In memory and on the wire they stay absolute;
    // [`from_file`] turns them back
    crate::inside::put_in(&mut file, target, s.inside.as_ref())?;
    if let Some(folder) = target.parent().filter(|f| !f.as_os_str().is_empty()) {
        std::fs::create_dir_all(folder)
            .map_err(|err| cad_files::written_not(target, cad_files::said(err)).text())?;
    }
    cad_files::stage_file(target, &file).map_err(|err| err.text())
}

/// What a save takes back to the engine's thread.
struct Finishing {
    doc: cad_core::ids::DocId,
    p: pdoc::SaveParams,
    target: PathBuf,
    s: Snapshot,
    history: Option<History<Feature>>,
    replaced: Replaced,
}

/// The journal started beside `journal`, to take its place.
pub(crate) fn next_journal(journal: &Path) -> PathBuf {
    journal.with_extension("journal-next")
}

/// Back on the engine's thread, the file written beside its place (or
/// not): the journal that follows it is started beside the journal, the
/// file is put in place, then that journal takes the journal's place, so a
/// crash at any moment leaves a journal recovery can follow (the file's
/// old one, or the next). The document is its file
/// now, unsaved only if it changed since the snapshot.
fn finish_save(
    e: &mut Engine,
    f: Finishing,
    staged: Result<cad_files::Staged, cad_words::Text>,
) -> Answer {
    let Finishing {
        doc,
        p,
        target,
        s,
        history,
        replaced,
    } = f;
    let Some(d) = e.docs.get_mut(&doc) else {
        // closed meanwhile: the file is written all the same
        return staged
            .and_then(|st| {
                st.place().map_err(|why| {
                    cad_files::written_not(&target, cad_words::Text::verbatim(why)).text()
                })
            })
            .map(|_| {
                (
                    json!({"id": doc, "label": s.label, "path": target, "modified": false}),
                    vec![],
                )
            })
            .map_err(refuse);
    };
    let since = d
        .in_flight
        .iter()
        .position(|(stamp, _)| *stamp == s.stamp)
        .map(|at| d.in_flight.remove(at).1);
    let staged = match staged {
        Ok(st) => st,
        Err(why) => {
            restore(d, &p.data, replaced);
            return Err(refuse(why));
        }
    };
    if p.copy {
        if let Err(why) = staged.place() {
            restore(d, &p.data, replaced);
            return Err(refuse(
                cad_files::written_not(&target, cad_words::Text::verbatim(why)).text(),
            ));
        }
        return plain(d.info());
    }
    // the name a Save As gives
    let label = if p.path.is_some() && !p.keep_name {
        target
            .file_stem()
            .map(|x| x.to_string_lossy().into_owned())
            .unwrap_or_else(|| d.label.clone())
    } else {
        d.label.clone()
    };
    let next = match (history, d.journal.as_ref(), since) {
        (Some(history), Some(j), Some(since)) => {
            let mut first = vec![
                Entry::Start {
                    // the uid the file was written with
                    uid: s.uid.clone(),
                    base: Base::Saved {
                        file: target.clone(),
                        stamp: s.stamp.clone(),
                    },
                },
                Entry::History { history },
            ];
            first.extend(since);
            // the name the save gives, after what came since the snapshot,
            // as the document takes it
            if label != d.label {
                first.push(Entry::Note {
                    note: json!({ "label": label }),
                });
            }
            match JournalWriter::create(&next_journal(j.path()), &first) {
                Ok(w) => Some(w),
                Err(err) => {
                    log::warn!("the journal could not start again: {err}");
                    None
                }
            }
        }
        _ => None,
    };
    if let Err(why) = staged.place() {
        if let Some(w) = next {
            let _ = std::fs::remove_file(w.path());
        }
        restore(d, &p.data, replaced);
        return Err(refuse(
            cad_files::written_not(&target, cad_words::Text::verbatim(why)).text(),
        ));
    }
    if let (Some(mut w), Some(j)) = (next, d.journal.as_ref()) {
        let journal = j.path().to_owned();
        match w.move_to(&journal) {
            Ok(()) => d.journal = Some(w),
            // left beside it, where recovery looks first
            Err(err) => log::warn!("the journal could not start again: {err}"),
        }
    }
    d.label = label;
    // the configurations the save carried over unread are in this file now
    if s.configurations
        .iter()
        .any(|c| matches!(c.from, KeptFrom::File { .. }))
    {
        let carried: Vec<u64> = cad_files::read_configurations(&target)
            .map(|(_, list)| {
                list.iter()
                    .filter(|c| !c.showing && !c.fingerprint.is_empty())
                    .map(|c| c.id)
                    .collect()
            })
            .unwrap_or_default();
        crate::configurations::saved(d, &target, &s.stamp, &carried);
    }
    // what an open of the save before kept is for nobody now, where this
    // save replaced it: a Save As leaves it to be opened
    if d.path.as_ref() == Some(&target) {
        crate::results_cache::forget(
            e.options.results_cache.as_deref(),
            &d.uid,
            d.stamp.as_deref(),
        );
    }
    // the document is the file it wrote, its uid too
    d.uid = s.uid;
    d.path = Some(target);
    d.stamp = Some(s.stamp.clone());
    d.modified = d.model.doc != *s.doc;
    if s.session.is_some() && s.session == d.session() {
        d.saved_in_session = true;
    }
    plain(d.info())
}

/// Puts back the sections a save that failed replaced (`set` is what it
/// put there, null taken out), where nothing has changed them since: a
/// request refused changes nothing.
fn restore(d: &mut Doc, set: &BTreeMap<String, Value>, replaced: Replaced) {
    for (name, before) in replaced {
        let Some(put) = set.get(&name) else {
            continue;
        };
        let still = match d.data.get(&name) {
            Some(now) => now == put,
            None => put.is_null(),
        };
        if still {
            match before {
                Some(v) => d.data.insert(name, v),
                None => d.data.remove(&name),
            };
        }
    }
}

/// The features' results a `features.bin` and its `features.json` hold:
/// each object's, with the fingerprint it was built for. Every cached shape
/// named again from its ids, in parallel; each is described when first
/// read (`cad_topo::Described`), the bodies at the bar as the part
/// opens (`describe_bar`).
pub(crate) fn read_features(
    bytes: &[u8],
    index: &Json,
) -> Result<Vec<(ObjectId, u128, Built)>, cad_words::Text> {
    let mut out = vec![];
    {
        // the shapes and the index side by side, each a good part of an open
        let (shapes, index) = rayon::join(
            || {
                let compound =
                    Shape::from_binary(bytes).map_err(|e| words::its_shapes_are_damaged_e(&e))?;
                compound.children().map_err(|e| e.text())
            },
            || {
                serde_json::from_slice::<Vec<Cached>>(&index.0)
                    .map_err(|e| words::its_index_is_damaged_e(&e))
            },
        );
        let (shapes, index) = (shapes?, index?);
        // each shape named, its ids read, in parallel; one written once for
        // two entries is named once
        let named_all: Vec<Option<Result<NamedShape, cad_words::Text>>> = index
            .par_iter()
            .map(|c| {
                let ids = c.ids?;
                Some(
                    serde_json::from_str::<Ids>(ids.get())
                        .map_err(|e| words::its_index_is_damaged_e(&e))
                        .and_then(|ids| {
                            let shape = shapes.get(c.child as usize).cloned().ok_or_else(|| {
                                cad_words::Text::from(words::A_SHAPE_IT_NAMES_IS_MISSING)
                            })?;
                            named(shape, ids)
                        }),
                )
            })
            .collect();
        let take = |k: usize| -> Result<NamedShape, cad_words::Text> {
            let at = match index[k].same_as {
                Some(other) => other as usize,
                None => k,
            };
            match named_all.get(at) {
                Some(Some(Ok(n))) => Ok(n.clone()),
                Some(Some(Err(e))) => Err(e.clone()),
                _ => Err(words::ITS_INDEX_IS_DAMAGED.into()),
            }
        };
        let mut by_object: BTreeMap<ObjectId, Vec<usize>> = BTreeMap::new();
        for (k, c) in index.iter().enumerate() {
            by_object.entry(c.object).or_default().push(k);
        }
        for (object, entries) in by_object {
            let first = &index[entries[0]];
            let fingerprint = u128::from_str_radix(&first.fingerprint, 16)
                .map_err(|_| cad_words::Text::from(words::ITS_INDEX_IS_DAMAGED))?;
            let built = match first.role.as_str() {
                "empty" => Built::Sketch {
                    wires: None,
                    placed: first.placed.clone().map(Arc::new),
                },
                "wires" => Built::Sketch {
                    wires: Some(take(entries[0])?),
                    placed: first.placed.clone().map(Arc::new),
                },
                "datum" => Built::Datum(Arc::new(
                    first
                        .datum
                        .clone()
                        .ok_or(words::A_REFERENCE_PLANE_AXIS_OR_POINT)?,
                )),
                _ => {
                    let mut bodies = vec![];
                    let mut tool = None;
                    for &k in &entries {
                        let c = &index[k];
                        match c.role.as_str() {
                            "body" => bodies.push(Body {
                                id: c.body.ok_or(words::A_BODY_WITHOUT_ITS_ID)?,
                                changed_by: c
                                    .changed_by
                                    .ok_or(words::A_BODY_WITHOUT_ITS_FEATURE)?,
                                from: c.from,
                                shape: take(k)?,
                                sheet: c.sheet.clone().map(Arc::new),
                            }),
                            "tool" => tool = Some(take(k)?),
                            "none" | "piece" => {}
                            _ => return Err(words::ITS_INDEX_IS_DAMAGED.into()),
                        }
                    }
                    // a Cut's pieces, each from the entry its record names
                    let pieces = match &index[entries[0]].pieces {
                        Some(r) => {
                            let mut list = vec![];
                            for x in &r.list {
                                let k = *entries
                                    .get(x.entry as usize)
                                    .ok_or(words::A_PIECE_IT_NAMES_IS_MISSING)?;
                                list.push(cad_features::CutPiece {
                                    source: x.source,
                                    body: x.body,
                                    id: x.id,
                                    key: x.key,
                                    points: x.points.clone(),
                                    shape: take(k)?,
                                });
                            }
                            Some(Arc::new(cad_features::Pieces {
                                sources: r.sources.clone(),
                                list,
                                lost: r.lost.clone(),
                                by: None,
                            }))
                        }
                        None => None,
                    };
                    Built::Solid {
                        bodies: Bodies(bodies),
                        tool,
                        verdicts: vec![],
                        refs: index[entries[0]].refs.clone().unwrap_or_default(),
                        regions: None,
                        gaps: index[entries[0]].gaps.clone().unwrap_or_default(),
                        pieces,
                        met: vec![],
                    }
                }
            };
            out.push((object, fingerprint, built));
        }
    }
    Ok(out)
}

/// A document from a file's contents, as it was saved: nothing rebuilt.
/// Every cached shape named again from its ids, in parallel, and described
/// when first read ([`read_features`]).
pub fn from_file(
    id: cad_core::ids::DocId,
    file: CadFile,
    path: &Path,
) -> Result<Doc, cad_words::Text> {
    from_file_with(id, file, path, None, &BTreeMap::new())
}

/// [`from_file`], what an older version used as it was then
/// (`cad_files::as_it_was`): for looking at it or using
/// it. A merge reads the file as it lies, its links the branch's.
pub fn from_version(
    id: cad_core::ids::DocId,
    file: CadFile,
    path: &Path,
) -> Result<Doc, cad_words::Text> {
    from_file_with(id, file, path, None, &as_it_was(path))
}

/// Where the files named by the one at `path` are as it had them.
fn as_it_was(path: &Path) -> BTreeMap<PathBuf, PathBuf> {
    let folder = crate::export::absolute(path.parent().unwrap_or(Path::new("")));
    cad_files::as_it_was::moved(&folder)
}

/// [`from_file`], an assembly's own parts going where they lay before its
/// engine stopped (`inside`, `doc.open`'s).
fn from_file_with(
    id: cad_core::ids::DocId,
    mut file: CadFile,
    path: &Path,
    inside: Option<PathBuf>,
    was: &BTreeMap<PathBuf, PathBuf>,
) -> Result<Doc, cad_words::Text> {
    // the files it links, kept relative to its folder, found from where it
    // is now: a folder moved or copied whole finds its own
    let folder = crate::export::absolute(path.parent().unwrap_or(Path::new("")));
    let own = crate::inside::take_out(&mut file, &folder, inside, was)?;
    let mut document: Value = file
        .document
        .parse()
        .map_err(|e| words::its_part_is_damaged_e(&e))?;
    crate::inside::read_in(&mut document, &folder, own.as_ref(), was);
    let read: DocumentFile =
        serde_json::from_value(document).map_err(|e| words::its_part_is_damaged_e(&e))?;
    let label = read
        .label
        .or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "Part".into());
    let model = read.model.ok_or(words::IT_HOLDS_NO_PART)?;
    let mut d = Doc::new(id, &label);
    d.uid = file.meta.uid.clone();
    if file.meta.kind == "assembly" {
        d.assembly = Some(crate::assembly::State::default());
    }
    // a sketch entity template: a part of one sketch
    d.template = file.meta.kind == TEMPLATE_KIND;
    // an algorithmic part: its script kept as text beside its document
    d.algo = file.meta.kind == ALGO_KIND;
    d.stamp = (!file.meta.stamp.is_empty()).then(|| file.meta.stamp.clone());
    // a file from before bodies' roles kept checks that
    // numbered every solid: they are found again as for one that kept none
    d.checks_unkept.store(
        (file.body_checks.is_none() || file.roles.is_none()) && file.meta.kind == "part",
        std::sync::atomic::Ordering::Relaxed,
    );
    d.built_by = file.meta.geometry;
    d.path = Some(path.to_owned());
    d.data = file.app.clone();
    for section in d.data.values_mut() {
        crate::inside::read_in(section, &folder, own.as_ref(), was);
    }
    d.inside = own;
    d.model = Model::of(model);
    if let Some(script) = file.script.as_ref().filter(|_| d.algo) {
        d.model
            .outside(|m| m.set_attr(crate::algo::SCRIPT, Some(Value::String(script.clone()))));
    }
    // a Velar saved while a tool previewed it was solved coarse: it opens
    // solved in full, as the kernel's open settles it,
    // outside the undo history; its saved shape, of the preview's
    // fingerprint, is not taken
    d.model.outside(crate::surfaces::settle);
    // a file from before each bound object kept what its configurations
    // are worked out from: as it shows now
    d.model.outside(|m| m.adopt_bases(false));
    // a file from before a model kept its part number and description: as its PDM section kept them
    crate::properties::adopt_from_sections(&mut d.model, &d.data);
    for (hash, bytes) in &file.files {
        d.imports.insert(hash.clone(), bytes.clone().into());
    }
    // a file whose pieces were numbered: its bodies keep
    // the ids it has them by
    let numbered = file
        .meta
        .geometry
        .is_none_or(|g| g <= cad_features::saved_ids::NUMBERED_UNTIL);
    if let Some((bytes, index)) = &file.features {
        for (object, fingerprint, built) in read_features(bytes, index)? {
            let Some(o) = d.model.doc.get(object) else {
                return Err(words::ITS_SHAPES_NAME_AN_OBJECT_IT.into());
            };
            use cad_features::saved_ids;
            let ids = (numbered && !o.attrs.contains_key(saved_ids::SAVED_IDS))
                .then(|| saved_ids::adopt(&d.model.doc, o, &built))
                .flatten();
            if let Some(ids) = ids {
                d.model.outside(|m| {
                    let _ = m.set(object, |o| {
                        o.attrs.insert(saved_ids::SAVED_IDS.into(), ids);
                    });
                });
            }
            d.results.insert(object, fingerprint, Arc::new(built));
        }
    }
    // built by an older geometry engine: what of it is built again keeps the
    // ids of its bodies by where they are
    let old = |g: u32| g < cad_features::GEOMETRY_ENGINE;
    d.upgrade =
        (file.features.is_some() && file.meta.geometry.is_none_or(old)).then(Default::default);
    // each configuration that was not showing, as the file keeps it: its
    // status now, its results read when it is shown or used
    for c in file.configurations.iter().filter(|c| !c.showing) {
        // one the file did not keep has no fingerprint
        let Ok(fingerprint) = u128::from_str_radix(&c.fingerprint, 16) else {
            continue;
        };
        d.built.insert(
            cad_core::ids::ConfigurationId(c.id),
            crate::configurations::Kept {
                fingerprint,
                failed: c.failed as usize,
                stored: crate::configurations::Stored::File {
                    path: path.to_owned(),
                    stamp: file.meta.stamp.clone(),
                    bodies: Arc::new(c.bodies.clone()),
                },
            },
        );
    }
    Ok(d)
}

/// Reads `path` for opening, or why not: one of the engine's files by what
/// it holds, never by its extension (a part named `.voladraw` is the part
/// it is; anything else is refused as not one, cad-files' words).
fn read(path: &Path) -> Result<CadFile, cad_protocol::RpcError> {
    cad_files::read(path).map_err(|err| refuse(err.text()))
}

/// The name a file gives itself in its `file` section (`{"name"}`), none
/// when empty: the app writes it where the name is not the file's.
pub(crate) fn own_name(data: &BTreeMap<String, Value>) -> Option<String> {
    data.get("file")?
        .get("name")?
        .as_str()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
}

/// Whether two paths are one file: the same once links and `..` are
/// followed, else the same as written.
fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

pub fn open(e: &mut Engine, p: pdoc::OpenParams) -> Answer {
    let file_of = p
        .recovered
        .as_ref()
        .map_or(Some(p.path.clone()), |r| r.file.clone());
    if let Some(file) = &file_of
        && let Some(d) = e
            .docs
            .values()
            .find(|d| d.path.as_deref().is_some_and(|at| same_file(at, file)))
    {
        return plain(d.info());
    }
    // an algorithmic part's file is its script alone: a
    // file of text opens as one, whatever it is named
    if let Some(text) = cad_files::script_text(&p.path).map_err(|err| refuse(err.text()))? {
        return crate::algo::open(e, p, text, false);
    }
    // a part of FreeCAD's: made again with our features, in no file yet
    if p.recovered.is_none() && cad_fcstd::is_one(&p.path) {
        return crate::fcstd::open_file(e, &p.path);
    }
    let file = read(&p.path)?;
    // one saved before as a package: its script, saved as a script next
    if file.meta.kind == ALGO_KIND {
        let text = file.script.clone().unwrap_or_default();
        return crate::algo::open(e, p, text, true);
    }
    let id = e.new_id();
    let name = p
        .path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut d = from_file_with(id, file, &p.path, p.inside, &as_it_was(&p.path))
        .map_err(|why| refuse(words::name_could_not_be_read_why(&name, why)))?;
    if let Some(r) = p.recovered {
        d.path = r.file;
        d.label = r.label;
    } else if let Some(name) = own_name(&d.data) {
        // a file that names itself keeps that name: the PDM's
        // `item.vola`, its name its title
        d.label = name;
    } else if let Some(stem) = p.path.file_stem() {
        // a file takes its own name, as a document is its file
        d.label = stem.to_string_lossy().into_owned();
    }
    let stamp = d.stamp.clone().unwrap_or_default();
    e.adopt(
        &mut d,
        Base::Saved {
            file: p.path.clone(),
            stamp,
        },
    );
    // an assembly's parts found: read from their files, or open here
    if d.assembly.is_some() {
        crate::assembly::load_parts(&e.docs, &crate::algo::Reads::of(e), &mut d);
    }
    // what the file does not keep (why a feature failed) and what an open of
    // this save built before, where its file's results are of other rules,
    // come back from where they were kept; the rest is as
    // saved, and what this one builds is kept there
    let cancel = e.cancel.clone();
    let cache = e.options.results_cache.clone();
    crate::results_cache::warm(cache.as_deref(), &mut d);
    // an algorithmic part whose features older functions made: its script
    // run again
    if d.algo {
        crate::algo::settle(&mut d, &cancel);
    }
    // asked to answer first: what is out of date waits for
    // `doc.rebuild`, the part showing its saved shapes meanwhile
    if p.rebuild_later && d.assembly.is_none() {
        let due = cad_model::out_of_date(&d.model.doc, &d.results);
        if !due.is_empty() {
            d.saved_results = !d.results.built.is_empty();
            d.due = Some(due);
            describe_bar(&d);
            let info = d.info();
            e.docs.insert(id, d);
            return plain(info);
        }
    }
    let started = std::time::Instant::now();
    let report = d.rebuild(&cancel);
    crate::results_cache::keep(
        cache.as_deref(),
        e.options.results_cache_budget,
        &d,
        &report,
        started.elapsed(),
    );
    crate::assembly::settle(&mut d);
    describe_bar(&d);
    let info = d.info();
    e.docs.insert(id, d);
    plain(info)
}

/// What a part opened with its rebuild later takes before `doc.rebuild`
/// has built it: a look at it, as saved, and its close; and
/// what it gives an assembly or a drawing that uses it, as they would have
/// read it from its file, told again once it is built (refused, they showed an error for nothing anybody did
/// wrong).
const WHILE_DUE: &[&str] = &[
    pdoc::TREE,
    pdoc::DATA,
    pdoc::LIST,
    pdoc::CLOSE,
    pdoc::REBUILD,
    cad_protocol::methods::shape::TESSELLATE,
    cad_protocol::methods::sketch::STATES,
    cad_protocol::methods::part::RESULT,
];

/// Why `method` is refused for a part that must still build what its open
/// left for `doc.rebuild`; none when it is taken.
pub fn due_refuses(e: &Engine, method: &str, p: &Value) -> Option<cad_protocol::RpcError> {
    if WHILE_DUE.contains(&method) {
        return None;
    }
    let id: cad_core::ids::DocId = serde_json::from_value(p.get("doc")?.clone()).ok()?;
    let d = e.docs.get(&id)?;
    d.due.as_ref()?;
    Some(refuse(words::label_must_finish_rebuilding_first(&d.label)))
}

/// `doc.rebuild`: what a part opened with its rebuild
/// later must build, built, each object said in `doc.progress` events as it
/// goes; kept in the results cache as an open's rebuild is. Stopped, what
/// it did not reach is still due.
pub fn rebuild(e: &mut Engine, p: pdoc::DocParams) -> Answer {
    use std::time::{Duration, Instant};
    let cancel = e.cancel.clone();
    let events = e.events.clone();
    let cache = e.options.results_cache.clone();
    let budget = e.options.results_cache_budget;
    let doc = p.doc;
    let d = e.doc_mut(p.doc)?;
    let started = Instant::now();
    // said at once, as the app shows the rebuild from the start
    let report = match &events {
        Some(events) => {
            let model = d.model.doc.clone();
            crate::doc::reporting(events, doc, &model, Duration::ZERO, |w| {
                d.rebuild_watched(&cancel, false, Some(w))
            })
        }
        None => d.rebuild(&cancel),
    };
    let was_due = d.due.take().is_some();
    if report.cancelled {
        d.due = Some(report.unreached.clone());
    } else if was_due {
        crate::results_cache::keep(cache.as_deref(), budget, d, &report, started.elapsed());
    }
    describe_bar(d);
    let tree = crate::tree::tree(d);
    if let Some(d) = e.docs.get(&doc) {
        e.meshes.settle(d);
    }
    plain(tree)
}

/// The bodies at the bar described, side by side: the tree, the view's
/// mesh and nearly every request after an open read them, where the other
/// results a file keeps are described when first read
/// (`cad_topo::Described`).
pub(crate) fn describe_bar(d: &Doc) {
    if d.assembly.is_some() {
        return;
    }
    d.bodies(Upto::Bar).0.par_iter().for_each(|b| {
        let _ = b.shape.topology.solids;
    });
}

/// The document a journal leaves: its last save (or a new part) with the
/// history it carries and every change after, replayed (an engine
/// started again after a crash reopens its tab's document at the step it
/// was at). The journal goes on from there.
///
/// A save starts the journal that follows its file beside the journal
/// before it puts the file in place: found there, and following the file
/// that is there, it is the newer, and takes the journal's place (a crash
/// in the middle of a save); one that does not follow
/// its file is the leftover of a save that never put it in place.
pub fn recover(e: &mut Engine, journal: &Path) -> Result<cad_core::ids::DocId, cad_words::Text> {
    let next = next_journal(journal);
    if next.is_file() {
        match recover_from(e, &next, journal) {
            Ok(id) => {
                let _ = std::fs::remove_file(&next);
                return Ok(id);
            }
            Err(_) => {
                let _ = std::fs::remove_file(&next);
            }
        }
    }
    recover_from(e, journal, journal)
}

/// Whether a journal's base is a snapshot beside it (`algo::base_of`), no file
/// of the user's.
fn is_snapshot(base: &Base) -> bool {
    matches!(base, Base::Saved { file, .. } if file.extension().is_some_and(|x| x == "base"))
}

/// The document the journal at `read` leaves, its journal going on at
/// `journal`.
fn recover_from(
    e: &mut Engine,
    read: &Path,
    journal: &Path,
) -> Result<cad_core::ids::DocId, cad_words::Text> {
    let j: Journal<Feature> = Journal::read(read).map_err(|e| e.text())?;
    let (uid, base) = j
        .start()
        .ok_or(words::THE_JOURNAL_STARTS_WITH_NO_DOCUMENT)?;
    let (uid, base) = (uid.to_owned(), base.clone());
    let id = e.new_id();
    let mut d = match &base {
        Base::New {
            label,
            kind,
            content,
        } => {
            // a new template is made again as `doc.new` made it
            let mut d = if kind == "template" {
                let copy = content
                    .clone()
                    .and_then(|c| serde_json::from_value(c).ok())
                    .unwrap_or_default();
                crate::templates::doc_of(id, label, &copy).map_err(|e| e.shown())?
            } else {
                Doc::new(id, label)
            };
            d.uid = uid.clone();
            if kind == "assembly" {
                d.assembly = Some(crate::assembly::State::default());
            }
            d.algo = kind == ALGO_KIND;
            d
        }
        Base::Saved { file, stamp } => {
            let f = cad_files::read(file).map_err(|e| e.text())?;
            if f.meta.stamp != *stamp {
                return Err(words::file_was_saved_again_since_its(&file.display()));
            }
            from_version(id, f, file)?
        }
    };
    let model = std::mem::replace(&mut d.model, Model::new());
    d.model = cad_model::journal::recover(model, &j).map_err(|e| e.text())?;
    // the copies of files its Imports took since its base, kept beside
    // the journal
    crate::import::recover_files(&d, journal);
    // a part another program's file was made into has its base there too, and
    // no file until it is saved
    if !d.algo && is_snapshot(&base) {
        d.path = None;
    }
    for note in j.notes() {
        if let Some(label) = note.get("label").and_then(Value::as_str) {
            d.label = label.to_owned();
        }
        if let Some(file) = note.get("file").and_then(Value::as_str) {
            d.path = Some(PathBuf::from(file));
        }
    }
    d.modified = !matches!(base, Base::Saved { .. })
        || j.entries.iter().any(|x| matches!(x, Entry::Record { .. }));
    // an algorithmic part's base is a snapshot beside its journal: unsaved
    // is its script unlike its file's
    if d.algo {
        crate::algo::recovered(&mut d);
    }
    // the journal goes on: what was whole of it, written again
    let mut entries = j.entries;
    // a transaction a save was made in, open when the engine went: its
    // work is kept, one step, as the file it was saved in keeps it (the
    // app's session did not outlive the engine)
    if d.model.is_open() {
        // a Velar the preview solved coarse, in full
        crate::surfaces::settle(&mut d.model);
        d.model.commit().map_err(|e| e.text())?;
        entries.extend(
            d.model
                .take_records()
                .into_iter()
                .map(|record| Entry::Record { record }),
        );
    }
    d.journal = Some(
        JournalWriter::create(journal, &entries)
            .map_err(|e| cad_words::Text::verbatim(e.to_string()))?,
    );
    d.pool = e.pool.clone();
    d.events = e.events.clone();
    d.model.set_budget(e.options.undo_budget);
    d.model.take_records();
    d.results.keep = e.options.results_kept;
    if d.assembly.is_some() {
        crate::assembly::load_parts(&e.docs, &crate::algo::Reads::of(e), &mut d);
    }
    let cancel = e.cancel.clone();
    d.rebuild(&cancel);
    crate::assembly::settle(&mut d);
    e.docs.insert(id, d);
    Ok(id)
}

/// The journal's file for document `doc` of the engine started with
/// `engine` (its nonce), in the engine's folder: named for the document's
/// uid, made a plain name whatever the file said, and
/// for the engine and the document, as two documents can have one uid (a
/// file and a copy of it open together).
pub(crate) fn journal_path(
    dir: &Path,
    uid: &str,
    engine: u64,
    doc: cad_core::ids::DocId,
) -> PathBuf {
    let plain: String = uid
        .chars()
        .take(64)
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    dir.join(format!("{plain}-{engine:016x}-{}.journal", doc.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn call(e: &mut Engine, method: &str, params: Value) -> Value {
        e.handle(method, params)
            .unwrap_or_else(|err| panic!("{method}: {err:?}"))
            .0
    }

    /// What a save writes of `doc`, features' results of more than `most`
    /// bytes left out: a second save's, as the first puts the bodies in one
    /// compound with the features' results and OCCT marks them so, a bit of
    /// each shape written from then on.
    fn file_of(e: &Engine, doc: &Value, most: u64) -> CadFile {
        let d = e.docs.values().find(|d| json!(d.id) == *doc).unwrap();
        let s = Snapshot::of(d, "stamp".into(), true);
        to_file_within(&s, u64::MAX).unwrap();
        to_file_within(&s, most).unwrap()
    }

    /// Each body of the configuration showing: its lasting id, its version,
    /// and hashes of its shape and its element ids.
    fn bodies(f: &CadFile) -> Vec<(u64, String, u64, u64)> {
        let hash = xxhash_rust::xxh3::xxh3_64;
        let of = |b: &BodyResult| (b.id, b.version.clone(), hash(&b.shape), hash(&b.ids.0));
        f.results.iter().map(of).collect()
    }

    /// A part whose features' results are more than a file holds saves
    /// without them, in every configuration, and loses nothing: opened it builds again, body for body and element
    /// id for element id as it was, and so does its other configuration.
    #[test]
    fn a_part_of_too_many_results_saves_without_them() {
        let mut e = Engine::new(0);
        let doc = call(&mut e, "doc.new", json!({"label": "Big", "part": true}))["id"].clone();
        call(
            &mut e,
            "variable.set",
            json!({"doc": doc, "name": "t", "expression": "5"}),
        );
        let sketch = call(
            &mut e,
            "sketch.create",
            json!({"doc": doc, "support": {"on": "base_plane", "plane": "XY"}}),
        )["sketch"]
            .clone();
        let c = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
        let ops: Vec<Value> = (0..4)
            .map(|i| {
                json!({"op": "add_geometry",
                       "geometry": {"type": "line", "start": c[i], "end": c[(i + 1) % 4]}})
            })
            .collect();
        call(
            &mut e,
            "sketch.apply",
            json!({"doc": doc, "sketch": sketch, "name": "Draw", "ops": ops}),
        );
        let extrude = json!({"tool": "feature.extrude", "version": 1,
            "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": 5.0},
            "options": {"end": "blind", "operation": "add"}});
        let made = call(
            &mut e,
            "feature.create",
            json!({"doc": doc, "call": extrude.clone()}),
        );
        call(
            &mut e,
            "feature.update",
            json!({"doc": doc, "feature": made["feature"], "call": extrude,
                   "expressions": {"distance": "=t"}}),
        );
        let t = call(
            &mut e,
            "configuration.add",
            json!({"doc": doc, "name": "Thick"}),
        );
        let ids: Vec<Value> = t["part"]["configurations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["id"].clone())
            .collect();
        call(
            &mut e,
            "configuration.set_value",
            json!({"doc": doc, "id": ids[1], "variable": "t", "expression": "8"}),
        );
        let whole = file_of(&e, &doc, u64::MAX);
        let size = whole.features.as_ref().unwrap().0.len() as u64;
        assert_eq!(whole.configurations.len(), 2);
        let thick = bodies(&whole);
        call(
            &mut e,
            "configuration.show",
            json!({"doc": doc, "id": ids[0]}),
        );
        let default = bodies(&file_of(&e, &doc, u64::MAX));
        assert_ne!(thick, default);
        call(
            &mut e,
            "configuration.show",
            json!({"doc": doc, "id": ids[1]}),
        );

        // the limit is the largest kept, both ways
        assert!(file_of(&e, &doc, size.max(1 << 20)).features.is_some());
        let slim = file_of(&e, &doc, 1);
        assert!(slim.features.is_none());
        for c in &slim.configurations {
            let kept = c.entries.iter().flatten();
            assert!(!kept.into_iter().any(|(n, _)| n.starts_with("features")));
        }
        assert_eq!(bodies(&slim), thick, "every body kept");

        let path = std::env::temp_dir().join(format!("cad-slim-{}.vola", std::process::id()));
        cad_files::write(&path, &slim).unwrap();
        let mut e = Engine::new(0);
        let doc = call(&mut e, "doc.open", json!({"path": path}))["id"].clone();
        call(&mut e, "doc.recompute", json!({"doc": doc}));
        assert_eq!(bodies(&file_of(&e, &doc, u64::MAX)), thick);
        call(
            &mut e,
            "configuration.show",
            json!({"doc": doc, "id": ids[0]}),
        );
        assert_eq!(bodies(&file_of(&e, &doc, u64::MAX)), default);
        let _ = std::fs::remove_file(path);
    }
}
