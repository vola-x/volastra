//! The Import feature on the engine: `feature.create`, `update` and `get`
//! of an Import, what it reports as it reads (`feature.progress`), Update
//! from File, and what the rest of the engine asks of an Import: its
//! rows' bodies, its bodies' names, its unticked bodies shown faint, the
//! card of a feature whose body it no longer makes or whose reference the
//! updated file did not have.
//!
//! The part
//! keeps a copy of the file by hash (`Doc::imports`, saved in the
//! `.vola`); the Import's table gives each body the file holds a serial,
//! its body's id, for as long as the Import has it; a re-read (an option
//! changed, Update from File) pairs the bodies read with the table's, by
//! the file's name for each, else by its shape, so a body found again
//! keeps its id; and every later feature's reference to one of its bodies
//! is found again by geometry (`cad_features::rematch`) and pointed at
//! what was found, or made a reference that finds nothing, its feature
//! failing with the card the kernel shows ("a reference is gone").
//! Nothing is pointed at another element by guess.

use crate::doc::Doc;
use crate::{Answer, Engine, fail, plain, refuse};
use cad_core::document::FeatureBody;
use cad_core::ids::{DocId, ObjectName};
use cad_features::import::{
    FileRef, Import, ImportBody, ImportSet, LostRef, Read, ReadKey, stem_of, table_of,
};
use cad_features::rematch::{BodyIndex, BodySig, find};
use cad_features::step::ReadError;
use cad_features::{Body, Built, Feature, Target, import_body, maker_of};
use cad_model::ObjectId;
use cad_occt::Cancel;
use cad_protocol::envelope::{AttachmentMeta, ErrorCode};
use cad_protocol::methods::{events, feature as pf};
use cad_topo::{IdHasher, Kind, NamedShape, Reference};
use cad_words::engine::import as words;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Bodies meshed together while an Import reports (the kernel's
/// `MESH_BATCH`): enough for every core, few enough that the first show
/// soon.
const MESH_BATCH: usize = 32;

/// What names a document's next new imported body (`body_names` over the
/// names its Imports' bodies hold).
fn names_of(d: &Doc) -> impl FnMut() -> String + use<> {
    let taken: Vec<String> = d
        .model
        .doc
        .objects()
        .filter_map(|o| match &o.data {
            Feature::Import(x) => Some(x.bodies.iter().map(|b| b.name.clone()).collect::<Vec<_>>()),
            _ => None,
        })
        .flatten()
        .collect();
    cad_features::import::body_names(taken)
}

/// The Import feature `id` is, if it is one.
pub(crate) fn import_of(d: &Doc, id: ObjectId) -> Option<&Import> {
    match d.model.doc.get(id).map(|o| &o.data) {
        Some(Feature::Import(x)) => Some(x),
        _ => None,
    }
}

/// What each body read (`serials`, in the file's order) was in the part it
/// came from: its material there, the mass typed there (`masses`, by its id
/// there) and the finish it shows there (`finishes`, by its id there, else
/// its own). Nothing for a STEP file's or a script's.
fn brought_in(
    serials: &[u32],
    read: &Read,
    masses: &BTreeMap<u64, cad_core::mass::MassOverride>,
    finishes: &BTreeMap<u64, Option<String>>,
) -> Vec<(u32, crate::bodies::BroughtIn)> {
    serials
        .iter()
        .zip(&read.found.bodies)
        .map(|(serial, f)| {
            let b = crate::bodies::BroughtIn {
                material: f.material.clone(),
                mass: f.source.and_then(|id| masses.get(&id).copied()),
                finish: match f.source.and_then(|id| finishes.get(&id)) {
                    Some(shown) => shown.clone(),
                    None => f.finish.clone(),
                },
            };
            (*serial, b)
        })
        .filter(|(_, b)| b.material.is_some() || b.mass.is_some() || b.finish.is_some())
        .collect()
}

/// Whether an object is an Import.
pub(crate) fn is_import(d: &Doc, id: ObjectId) -> bool {
    import_of(d, id).is_some()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A file asked for that is not there, as the kernel says it
/// (`errors.not_there`).
fn not_there(path: &Path) -> cad_protocol::RpcError {
    if path.as_os_str().is_empty() {
        return refuse(words::CHOOSE_A_FILE_FIRST);
    }
    let mut e = refuse(words::path_is_not_there_any_more(file_name(path)));
    e.data = Some(json!({ "missing": path }));
    e
}

/// The file at `path`, whole, for the part to keep a copy of. One larger
/// than a part's file can keep is refused here, before it is read: taken, the part it went into could not be saved. A
/// part's own file goes in as its bodies alone, so its size says nothing.
fn read_whole(path: &Path, most: u64) -> Result<Vec<u8>, cad_protocol::RpcError> {
    use std::io::Read as _;
    let gone = |_| not_there(path);
    let mut f = std::fs::File::open(path).map_err(gone)?;
    let size = f.metadata().map_err(gone)?.len();
    let mut bytes = vec![];
    f.by_ref().take(4).read_to_end(&mut bytes).map_err(gone)?;
    if size > most && !cad_features::import::is_cad(&bytes) {
        return Err(refuse(words::path_is_over_2_gb(file_name(path))));
    }
    bytes.reserve_exact(size.saturating_sub(4) as usize);
    f.read_to_end(&mut bytes).map_err(gone)?;
    Ok(bytes)
}

/// The protocol's word for a read that gave no bodies.
fn read_error(e: ReadError) -> cad_protocol::RpcError {
    match e {
        ReadError::Stopped => fail(ErrorCode::Stopped, cad_words::engine::lib::STOPPED),
        ReadError::NotStep { message, raw } => {
            let mut err = refuse(message);
            err.data = Some(json!({ "raw": raw }));
            err
        }
        ReadError::Empty(m) => refuse(m),
    }
}

/// What a request that reports says, as `feature.progress` events.
struct Reporter {
    doc: DocId,
    events: Option<crate::Events>,
}

impl Reporter {
    fn of(e: &Engine, doc: DocId, asked: bool) -> Reporter {
        Reporter {
            doc,
            events: e.events.clone().filter(|_| asked),
        }
    }

    fn on(&self) -> bool {
        self.events.is_some()
    }

    fn emit(&self, p: events::FeatureProgress, attachments: Vec<(AttachmentMeta, Vec<u8>)>) {
        if let Some(sink) = &self.events {
            sink(events::FEATURE_PROGRESS, json!(p), attachments);
        }
    }

    fn blank(&self, phase: events::ProgressPhase) -> events::FeatureProgress {
        events::FeatureProgress {
            doc: self.doc,
            phase,
            fraction: None,
            done: None,
            total: None,
            body: None,
            mesh: None,
        }
    }
}

/// The copy read (kept, else read now), saying how far the read is: the
/// read's own fraction as nine tenths of the bar, at most every percent,
/// as the kernel's `_Heard` passes FreeCAD's on.
fn read_reporting(
    d: &Doc,
    key: &ReadKey,
    name: &str,
    cancel: &Cancel,
    r: &Reporter,
) -> Result<Arc<Read>, cad_protocol::RpcError> {
    if !r.on() {
        return d.imports.read(key, name, cancel, None).map_err(read_error);
    }
    r.emit(r.blank(events::ProgressPhase::Reading), vec![]);
    let mut last = -1.0f64;
    let mut heard = |f: f64| {
        let f = 0.9 * f.clamp(0.0, 1.0);
        if f - last >= 0.01 || (f >= 1.0 && last < 1.0) {
            last = f;
            r.emit(
                events::FeatureProgress {
                    fraction: Some(f),
                    ..r.blank(events::ProgressPhase::Reading)
                },
                vec![],
            );
        }
    };
    d.imports
        .read(key, name, cancel, Some(&mut heard))
        .map_err(read_error)
}

/// A file's copy taken into the document, beside its journal too (so an
/// engine that stops recovers the Import with it).
pub(crate) fn keep_file(d: &Doc, bytes: Vec<u8>) -> String {
    let hash = d.imports.attach(bytes);
    if let (Some(j), Some(b)) = (d.journal_file(), d.imports.bytes(&hash)) {
        let dir = files_beside(j);
        let path = dir.join(&hash);
        if !path.is_file() && std::fs::create_dir_all(&dir).is_ok() {
            let _ = cad_files::write_bytes(&path, &b);
        }
    }
    hash
}

/// An Import of `shape` alone, which the part keeps a copy of as it keeps a
/// part's file: each of its solids a body, and what of it is a surface in none
/// another, called `label`. For what comes in from no file of its own (a
/// step of another program's file).
pub(crate) fn kept(
    d: &Doc,
    label: &str,
    shape: &cad_occt::Shape,
) -> Result<Import, cad_words::Text> {
    let unread = |e: cad_occt::OcctError| e.text();
    let (mut pieces, mut loose) = (vec![], vec![]);
    solids_of(shape, 0, &mut pieces, &mut loose).map_err(unread)?;
    let solids = pieces.len();
    match loose.as_slice() {
        [] => {}
        [one] => pieces.push(one.clone()),
        many => pieces.push(cad_occt::Shape::compound(many).map_err(unread)?),
    }
    let results = pieces
        .iter()
        .enumerate()
        .map(|(i, s)| {
            Ok(cad_files::BodyResult {
                name: format!("Body{}", i + 1),
                id: i as u64 + 1,
                label: match i {
                    0 => label.to_owned(),
                    i => format!("{label} {}", i + 1),
                },
                kind: if i < solids { "solid" } else { "surface" }.into(),
                version: String::new(),
                shape: s.to_binary()?,
                ids: cad_files::Json::default(),
                material: None,
                finish: None,
                from: None,
                flat: None,
            })
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(unread)?;
    let bytes = cad_files::to_bytes(&cad_files::CadFile {
        meta: cad_files::Meta {
            format: cad_files::FORMAT,
            engine: String::new(),
            uid: String::new(),
            kind: "part".into(),
            stamp: String::new(),
            geometry: None,
        },
        document: cad_files::Json(b"{}".to_vec()),
        results,
        features: None,
        app: BTreeMap::new(),
        thumbnail: None,
        files: BTreeMap::new(),
        configurations: vec![],
        properties: BTreeMap::new(),
        numbers: Default::default(),
        body_checks: None,
        roles: None,
        interface: Value::Null,
        holes: Value::Null,
        script: None,
        inside: BTreeMap::new(),
    })?;
    let size = bytes.len() as u64;
    let name = format!("{label}.{}", cad_brand::STORE_EXT);
    let read = cad_features::import::read_part(&bytes, &name).map_err(|e| match e {
        ReadError::Stopped => cad_words::Text::default(),
        ReadError::NotStep { message, .. } | ReadError::Empty(message) => message,
    })?;
    let hash = keep_file(d, bytes);
    let mut names = names_of(d);
    let bodies: Vec<ImportBody> = read
        .bodies
        .iter()
        .enumerate()
        .map(|(i, b)| ImportBody {
            key: b.name.clone(),
            serial: i as u32 + 1,
            name: names(),
            kind: b.kind,
            gone: false,
        })
        .collect();
    Ok(Import {
        path: PathBuf::from(&name),
        file: FileRef { hash, name, size },
        make: Default::default(),
        hidden: true,
        sew: false,
        next: bodies.len() as u32 + 1,
        bodies,
        skip: vec![],
        skipped: vec![],
        lost: vec![],
        reads: 0,
        algo: None,
        fixed: None,
    })
}

/// The solids in `shape` and the faces and shells in none of them, however its
/// compounds nest.
fn solids_of(
    shape: &cad_occt::Shape,
    depth: usize,
    out: &mut Vec<cad_occt::Shape>,
    loose: &mut Vec<cad_occt::Shape>,
) -> Result<(), cad_occt::OcctError> {
    const SOLID: u8 = 2;
    const FACE: u8 = 4;
    match shape.shape_type() {
        SOLID => out.push(shape.clone()),
        t if t > SOLID && t <= FACE => loose.push(shape.clone()),
        t if t < SOLID && depth < 64 => {
            for s in shape.children()? {
                solids_of(&s, depth + 1, out, loose)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Where a journal's copies of files are kept.
pub(crate) fn files_beside(journal: &Path) -> PathBuf {
    journal.with_extension("files")
}

/// A document recovered from its journal takes the copies kept beside it.
pub(crate) fn recover_files(d: &Doc, journal: &Path) {
    let Ok(dir) = std::fs::read_dir(files_beside(journal)) else {
        return;
    };
    for entry in dir.flatten() {
        let hash = entry.file_name().to_string_lossy().into_owned();
        if let Ok(bytes) = std::fs::read(entry.path())
            && cad_features::import::sound_copy(&hash, &bytes)
        {
            d.imports.insert(hash, bytes.into());
        }
    }
}

/// The copies the model's Imports name, for a save.
pub(crate) fn kept_files(d: &Doc) -> Vec<(String, Arc<[u8]>)> {
    let mut hashes: BTreeSet<String> = BTreeSet::new();
    for o in d.model.doc.objects() {
        match &o.data {
            Feature::Import(x) => {
                hashes.insert(x.file.hash.clone());
            }
            // the Base's blobs, each once
            Feature::Base(b) => hashes.extend(b.hashes().map(str::to_owned)),
            _ => {}
        }
    }
    hashes
        .into_iter()
        .filter_map(|h| d.imports.bytes(&h).map(|b| (h, b)))
        .collect()
}

/// What an Import's body's mesh is kept under while the Import alone has
/// made it (`changed_by` the Import): the read it comes from (the copy and
/// the options) and the body's name in it, whatever is ticked. A ticked
/// body and its faint ghost are the same shape, so ticking one, or any
/// other, meshes nothing anew; a re-read of another file or with other
/// options is another key.
pub(crate) fn read_mesh_key(d: &Doc, body: ObjectId, changed_by: ObjectId) -> Option<u128> {
    let maker = maker_of(body);
    if changed_by != maker {
        return None;
    }
    let x = import_of(d, maker)?;
    let b = x.body_of(maker, body)?;
    let k = x.read_key();
    let mut bytes: Vec<u8> = vec![];
    for part in [
        k.hash.as_str(),
        &format!("{:?}", k.make),
        if k.hidden { "hidden" } else { "shown" },
        if k.sew { "sew" } else { "as is" },
        &k.stem,
        // an algorithmic part's set: another set, another shape
        k.algo.as_deref().unwrap_or(""),
        &b.key,
    ] {
        bytes.extend_from_slice(part.as_bytes());
        bytes.push(0);
    }
    Some(xxhash_rust::xxh3::xxh3_128(&bytes))
}

/// What an Import says of its bodies (`FeatureResult::found`): every body
/// the file holds, in its order, ticked or not.
pub(crate) fn found(d: &Doc, id: ObjectId) -> Vec<pf::FoundBody> {
    let Some(x) = import_of(d, id) else {
        return vec![];
    };
    x.found()
        .map(|b| pf::FoundBody {
            name: b.key.clone(),
            kind: b.kind,
            object: crate::part::body_id_name(&d.model.doc, import_body(id.0, b.serial)),
            ticked: x.ticked(&b.key),
        })
        .collect()
}

/// The copy the part keeps, as `FeatureResult::file` says it.
pub(crate) fn file(d: &Doc, id: ObjectId) -> Option<pf::ImportFile> {
    let x = import_of(d, id)?;
    Some(pf::ImportFile {
        name: file_name(&x.path)
            .chars()
            .next()
            .map_or_else(|| x.file.name.clone(), |_| file_name(&x.path)),
        size: x.file.size,
        // as the feature keeps them, in English (`english`, below)
        skipped: x
            .skipped
            .iter()
            .cloned()
            .map(cad_words::Text::verbatim)
            .collect(),
        algo: script_of(d, x).map(|script| {
            let set = x.algo.clone().unwrap_or_default();
            crate::algo::import_set(&script, &set.arguments, &Cancel::new())
        }),
        fixed: x.fixed.map(crate::fcstd::said),
    })
}

/// An Import's row's bodies (`Feature::bodies`): every body the file
/// holds, ticked or not, each by its id and its name (the user's, else the
/// file's: the kernel's `made_entries`).
pub(crate) fn rows(d: &Doc, id: ObjectId) -> Vec<FeatureBody> {
    let Some(x) = import_of(d, id) else {
        return vec![];
    };
    x.found()
        .map(|b| FeatureBody {
            id: crate::part::body_id_name(&d.model.doc, import_body(id.0, b.serial)),
            label: crate::bodies::import_row_label(d, id, b.serial, &b.key),
            kind: b.kind,
            ticked: x.ticked(&b.key),
            shape: None,
        })
        .collect()
}

/// An Import's unticked bodies, as it reads them (its tool's pieces, in
/// the file's order), each under its body's id: what it shows faint while
/// it is edited, a pick on one ticking it.
pub(crate) fn ghosts(d: &Doc, id: ObjectId) -> Vec<(ObjectId, ObjectName, NamedShape)> {
    let Some(x) = import_of(d, id) else {
        return vec![];
    };
    let Some(Built::Solid { tool: Some(t), .. }) = d.results.ok(id).map(|b| &**b) else {
        return vec![];
    };
    let unticked: Vec<&ImportBody> = x.found().filter(|b| !x.ticked(&b.key)).collect();
    let Ok(children) = t.shape.children() else {
        return vec![];
    };
    unticked
        .into_iter()
        .zip(children)
        .filter_map(|(b, shape)| {
            let named = cad_features::import::plain_named(id.0, shape).ok()?;
            let at = import_body(id.0, b.serial);
            Some((at, crate::part::body_id_name(&d.model.doc, at), named))
        })
        .collect()
}

/// Every body id an object's data holds (a pick's, a reference's, a
/// list's): the numbers of its fields with the made-body bit.
fn body_ids(v: &Value, out: &mut BTreeSet<u64>) {
    match v {
        Value::Number(n) => {
            if let Some(u) = n.as_u64()
                && u & cad_features::MADE != 0
            {
                out.insert(u);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| body_ids(x, out)),
        Value::Object(m) => m.values().for_each(|x| body_ids(x, out)),
        _ => {}
    }
}

/// Whether a sketch's only trouble is that the face it is on is on a body
/// its Import reads and does not make (unticked), that face still where
/// the sketch is. The older engine's sketch stays attached to the
/// unticked body (FreeCAD keeps its object) and its health skips
/// sketches, so it says nothing; the engine's built where it was, on the
/// same plane, and says nothing either. A face the file moved, or a link
/// lost besides, is said as any other.
pub(crate) fn on_unticked_face(d: &Doc, id: ObjectId) -> bool {
    let Some(Feature::Sketch(s)) = d.model.doc.get(id).map(|o| &o.data) else {
        return false;
    };
    let (Some(on), Some(placed)) = (&s.on, d.results.ok(id).and_then(|b| b.placed())) else {
        return false;
    };
    if !placed.face_lost || placed.missing.iter().any(|m| *m) {
        return false;
    }
    let body = on.face.body;
    let maker = maker_of(body);
    let Some(x) = import_of(d, maker) else {
        return false;
    };
    let Some(entry) = x.body_of(maker, body) else {
        return false;
    };
    if entry.gone || x.ticked(&entry.key) {
        return false;
    }
    // the body as the Import reads it, named as it would be ticked
    let Ok(read) = d
        .imports
        .read(&x.read_key(), &x.file.name, &Cancel::new(), None)
    else {
        return false;
    };
    let Some(i) = read.found.bodies.iter().position(|b| b.name == entry.key) else {
        return false;
    };
    let Ok(shape) = read.named(maker.0, entry.serial, i) else {
        return false;
    };
    let bodies = cad_features::Bodies(vec![Body {
        id: body,
        changed_by: maker,
        from: None,
        shape,
        sheet: None,
    }]);
    let Ok(p) = cad_features::placed::face_plane(on, &bodies) else {
        return false;
    };
    let near = |a: [f64; 3], b: [f64; 3], tol: f64| (0..3).all(|k| (a[k] - b[k]).abs() <= tol);
    let q = &placed.plane;
    near(p.origin, q.origin, 1e-9)
        && near(p.x_axis, q.x_axis, 1e-12)
        && near(p.y_axis, q.y_axis, 1e-12)
        && near(p.normal, q.normal, 1e-12)
}

/// The card of a feature that failed for something an Import did (the
/// kernel's `importrefs.problem`, then `imports.left_out_use`): a
/// reference Update from File did not find again, or a body it no longer
/// makes, unticked (its fix: edit the Import) or gone from its file; or
/// for a body gone before it (`health.CHECKS` and `GUARDS`): a Delete
/// Body's own, or one a Delete Body before it removes.
pub(crate) struct Card {
    pub summary: cad_words::Text,
    pub message: cad_words::Text,
    pub fix: Option<ObjectName>,
}

pub(crate) fn card(d: &Doc, id: ObjectId) -> Option<Card> {
    let o = d.model.doc.get(id)?;
    if matches!(o.data, Feature::Import(_)) {
        return None;
    }
    let data = serde_json::to_value(&o.data).ok()?;
    let text = data.to_string();
    // the references the last update did not find, still held
    let mut lost: Vec<&LostRef> = vec![];
    for other in d.model.doc.objects() {
        if let Feature::Import(x) = &other.data {
            lost.extend(
                x.lost
                    .iter()
                    .filter(|l| l.feature == id && text.contains(&l.tombstone.hex())),
            );
        }
    }
    if !lost.is_empty() {
        let sketch = o.data.is_sketch();
        let summary = if lost.len() == 1 {
            words::A_REFERENCE_IS_GONE
        } else {
            words::REFERENCES_ARE_GONE
        };
        return Some(Card {
            summary: summary.into(),
            message: lost_sentence(&lost, sketch),
            fix: None,
        });
    }
    if let Feature::DeleteBody(x) = &o.data {
        // a body it deletes that the part before it no longer has, named
        // as it was (the kernel's `deletebody.problem`)
        let before = d.bodies(crate::part::Upto::Before(id));
        let gone: Vec<String> = x
            .bodies
            .iter()
            .filter(|b| before.get(**b).is_none())
            .map(|b| crate::features::removed_label(d, id, *b))
            .collect();
        if gone.is_empty() {
            return None;
        }
        return Some(Card {
            summary: words::A_BODY_IT_DELETES_IS_GONE.into(),
            message: words::listed_are_gone(gone.len(), cad_words::and_list_text(&gone)),
            fix: None,
        });
    }
    // a feature after a Delete Body that builds on a body it removed, or
    // links one (the kernel's `deletebody.uses_deleted`, a guard of every
    // feature): the body is not there to build on
    for (b, _) in crate::features::bodies_named(&data) {
        if let Some(by) = crate::features::deleted_by(d, id, b) {
            return Some(Card {
                summary: words::ITS_BODY_WAS_DELETED.into(),
                message: words::it_builds_on_b_which_by(
                    crate::features::removed_label(d, by, b),
                    d.label_of(by),
                ),
                fix: None,
            });
        }
    }
    let mut ids = BTreeSet::new();
    body_ids(&data, &mut ids);
    for b in ids {
        let maker = maker_of(ObjectId(b));
        let Some(x) = import_of(d, maker) else {
            continue;
        };
        let Some(entry) = x.body_of(maker, ObjectId(b)) else {
            continue;
        };
        let edges = o.data.is_dressup();
        if entry.gone {
            return Some(Card {
                summary: words::ITS_BODY_IS_GONE.into(),
                message: if edges {
                    words::its_edges_were_on_key_gone(&entry.key)
                } else {
                    words::it_was_built_on_key_gone(&entry.key)
                },
                fix: None,
            });
        }
        if !x.ticked(&entry.key) {
            let maker_label = d.label_of(maker);
            return Some(Card {
                summary: words::ITS_BODY_WAS_UNTICKED.into(),
                message: if edges {
                    words::its_edges_were_on_key_unticked(&entry.key, &maker_label)
                } else {
                    words::it_was_built_on_key_unticked(&entry.key, &maker_label)
                },
                fix: Some(d.name_of(maker)),
            });
        }
    }
    None
}

/// What an Import skipped as the feature keeps it, in English: its file keeps
/// it so.
fn english(skipped: &[cad_words::Text]) -> Vec<String> {
    skipped.iter().map(cad_words::Text::english).collect()
}

/// What a feature lost, as its card says it (`importrefs.sentence`): to
/// edit it, or the sketch where it is one.
fn lost_sentence(lost: &[&LostRef], sketch: bool) -> cad_words::Text {
    if let [x] = lost {
        // `what` is face, edge or vertex: a language chooses its word by it
        let (what, body, reason) = (x.what.clone(), &x.body, x.reason.clone());
        return if sketch {
            words::its_what_on_body_was_not_sketch(body, reason, what)
        } else {
            words::its_what_on_body_was_not(body, reason, what)
        };
    }
    let mut parts = vec![];
    for what in ["face", "edge", "vertex"] {
        let on: BTreeSet<&str> = lost
            .iter()
            .filter(|x| x.what == what)
            .map(|x| x.body.as_str())
            .collect();
        if on.is_empty() {
            continue;
        }
        let n = lost.iter().filter(|x| x.what == what).count();
        let bodies = cad_words::and_list_text(&on.into_iter().collect::<Vec<_>>());
        parts.push(match what {
            "face" => words::faces_on(bodies, n),
            "edge" => words::edges_on(bodies, n),
            _ => words::vertices_on(bodies, n),
        });
    }
    let mut parts = parts.into_iter();
    let first = parts.next().unwrap_or_default();
    let listed = parts.fold(first, |before, next| {
        cad_words::app::list_next(before, next)
    });
    if sketch {
        words::count_of_its_references_were_not_sketch(lost.len(), listed)
    } else {
        words::count_of_its_references_were_not(lost.len(), listed)
    }
}

// ---------------------------------------------------- what was asked

/// What an Import's call asks, read from it (`spec_of_call`).
struct Spec {
    path: PathBuf,
    make: cad_features::ImportMake,
    hidden: bool,
    sew: bool,
    skip: Vec<String>,
    update_from_file: bool,
    /// An algorithmic part's arguments, as asked.
    arguments: Option<BTreeMap<String, Value>>,
}

/// The set of arguments `asked` of the algorithmic part `script` as an
/// Import keeps it: the declared ones not at their default,
/// regular; refused where a value is not one the script takes. A script that
/// declares nothing takes what was asked as it is: its build says why it
/// fails.
fn set_of(
    script: &str,
    asked: &BTreeMap<String, Value>,
    cancel: &Cancel,
) -> Result<ImportSet, cad_protocol::RpcError> {
    let declared = crate::algo::import_set(script, asked, cancel).declared;
    let arguments = if declared.is_empty() {
        asked.clone()
    } else {
        cad_core::algo::use_values(&declared, asked).map_err(refuse)?
    };
    Ok(ImportSet { arguments })
}

/// The script the part's copy of an algorithmic part's Import is.
fn script_of(d: &Doc, x: &Import) -> Option<String> {
    x.algo.as_ref()?;
    let bytes = d.imports.bytes(&x.file.hash)?;
    String::from_utf8(bytes.to_vec()).ok()
}

/// What a create or an update of an Import was asked besides what it
/// reads: its document, its label, whether it reports as it goes.
pub(crate) struct Asked {
    doc: DocId,
    label: Option<String>,
    progress: Option<pf::ProgressParams>,
}

/// An Import's call (`feature.import`): its file, how it reads it, the
/// bodies it keeps (by their lasting names: those of `was` it does not keep
/// are left out; a new one keeps all it finds), Update from File.
fn spec_of_call(d: &Doc, call: &pf::ToolCall, was: Option<(ObjectId, &Import)>) -> Option<Spec> {
    if call.tool != cad_tools::IMPORT.id {
        return None;
    }
    let tool = &cad_tools::IMPORT;
    let path = call.text("file")?;
    let kept: std::collections::BTreeSet<&str> = call
        .input("bodies")
        .iter()
        .map(|p| p.object.as_str())
        .collect();
    let skip = match was {
        Some((id, x)) => x
            .found()
            .filter(|b| {
                let name = crate::part::body_id_name(&d.model.doc, import_body(id.0, b.serial));
                !kept.contains(name.as_str())
            })
            .map(|b| b.key.clone())
            .collect(),
        None => vec![],
    };
    Some(Spec {
        path: crate::export::absolute(std::path::Path::new(path)),
        make: if call.chosen(tool, "make") == Some("part") {
            cad_features::ImportMake::Part
        } else {
            cad_features::ImportMake::Solid
        },
        hidden: call.is_on(tool, "hidden"),
        sew: call.is_on(tool, "sew"),
        skip,
        update_from_file: call.is_on(tool, "update_from_file"),
        arguments: call
            .text("arguments")
            .filter(|t| !t.trim().is_empty())
            .and_then(|t| serde_json::from_str(t).ok()),
    })
}

/// An Import as its call (`feature.get`'s): its file, how it read it, the
/// bodies ticked now by their lasting names, never Update from File.
pub(crate) fn call_from(d: &Doc, id: ObjectId, x: &Import) -> pf::ToolCall {
    pf::ToolCall::of(&cad_tools::IMPORT)
        .with_text("file", &x.path.to_string_lossy())
        .with_choice(
            "make",
            if x.make == cad_features::ImportMake::Part {
                "part"
            } else {
                "solid"
            },
        )
        .with_switch("hidden", x.hidden)
        .with_switch("sew", x.sew)
        .with_text(
            "arguments",
            &x.algo.as_ref().map(ImportSet::key).unwrap_or_default(),
        )
        .with_picks(
            "bodies",
            x.found().filter(|b| x.ticked(&b.key)).map(|b| {
                pf::PickRef::whole(crate::part::body_id_name(
                    &d.model.doc,
                    import_body(id.0, b.serial),
                ))
            }),
        )
}

// --------------------------------------------------------- the handlers

/// `feature.create` of an Import: the file read (saying how far), its
/// copy kept, a body a serial, and the feature made at the bar, one undo
/// step ("Import"); then each body with its mesh, as it is made.
pub fn create(e: &mut Engine, p: pf::CreateParams) -> Answer {
    let d = e.doc(p.doc)?;
    let s = spec_of_call(d, &p.call, None).ok_or_else(|| refuse(words::PICK_THE_FILE_TO_IMPORT))?;
    create_from(
        e,
        Asked {
            doc: p.doc,
            label: p.label,
            progress: p.progress,
        },
        s,
    )
}

fn create_from(e: &mut Engine, p: Asked, s: Spec) -> Answer {
    if !s.path.is_file() {
        return Err(not_there(&s.path));
    }
    let cancel = e.cancel.clone();
    // an algorithmic part: its copy is its script, run with a set of its
    // arguments
    let script = crate::algo::script_at(&s.path).ok();
    let (bytes, algo) = match &script {
        Some(f) => {
            let asked = s.arguments.clone().unwrap_or_default();
            let set = set_of(&f.text, &asked, &cancel)?;
            (f.text.clone().into_bytes(), Some(set))
        }
        None => (read_whole(&s.path, cad_files::ENTRY_LIMIT)?, None),
    };
    // what the set comes to, offered into the part's own properties once
    let offer = match (&script, &algo) {
        (Some(f), Some(set)) => {
            let u = crate::algo::import_set(&f.text, &set.arguments, &cancel);
            Some((u.part_number, u.description))
        }
        _ => None,
    };
    let size = bytes.len() as u64;
    // the masses typed in a part's model, which its kept copy leaves out
    let masses = crate::bodies::masses_in_file(&bytes);
    // and the finishes its display state shows
    let finishes = crate::bodies::finishes_in_file(&bytes);
    let r = Reporter::of(e, p.doc, p.progress.is_some());
    let d = e.doc(p.doc)?;
    let hash = keep_file(d, bytes);
    let name = file_name(&s.path);
    let key = ReadKey {
        hash: hash.clone(),
        make: s.make,
        hidden: s.hidden,
        sew: s.sew,
        stem: stem_of(&s.path),
        algo: algo.as_ref().map(ImportSet::key),
    };
    let read = read_reporting(d, &key, &name, &cancel, &r)?;
    let total = read.found.bodies.len();
    if r.on() {
        r.emit(
            events::FeatureProgress {
                done: Some(0),
                total: Some(total as u32),
                ..r.blank(events::ProgressPhase::Bodies)
            },
            vec![],
        );
    }
    let serials: Vec<u32> = (1..=read.found.bodies.len() as u32).collect();
    let brought = brought_in(&serials, &read, &masses, &finishes);
    let mut names = names_of(e.doc(p.doc)?);
    let bodies: Vec<ImportBody> = read
        .found
        .bodies
        .iter()
        .enumerate()
        .map(|(i, b)| ImportBody {
            key: b.name.clone(),
            serial: i as u32 + 1,
            name: names(),
            kind: b.kind,
            gone: false,
        })
        .collect();
    let x = Import {
        path: s.path.clone(),
        file: FileRef { hash, name, size },
        make: s.make,
        hidden: s.hidden,
        sew: s.sew,
        bodies,
        skip: s.skip.clone(),
        next: total as u32 + 1,
        skipped: english(&read.found.skipped),
        lost: vec![],
        reads: 0,
        algo,
        fixed: None,
    };
    let d = e.doc_mut(p.doc)?;
    let at = d.at_bar();
    let object = crate::base::free_name(&d.model.doc, "Import");
    let label = p
        .label
        .clone()
        .unwrap_or_else(|| crate::features::label_for(d, "Import"));
    let (id, report) = d.step_built(
        "Import",
        &cancel,
        |m| {
            let id = m.add(&object, &label, Feature::Import(x), Some(at));
            // each body as it was in the part it came from
            for (serial, b) in &brought {
                crate::bodies::bring_in(m, import_body(id.0, *serial), b);
            }
            m.set_tip(Some(id));
            crate::part::rechain(m);
            // the set's part number and description become the part's where
            // it has none of its own: one instance of it, made a part
            if let Some((number, description)) = &offer {
                for (key, value) in [("part_number", number), ("description", description)] {
                    let unset = m.properties().get(key).is_none_or(|p| p.value.is_empty());
                    if let Some(v) = value.as_deref().filter(|_| unset) {
                        let _ = m.set_property(key, v);
                    }
                }
            }
            Ok(id)
        },
        |_, _| {},
    )?;
    if r.on() {
        report_bodies(
            e,
            p.doc,
            id,
            &read,
            &r,
            p.progress
                .map(|x| crate::shapes::fineness_of(x.linear_deflection, x.fineness)),
        )?;
    }
    let d = e.doc(p.doc)?;
    let mut out = crate::features::result(d, id, &report, &e.cancel);
    out.found = found(d, id);
    out.file = file(d, id);
    plain(out)
}

/// Each body as it is made, with its mesh (`{phase: bodies, done,
/// total, body, mesh}`), a batch of them meshed at once; the meshes kept,
/// so the part's tessellation after it makes none again.
fn report_bodies(
    e: &mut Engine,
    doc: DocId,
    id: ObjectId,
    read: &Read,
    r: &Reporter,
    deflection: Option<cad_features::Fineness>,
) -> Result<(), cad_protocol::RpcError> {
    let deflection = deflection
        .filter(|x| x.deflection > 0.0)
        .unwrap_or_else(|| 0.05.into());
    let cancel = e.cancel.clone();
    let d = e.doc(doc)?;
    let Some(x) = import_of(d, id) else {
        return Ok(());
    };
    let built: HashMap<u64, &Body> = match d.results.ok(id).map(|b| &**b) {
        Some(Built::Solid { bodies, .. }) => bodies.iter().map(|b| (b.id.0, b)).collect(),
        _ => HashMap::new(),
    };
    let serials: HashMap<&str, u32> = x.found().map(|b| (b.key.as_str(), b.serial)).collect();
    // each body: its found entry, the shape to mesh, its key in the store
    struct One {
        body: pf::FoundBody,
        shape: NamedShape,
        key: crate::shapes::MeshKey,
    }
    let mut all: Vec<One> = vec![];
    for f in &read.found.bodies {
        let Some(&serial) = serials.get(f.name.as_str()) else {
            continue;
        };
        let body = import_body(id.0, serial);
        let object = crate::part::body_id_name(&d.model.doc, body);
        let ticked = x.ticked(&f.name);
        let (shape, key) = match built.get(&body.0) {
            Some(b) if ticked => (
                b.shape.clone(),
                crate::shapes::body_key(e, d, b, deflection),
            ),
            _ => {
                let Ok(n) = cad_features::import::plain_named(id.0, f.shape.clone()) else {
                    continue;
                };
                (n, crate::shapes::ghost_key(e, d, body, deflection))
            }
        };
        all.push(One {
            body: pf::FoundBody {
                name: f.name.clone(),
                kind: f.kind,
                object,
                ticked,
            },
            shape,
            key,
        });
    }
    let total = all.len() as u32;
    let mut done = 0u32;
    for batch in all.chunks(MESH_BATCH) {
        if cancel.is_cancelled() {
            return Err(fail(ErrorCode::Stopped, cad_words::engine::lib::STOPPED));
        }
        let meshes = crate::shapes::meshes_for(
            e,
            batch.iter().map(|o| (o.key.clone(), &o.shape)),
            deflection,
            &cancel,
        )?;
        let d = e.doc(doc)?;
        for (o, m) in batch.iter().zip(meshes) {
            done += 1;
            let whole = crate::shapes::WholeMesh {
                body: Some(o.body.object.clone()),
                mesh: &m,
                opens: vec![],
            };
            let (mut mesh, attachments) = crate::shapes::whole_answer(d, &[whole]);
            mesh.attachments = attachments.iter().map(|(m, _)| m.clone()).collect();
            r.emit(
                events::FeatureProgress {
                    done: Some(done),
                    total: Some(total),
                    body: Some(o.body.clone()),
                    mesh: Some(mesh),
                    ..r.blank(events::ProgressPhase::Bodies)
                },
                attachments,
            );
        }
    }
    Ok(())
}

/// `feature.update` of Import `id`: ticks (nothing read), an option (the
/// copy read again, its bodies paired by name), or Update from File (the
/// file at `path` read anew, bodies paired by name else shape, every later
/// reference to them found again by geometry); one step, its answer
/// saying what happened.
pub fn update(e: &mut Engine, p: pf::UpdateParams, id: ObjectId) -> Answer {
    let d = e.doc(p.doc)?;
    // a surface of another part's
    crate::interface::not_a_copy(d, id)?;
    let s = import_of(d, id).and_then(|x| spec_of_call(d, &p.call, Some((id, x))));
    update_from(
        e,
        Asked {
            doc: p.doc,
            label: None,
            progress: p.progress,
        },
        id,
        s,
    )
}

fn update_from(e: &mut Engine, p: Asked, id: ObjectId, s: Option<Spec>) -> Answer {
    let d = e.doc(p.doc)?;
    let Some(was) = import_of(d, id).cloned() else {
        return Err(refuse(words::THAT_IS_NOT_AN_IMPORT));
    };
    let Some(s) = s else {
        let label = d.label_of(id);
        return Err(refuse(words::label_cannot_become_another_feature_make(
            &label,
        )));
    };
    let cancel = e.cancel.clone();
    let r = Reporter::of(e, p.doc, p.progress.is_some());
    if s.update_from_file {
        return update_from_file(e, p, id, was, s, &r);
    }
    let mut options_changed = (s.make, s.hidden, s.sew) != (was.make, was.hidden, was.sew);
    let mut x = was.clone();
    x.make = s.make;
    x.hidden = s.hidden;
    x.sew = s.sew;
    x.skip = s.skip.clone();
    // another set of an algorithmic part's arguments: read anew as an option
    // is, its bodies paired by name and what later features name on them held
    // by id, else found again by geometry
    if let (Some(asked), Some(script)) = (&s.arguments, script_of(e.doc(p.doc)?, &was)) {
        let set = set_of(&script, asked, &cancel)?;
        if Some(&set) != was.algo.as_ref() {
            x.algo = Some(set);
            options_changed = true;
        }
    }
    let mut refs = Refound::default();
    let mut read = None;
    if options_changed {
        let d = e.doc(p.doc)?;
        let old = d
            .imports
            .read(&was.read_key(), &was.file.name, &cancel, None)
            .ok();
        let new = read_reporting(d, &x.read_key(), &x.file.name, &cancel, &r)?;
        if r.on() {
            r.emit(
                events::FeatureProgress {
                    done: Some(0),
                    total: Some(new.found.bodies.len() as u32),
                    ..r.blank(events::ProgressPhase::Bodies)
                },
                vec![],
            );
        }
        let pairs = pair(id, &was, old.as_deref(), &new, false);
        let (bodies, next) = table_of(&new.found, &pairs, &was.bodies, was.next, &mut names_of(d));
        x.bodies = bodies;
        x.next = next;
        x.skipped = english(&new.found.skipped);
        refs = refind(d, id, &was, old.as_deref(), &x, &new, &pairs, &cancel);
        keep_gone(d, id, &was, &mut x, &pairs);
        read = Some(new);
    }
    let d = e.doc_mut(p.doc)?;
    let (_, report) = d.step_built(
        "Edit Feature",
        &cancel,
        |m| {
            m.set(id, |o| o.data = Feature::Import(x))
                .map_err(|e| refuse(e.text()))?;
            refs.apply(m)?;
            crate::part::rechain(m);
            Ok(())
        },
        |_, _| {},
    )?;
    if let Some(read) = &read
        && r.on()
    {
        report_bodies(
            e,
            p.doc,
            id,
            read,
            &r,
            p.progress
                .map(|x| crate::shapes::fineness_of(x.linear_deflection, x.fineness)),
        )?;
    }
    let d = e.doc(p.doc)?;
    let mut out = crate::features::result(d, id, &report, &e.cancel);
    out.found = found(d, id);
    out.file = file(d, id);
    plain(out)
}

/// Update from File: the file at the spec's path read anew
/// in place of the part's copy, which it replaces.
fn update_from_file(
    e: &mut Engine,
    p: Asked,
    id: ObjectId,
    was: Import,
    s: Spec,
    r: &Reporter,
) -> Answer {
    let cancel = e.cancel.clone();
    if !s.path.is_file() {
        let dir = s
            .path
            .parent()
            .map(|x| x.display().to_string())
            .unwrap_or_default();
        let mut err = refuse(words::path_is_not_in_dir_any(&dir, file_name(&s.path)));
        err.data = Some(json!({ "missing": s.path }));
        return Err(err);
    }
    // an algorithmic part's copy is its script, read anew from its file
    let bytes = match was.algo.as_ref().map(|_| crate::algo::script_at(&s.path)) {
        Some(f) => f?.text.into_bytes(),
        None => read_whole(&s.path, cad_files::ENTRY_LIMIT)?,
    };
    let size = bytes.len() as u64;
    // the masses typed in a part's model, which its kept copy leaves out
    let masses = crate::bodies::masses_in_file(&bytes);
    let finishes = crate::bodies::finishes_in_file(&bytes);
    let d = e.doc(p.doc)?;
    let old = d
        .imports
        .read(&was.read_key(), &was.file.name, &cancel, None)
        .ok();
    let hash = keep_file(d, bytes);
    let mut x = was.clone();
    x.path = s.path.clone();
    x.file = FileRef {
        hash,
        name: file_name(&s.path),
        size,
    };
    x.make = s.make;
    x.hidden = s.hidden;
    x.sew = s.sew;
    let new = read_reporting(d, &x.read_key(), &x.file.name, &cancel, r)?;
    let total = new.found.bodies.len();
    if r.on() {
        r.emit(
            events::FeatureProgress {
                done: Some(0),
                total: Some(total as u32),
                ..r.blank(events::ProgressPhase::Bodies)
            },
            vec![],
        );
    }
    let pairs = pair(id, &was, old.as_deref(), &new, true);
    let (bodies, next) = table_of(&new.found, &pairs, &was.bodies, was.next, &mut names_of(d));
    let serials: Vec<u32> = bodies.iter().map(|b| b.serial).collect();
    let brought = brought_in(&serials, &new, &masses, &finishes);
    // a body renamed keeps its tick
    let skip: BTreeSet<&str> = s.skip.iter().map(String::as_str).collect();
    let mut renamed: Vec<[String; 2]> = vec![];
    let mut now_skip: Vec<String> = vec![];
    let mut new_names: Vec<String> = vec![];
    for (b, pr) in bodies.iter().zip(&pairs) {
        match pr {
            Some(i) => {
                let old_key = &was.bodies[*i].key;
                if *old_key != b.key {
                    renamed.push([old_key.clone(), b.key.clone()]);
                }
                if skip.contains(old_key.as_str()) {
                    now_skip.push(b.key.clone());
                }
            }
            None => new_names.push(b.key.clone()),
        }
    }
    x.bodies = bodies;
    x.next = next;
    x.skip = now_skip.clone();
    x.skipped = english(&new.found.skipped);
    let refs = refind(d, id, &was, old.as_deref(), &x, &new, &pairs, &cancel);
    let newly_gone: Vec<String> = was
        .bodies
        .iter()
        .enumerate()
        .filter(|(i, b)| !b.gone && !pairs.contains(&Some(*i)))
        .map(|(_, b)| b.key.clone())
        .collect();
    keep_gone(d, id, &was, &mut x, &pairs);
    // what was lost before stays lost until its feature is edited; what
    // this read lost joins it
    x.lost = was
        .lost
        .iter()
        .filter(|l| still_held(d, l))
        .cloned()
        .chain(refs.lost.iter().cloned())
        .collect();
    x.reads = was.reads + 1;
    let updated = pf::ImportUpdate {
        bodies: total as u32,
        new: new_names,
        gone: newly_gone,
        renamed,
        found: refs.found,
        lost: refs
            .lost
            .iter()
            .map(|l| pf::LostReference {
                feature: d.name_of(l.feature),
                label: d.label_of(l.feature),
                what: l.what.clone(),
                body: l.body.clone(),
                element: l.element.clone(),
                reason: l.reason.clone(),
            })
            .collect(),
    };
    let d = e.doc_mut(p.doc)?;
    let (_, report) = d.step_built(
        "Edit Feature",
        &cancel,
        |m| {
            m.set(id, |o| o.data = Feature::Import(x))
                .map_err(|e| refuse(e.text()))?;
            // what each body was in the file, where it has none of its own
            // here
            for (serial, b) in &brought {
                crate::bodies::bring_in(m, import_body(id.0, *serial), b);
            }
            refs.apply(m)?;
            crate::part::rechain(m);
            Ok(())
        },
        |_, _| {},
    )?;
    if r.on() {
        report_bodies(
            e,
            p.doc,
            id,
            &new,
            r,
            p.progress
                .map(|x| crate::shapes::fineness_of(x.linear_deflection, x.fineness)),
        )?;
    }
    let d = e.doc(p.doc)?;
    let mut out = crate::features::result(d, id, &report, &e.cancel);
    out.found = found(d, id);
    out.file = file(d, id);
    out.updated = Some(updated);
    plain(out)
}

/// Whether a feature still holds a lost reference (it was not edited
/// since).
fn still_held(d: &Doc, l: &LostRef) -> bool {
    d.model
        .doc
        .get(l.feature)
        .and_then(|o| serde_json::to_string(&o.data).ok())
        .is_some_and(|t| t.contains(&l.tombstone.hex()))
}

/// The bodies of the table no longer in the file: those a later feature
/// still uses kept, marked gone (no body: that feature fails, saying so),
/// the others dropped (the kernel's `_read`).
fn keep_gone(d: &Doc, id: ObjectId, was: &Import, x: &mut Import, pairs: &[Option<usize>]) {
    let used = used_after(d, id);
    for (i, b) in was.bodies.iter().enumerate() {
        if pairs.contains(&Some(i)) {
            continue;
        }
        if used.contains(&import_body(id.0, b.serial).0) {
            x.bodies.push(ImportBody {
                gone: true,
                ..b.clone()
            });
        }
    }
}

/// The body ids the features after `id` hold.
fn used_after(d: &Doc, id: ObjectId) -> BTreeSet<u64> {
    let order = d.model.doc.order();
    let mut out = BTreeSet::new();
    let Some(at) = order.iter().position(|o| *o == id) else {
        return out;
    };
    for f in &order[at + 1..] {
        if let Some(o) = d.model.doc.get(*f)
            && let Ok(v) = serde_json::to_value(&o.data)
        {
            body_ids(&v, &mut out);
        }
    }
    out
}

/// The bodies read paired with the table's (the kernel's `_pair`): by the
/// file's name where the body is plainly the same (as many faces, edges
/// and vertices, in the same box); then, with `by_shape` (Update from
/// File), by its shape when one alone is the same (renamed, placements
/// renumbered); then by the name alone (changed). `Some(i)`: it is
/// `was.bodies[i]`.
fn pair(
    id: ObjectId,
    was: &Import,
    old: Option<&Read>,
    new: &Read,
    by_shape: bool,
) -> Vec<Option<usize>> {
    let _ = id;
    let n = new.found.bodies.len();
    let mut out: Vec<Option<usize>> = vec![None; n];
    let mut taken: BTreeSet<usize> = BTreeSet::new();
    // the shapes the table's bodies had, by key (those gone have none)
    let old_shape = |key: &str| {
        old.and_then(|r| r.found.bodies.iter().find(|b| b.name == key))
            .map(|b| &b.shape)
    };
    let by_key: BTreeMap<&str, usize> = was
        .bodies
        .iter()
        .enumerate()
        .rev()
        .map(|(i, b)| (b.key.as_str(), i))
        .collect();
    let new_sigs: Vec<BodySig> = new
        .found
        .bodies
        .iter()
        .map(|b| BodySig::of(&b.shape))
        .collect();
    for (i, b) in new.found.bodies.iter().enumerate() {
        let Some(&j) = by_key.get(b.name.as_str()) else {
            continue;
        };
        let Some(s) = old_shape(&was.bodies[j].key) else {
            continue;
        };
        if BodySig::of(s).plainly(&new_sigs[i]) && !taken.contains(&j) {
            out[i] = Some(j);
            taken.insert(j);
        }
    }
    if by_shape {
        let rest: Vec<usize> = (0..was.bodies.len())
            .filter(|j| !taken.contains(j) && old_shape(&was.bodies[*j].key).is_some())
            .collect();
        let was_sigs: HashMap<usize, BodySig> = rest
            .iter()
            .filter_map(|&j| old_shape(&was.bodies[j].key).map(|s| (j, BodySig::of(s))))
            .collect();
        for &j in &rest {
            let free: Vec<usize> = (0..n).filter(|i| out[*i].is_none()).collect();
            let alike: Vec<usize> = free
                .iter()
                .copied()
                .filter(|&i| was_sigs[&j].same(&new_sigs[i]))
                .collect();
            if alike.len() != 1 {
                continue;
            }
            let rivals = rest
                .iter()
                .any(|&k| k != j && !taken.contains(&k) && was_sigs[&k].same(&new_sigs[alike[0]]));
            if !rivals {
                out[alike[0]] = Some(j);
                taken.insert(j);
            }
        }
    }
    for (i, b) in new.found.bodies.iter().enumerate() {
        if out[i].is_some() {
            continue;
        }
        if let Some(&j) = by_key.get(b.name.as_str())
            && !taken.contains(&j)
        {
            out[i] = Some(j);
            taken.insert(j);
        }
    }
    out
}

// ------------------------------------------------- references found again

/// What a re-read did to later features' references: each feature's data
/// with them pointed at what was found, or made references that find
/// nothing; how many were found, and those that were not.
#[derive(Default)]
struct Refound {
    changed: Vec<(ObjectId, Feature)>,
    found: u32,
    lost: Vec<LostRef>,
}

impl Refound {
    fn apply(&self, m: &mut cad_model::Model<Feature>) -> Result<(), cad_protocol::RpcError> {
        for (id, f) in &self.changed {
            let f = f.clone();
            m.set(*id, |o| o.data = f).map_err(|e| refuse(e.text()))?;
        }
        Ok(())
    }
}

fn word(kind: Kind) -> &'static str {
    match kind {
        Kind::Face => "face",
        Kind::Edge => "edge",
        Kind::Vertex => "vertex",
    }
}

/// Whether a value is a target: `{body, reference: {kind, id, signature}}`.
fn is_target(v: &Value) -> bool {
    let Some(m) = v.as_object() else {
        return false;
    };
    m.len() == 2
        && m.get("body").is_some_and(Value::is_u64)
        && m.get("reference")
            .and_then(Value::as_object)
            .is_some_and(|r| {
                r.contains_key("kind") && r.contains_key("id") && r.contains_key("signature")
            })
}

/// Every target a value holds, in order.
fn targets(v: &Value, out: &mut Vec<Value>) {
    if is_target(v) {
        out.push(v.clone());
        return;
    }
    match v {
        Value::Array(a) => a.iter().for_each(|x| targets(x, out)),
        Value::Object(m) => m.values().for_each(|x| targets(x, out)),
        _ => {}
    }
}

/// A value with every target `from` holds replaced by `to`.
fn replaced(v: &mut Value, swap: &HashMap<String, Value>) {
    if is_target(v) {
        if let Some(to) = swap.get(&v.to_string()) {
            *v = to.clone();
        }
        return;
    }
    match v {
        Value::Array(a) => a.iter_mut().for_each(|x| replaced(x, swap)),
        Value::Object(m) => m.values_mut().for_each(|x| replaced(x, swap)),
        _ => {}
    }
}

/// A reference that finds nothing (cad-topo's resolution answers Lost: an
/// id no element has, a carrier no element is on), keeping where it was
/// so the feature still draws it, missing.
fn tombstone(r: &Reference, feature: ObjectId) -> Reference {
    let mut t = r.clone();
    t.id = IdHasher::new("lost on update")
        .number(feature.0)
        .id(r.id)
        .finish();
    t.lineage = vec![];
    t.turn = None;
    t.beside = None;
    t.signature.carrier = cad_topo::Carrier::Other {
        kind: 255,
        code: 255,
    };
    t
}

/// Every later feature's reference to one of the Import's bodies found
/// again on the file read anew (the kernel's `importrefs.take` and
/// `refind`, `rematch`'s rules): taken on the body as it was (`old`), its
/// element found in the body paired with it (`new`, `pairs`), the
/// reference pointed there, else made one that finds nothing and listed.
#[allow(clippy::too_many_arguments)]
fn refind(
    d: &Doc,
    id: ObjectId,
    was: &Import,
    old: Option<&Read>,
    now: &Import,
    new: &Read,
    pairs: &[Option<usize>],
    cancel: &Cancel,
) -> Refound {
    let mut out = Refound::default();
    let order = d.model.doc.order();
    let Some(at) = order.iter().position(|o| *o == id) else {
        return out;
    };
    // the bodies as they were and are now, indexed once
    let mut old_named: HashMap<u32, (NamedShape, BodyIndex)> = HashMap::new();
    let mut new_named: HashMap<u32, (NamedShape, BodyIndex)> = HashMap::new();
    let old_index = |serial: u32, key: &str| -> Option<(NamedShape, BodyIndex)> {
        let r = old?;
        let i = r.found.bodies.iter().position(|b| b.name == key)?;
        let n = r.named(id.0, serial, i).ok()?;
        let idx = BodyIndex::new(key, &n.shape);
        Some((n, idx))
    };
    // body serial now -> (index in the new read)
    let new_at: HashMap<u32, usize> = now
        .found()
        .enumerate()
        .map(|(i, b)| (b.serial, i))
        .collect();
    // serial -> was paired (the same serial now)
    let paired: BTreeSet<u32> = pairs
        .iter()
        .flatten()
        .map(|j| was.bodies[*j].serial)
        .collect();
    for f in &order[at + 1..] {
        if cancel.is_cancelled() {
            break;
        }
        let Some(o) = d.model.doc.get(*f) else {
            continue;
        };
        let Ok(mut data) = serde_json::to_value(&o.data) else {
            continue;
        };
        let mut held = vec![];
        targets(&data, &mut held);
        let mut swap: HashMap<String, Value> = HashMap::new();
        // the bodies as this feature reads them, once it holds a reference
        // to one of the Import's
        let mut before: Option<crate::part::PartBodies<'_>> = None;
        for v in held {
            let key_text = v.to_string();
            if swap.contains_key(&key_text) {
                continue;
            }
            let Ok(t) = serde_json::from_value::<Target>(v.clone()) else {
                continue;
            };
            if maker_of(t.body) != id {
                continue;
            }
            let Some(entry) = was.body_of(id, t.body) else {
                continue;
            };
            let serial = entry.serial;
            // read on the Import's body itself, as the kernel's links to an
            // imported body's object are: found again, counted, or lost
            // with the Import's card. One read on what a later feature made
            // of the body (a sketch on a filleted face) follows that
            // feature's naming: pointed at what is found, else left for its
            // own build to say (FreeCAD's links to the later feature's
            // object, which importrefs does not touch). (a body unticked or
            // gone is not in the part: its references are the Import's own,
            // as the kernel's object still is)
            let direct = before
                .get_or_insert_with(|| d.bodies(crate::part::Upto::Before(*f)))
                .get(t.body)
                .is_none_or(|b| b.changed_by == id);
            // where it is on the body as it was: a reference lost before
            // (one that finds nothing) is not taken again
            if !old_named.contains_key(&serial)
                && let Some(x) = old_index(serial, &entry.key)
            {
                old_named.insert(serial, x);
            }
            let Some((old_shape, old_idx)) = old_named.get(&serial) else {
                continue;
            };
            let kind = t.reference.kind;
            let Some(index) = cad_topo::resolve(&t.reference, old_shape).one() else {
                continue;
            };
            let element = format!("{}{index}", kind.word());
            let lose =
                |reason: cad_words::Text, out: &mut Refound, swap: &mut HashMap<String, Value>| {
                    if !direct {
                        return;
                    }
                    let dead = Target {
                        body: t.body,
                        reference: tombstone(&t.reference, *f),
                    };
                    out.lost.push(LostRef {
                        feature: *f,
                        tombstone: dead.reference.id,
                        what: word(kind).into(),
                        body: entry.key.clone(),
                        element: element.clone(),
                        reason,
                    });
                    swap.insert(
                        key_text.clone(),
                        serde_json::to_value(&dead).unwrap_or(Value::Null),
                    );
                };
            if !paired.contains(&serial) {
                lose(
                    words::key_is_not_in_the_file(&entry.key),
                    &mut out,
                    &mut swap,
                );
                continue;
            }
            let Some(sig) = old_idx.sig(kind, index) else {
                lose(
                    words::the_kind_could_not_be_measured(word(kind)),
                    &mut out,
                    &mut swap,
                );
                continue;
            };
            let Some(&new_i) = new_at.get(&serial) else {
                lose(
                    words::key_is_not_in_the_file(&entry.key),
                    &mut out,
                    &mut swap,
                );
                continue;
            };
            let new_key = &new.found.bodies[new_i].name;
            if !new_named.contains_key(&serial)
                && let Ok(n) = new.named(id.0, serial, new_i)
            {
                let idx = BodyIndex::new(new_key, &n.shape);
                new_named.insert(serial, (n, idx));
            }
            let Some((new_shape, new_idx)) = new_named.get(&serial) else {
                lose(
                    words::key_could_not_be_read(&entry.key),
                    &mut out,
                    &mut swap,
                );
                continue;
            };
            // by its id first where ids say where it is: an algorithmic
            // part's elements keep theirs from one set to the next. Not a STEP file's: its elements are named
            // by their shape and neighbours, not their place, so an edge
            // moved keeps its id and must be found again where it went
            if was.algo.is_some() && new_shape.index_of(kind, t.reference.id).is_some() {
                if direct {
                    out.found += 1;
                }
                continue;
            }
            match find(&sig, new_idx, &old_idx.sig) {
                Ok((found, _how)) => {
                    if direct {
                        out.found += 1;
                    }
                    if let Some(r) = Reference::to(new_shape, kind, found) {
                        let to = Target {
                            body: t.body,
                            reference: r,
                        };
                        swap.insert(
                            key_text.clone(),
                            serde_json::to_value(&to).unwrap_or(Value::Null),
                        );
                    }
                }
                Err(miss) => lose(miss.reason, &mut out, &mut swap),
            }
        }
        if swap.is_empty() {
            continue;
        }
        replaced(&mut data, &swap);
        if let Ok(f2) = serde_json::from_value::<Feature>(data) {
            out.changed.push((*f, f2));
        }
    }
    out
}

/// `feature.get` of an Import.
pub fn get(e: &mut Engine, p: pf::GetParams, id: ObjectId) -> Answer {
    let d = e.doc(p.doc)?;
    let x = import_of(d, id).ok_or_else(|| refuse(words::THAT_IS_NOT_AN_IMPORT))?;
    let o = d.model.doc.get(id).expect("an Import found above");
    // the middle of the box of all it reads, ticked or not, as the
    // kernel's (a box, not mass properties: the panel opens at once)
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    if let Some(Built::Solid { bodies, tool, .. }) = d.results.ok(id).map(|b| &**b) {
        for s in bodies
            .iter()
            .map(|b| &b.shape.shape)
            .chain(tool.iter().map(|t| &t.shape))
        {
            if let Ok(Some((lo, hi))) = cad_occt::rematch::bound_box(s) {
                for k in 0..3 {
                    low[k] = low[k].min(lo[k]);
                    high[k] = high[k].max(hi[k]);
                }
            }
        }
    }
    let anchor = if low[0].is_finite() {
        [
            (low[0] + high[0]) / 2.0,
            (low[1] + high[1]) / 2.0,
            (low[2] + high[2]) / 2.0,
        ]
    } else {
        [0.0; 3]
    };
    plain(pf::GetResult {
        feature: d.name_of(id),
        label: o.label.clone(),
        base: None,
        refs: vec![],
        missing: vec![],
        lost: vec![],
        call: Some(call_from(d, id, x)),
        expressions: o.bindings.exprs.clone(),
        anchor,
        axis: [0.0, 0.0, 1.0],
        pivot: None,
        found: found(d, id),
        file: file(d, id),
        pieces: vec![],
        reach: vec![],
        only: vec![],
        verdicts: Default::default(),
        named_before: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file too large for a part to keep is refused before it goes in, saying what to do; one as large as may be is read
    /// whole, and a part's own file whatever its size.
    #[test]
    fn a_file_too_large_to_keep_is_refused_before_it_goes_in() {
        let dir = std::env::temp_dir().join(format!("cad-large-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let step = dir.join("Engine Block.step");
        let part = dir.join("Part.volapart");
        std::fs::write(&step, b"ISO-10303-21;").unwrap();
        std::fs::write(&part, b"PK\x03\x04 and more").unwrap();
        assert_eq!(read_whole(&step, 13).unwrap(), b"ISO-10303-21;");
        let why = read_whole(&step, 12).unwrap_err().message.to_string();
        assert!(why.starts_with("Engine Block.step is over 2 GB"), "{why}");
        assert_eq!(read_whole(&part, 12).unwrap(), b"PK\x03\x04 and more");
        std::fs::write(&step, b"").unwrap();
        assert!(read_whole(&step, 12).unwrap().is_empty());
        let gone = read_whole(&dir.join("Gone.step"), 12).unwrap_err();
        assert!(
            gone.data.is_some(),
            "what is missing, for the app to ask for"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    fn lost(what: &str, body: &str) -> LostRef {
        LostRef {
            feature: ObjectId(1),
            tombstone: cad_topo::ElementId::default(),
            what: what.to_owned(),
            body: body.to_owned(),
            element: "Edge1".to_owned(),
            reason: cad_words::Text::verbatim("gone"),
        }
    }

    /// A feature's card after an update lost what it was built on: one sentence a language words whole, each kind
    /// counted by its own plural, and a sketch told to edit the sketch.
    #[test]
    fn what_an_update_lost_is_said_whole_and_counted() {
        let one = lost("vertex", "Bracket");
        assert_eq!(
            lost_sentence(&[&one], true).english(),
            "The vertex it uses on Bracket was not found in the updated file (gone). Edit the sketch and select the vertex again."
        );
        let (a, b, c) = (
            lost("face", "Bracket"),
            lost("vertex", "Bracket"),
            lost("vertex", "Plate"),
        );
        assert_eq!(
            lost_sentence(&[&a, &b, &c], false).english(),
            "3 references were not found in the updated file (1 face on Bracket, 2 vertices on Bracket and Plate). Edit the feature and select them again."
        );
    }
}
