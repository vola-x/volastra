//! The Import feature: every body a STEP file holds, made in the part by one feature, named as the
//! file names them (`step`), the unticked ones read and not made. A CAD part's file (`.vola`)
//! imports the same way, to work against as a reference: its bodies as it last saved them, from the
//! results the file keeps, nothing rebuilt ([`read_part`]).
//!
//! What the model keeps of an Import is its spec (where the file was read
//! from, the options, the bodies unticked), the part's copy of the file by
//! its content's hash, and the table of the bodies the file holds: each
//! under the file's name for it (its key) and a serial of its own, which
//! is its body's id (`import_body`) for as long as the Import has it. An
//! option changed or the file read anew (Update from File) pairs the
//! bodies read with the table's (by name, else by shape), so a body found
//! again keeps its id, and what later features name on it holds; the
//! handler that changes the spec writes the table, so a build is a pure
//! function of the model: the same copy, options and table make the same
//! bodies with the same ids, on any thread.
//!
//! The copies and what reading them made are a document's [`Imports`]:
//! the bytes by hash (saved in `.vola` beside the model, never in it),
//! and the last reads, so ticking a body, an undo or a redo reads nothing
//! again.

use crate::Built;
use crate::bodies::{Bodies, Body, MADE};
use crate::step::{Found, FoundShape, ReadError};
use cad_core::document::BodyKind;
use cad_model::{BuildError, ObjectId};
use cad_occt::step::ReadOptions;
use cad_occt::{Cancel, Operation, Shape};
use cad_topo::{Element, ElementId, IdHasher, NamedShape};
use cad_words::features::import as words;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

/// The part's copy of an Import's file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRef {
    /// Its content's hash (xxh3, 128 bits, in hex): its key in the
    /// document's [`Imports`] and in `.vola`.
    pub hash: String,
    /// Its name when it was read ("sailplane.step").
    pub name: String,
    pub size: u64,
}

/// A body the Import's file holds, or held (`gone`: Update from File no
/// longer found it, and a later feature uses it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportBody {
    /// The file's name for it, unique in the file.
    pub key: String,
    /// Its lasting number in the Import: its body's id.
    pub serial: u32,
    /// Its name in the protocol (`Body::id`, `FoundBody::object`): "Imported", "Imported001",... in the order they came into the
    /// document.
    #[serde(default)]
    pub name: String,
    pub kind: BodyKind,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
}

/// A reference of a later feature's that Update from File did not find
/// again: what its card says, kept where the feature's own reference is
/// now one that finds nothing (`tombstone`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LostRef {
    pub feature: ObjectId,
    /// The id the feature's reference holds now (found nowhere).
    pub tombstone: ElementId,
    /// `face`, `edge` or `vertex`.
    pub what: String,
    /// The file's name for the body it was on.
    pub body: String,
    /// The element as it was on that body (`Edge12`).
    pub element: String,
    /// Why it was not found; the file keeps it in English.
    pub reason: cad_words::Text,
}

/// What an Import makes a body of; its choice's id in the
/// Import's call is its snake-case name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportMake {
    /// Each solid (and each surface model) of the file, named by the
    /// file's names for them.
    #[default]
    Solid,
    /// Each part of the file (a product at one placement), all it holds as
    /// one body, named by its placement.
    Part,
}

/// An Import.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Import {
    /// Where the file was read from (Update from File reads it there).
    pub path: PathBuf,
    pub file: FileRef,
    #[serde(default)]
    pub make: ImportMake,
    #[serde(default = "yes")]
    pub hidden: bool,
    #[serde(default)]
    pub sew: bool,
    /// The bodies the file holds, in its order, then those gone from it
    /// that a later feature uses.
    #[serde(default)]
    pub bodies: Vec<ImportBody>,
    /// The bodies unticked, by key.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skip: Vec<String>,
    /// The serial the next body new to the Import takes.
    #[serde(default = "one")]
    pub next: u32,
    /// What the file holds that makes no body, in words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<String>,
    /// What Update from File did not find again, kept while a feature
    /// still holds the reference (its card says so until it is edited).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lost: Vec<LostRef>,
    /// How many times the file was read anew (Update from File): each
    /// read is a change of its own, one undo step, even where the file
    /// had not changed (the app named the step).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub reads: u32,
    /// An algorithmic part's: its copy is the
    /// part's script, and this the set of its arguments it is run with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub algo: Option<ImportSet>,
    /// It stands for a step of another program's file, as the shape the
    /// file keeps of it: why that step is no feature here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed: Option<Unmade>,
}

/// Why a step of another program's file is a fixed shape here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unmade {
    /// No tool makes that kind of step.
    NoTool,
    /// One of its settings has no match in its tool.
    Setting,
    /// A face, an edge or a step it is built on was not found for certain.
    Reference,
    /// Made with its tool it was another shape than the file's.
    Different,
    /// Its tool refused it.
    NotBuilt,
    /// An add-on's script made it, which is not run.
    AddOn,
    /// The file has it as a shape with no steps too.
    NoSteps,
}

/// The set of arguments an Import of an algorithmic part runs its script
/// with: the declared ones not at their default, regular
/// (`cad_core::algo::use_values`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportSet {
    #[serde(default)]
    pub arguments: BTreeMap<String, serde_json::Value>,
}

impl ImportSet {
    /// What a read of it depends on besides the script: its arguments, in
    /// one order.
    pub fn key(&self) -> String {
        serde_json::to_string(&self.arguments).unwrap_or_default()
    }
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

fn yes() -> bool {
    true
}

fn one() -> u32 {
    1
}

/// The id of the body an Import makes under `serial`: its feature in bits
/// 32 to 62 (`maker_of`), the serial below.
pub fn import_body(feature: u64, serial: u32) -> ObjectId {
    ObjectId(MADE | ((feature & 0x7fff_ffff) << 32) | u64::from(serial))
}

impl Import {
    /// What reading the copy depends on.
    pub fn read_key(&self) -> ReadKey {
        ReadKey {
            hash: self.file.hash.clone(),
            make: self.make,
            hidden: self.hidden,
            sew: self.sew,
            stem: stem_of(&self.path),
            algo: self.algo.as_ref().map(ImportSet::key),
        }
    }

    /// The bodies the file holds now, in its order (not those gone).
    pub fn found(&self) -> impl Iterator<Item = &ImportBody> {
        self.bodies.iter().filter(|b| !b.gone)
    }

    pub fn ticked(&self, key: &str) -> bool {
        !self.skip.iter().any(|s| s == key)
    }

    /// The table's entry for body `id` of feature `feature`.
    pub fn body_of(&self, feature: ObjectId, id: ObjectId) -> Option<&ImportBody> {
        self.bodies
            .iter()
            .find(|b| import_body(feature.0, b.serial) == id)
    }
}

/// What the file names nothing is named after: the file's name, without
/// its extension (the file read; the part's copy keeps the name of the
/// first file it held).
pub fn stem_of(path: &std::path::Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Imported".into())
}

/// A file's content's hash, as [`FileRef::hash`] keeps it.
pub fn hash_of(bytes: &[u8]) -> String {
    format!("{:032x}", xxhash_rust::xxh3::xxh3_128(bytes))
}

/// What a read depends on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReadKey {
    pub hash: String,
    pub make: ImportMake,
    pub hidden: bool,
    pub sew: bool,
    pub stem: String,
    /// The copy is an algorithmic part's script, run with these arguments
    /// (`ImportSet::key`).
    pub algo: Option<String>,
}

/// What runs an algorithmic part's script for an Import:
/// the script, its arguments and the build's Stop, to the bodies it makes,
/// each with its elements as the script's part names them. The engine
/// gives it ([`read_scripts_with`]); this crate cannot run a script.
pub type ScriptReader = dyn Fn(&str, &BTreeMap<String, serde_json::Value>, &Cancel) -> Result<Found, ReadError>
    + Send
    + Sync;

static SCRIPT_READER: RwLock<Option<Arc<ScriptReader>>> = RwLock::new(None);

/// What reads an Import's script from now on: the engine's, set as it
/// starts. One for the process: the engine's results cache is its own.
pub fn read_scripts_with(reader: Arc<ScriptReader>) {
    if let Ok(mut r) = SCRIPT_READER.write() {
        *r = Some(reader);
    }
}

/// The copy `bytes`, a script, run with the arguments `key` says.
fn read_script(bytes: &[u8], key: &str, cancel: &Cancel) -> Result<Found, ReadError> {
    let script = std::str::from_utf8(bytes).map_err(|_| ReadError::NotStep {
        message: words::THE_PARTS_COPY_OF_THE_SCRIPT.into(),
        raw: String::new(),
    })?;
    let arguments: BTreeMap<String, serde_json::Value> =
        serde_json::from_str(key).unwrap_or_default();
    let reader = SCRIPT_READER
        .read()
        .ok()
        .and_then(|r| r.clone())
        .ok_or_else(|| ReadError::Empty(words::SCRIPTS_CANNOT_BE_RUN_HERE.into()))?;
    reader(script, &arguments, cancel)
}

/// A file read: its bodies, named as the file names them, and each body's
/// named shape once worked out.
pub struct Read {
    pub found: Found,
    named: Mutex<HashMap<(u64, u32), NamedShape>>,
}

impl std::fmt::Debug for Read {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Read({} bodies)", self.found.bodies.len())
    }
}

impl Read {
    pub fn new(found: Found) -> Read {
        Read {
            found,
            named: Mutex::new(HashMap::new()),
        }
    }

    /// Body `index` of the file as a body of Import `feature` under
    /// `serial`: every element a root, its id from the Import and the
    /// serial and its own geometry and neighbours (cad-topo's roots:
    /// the same file read again names the same), made by the Import.
    pub fn named(&self, feature: u64, serial: u32, index: usize) -> Result<NamedShape, BuildError> {
        if let Some(n) = self
            .named
            .lock()
            .ok()
            .and_then(|m| m.get(&(feature, serial)).cloned())
        {
            return Ok(n);
        }
        let found = self.found.bodies.get(index).ok_or_else(|| {
            BuildError::new(words::DOES_NOT_BUILD, words::ITS_FILE_HOLDS_FEWER_BODIES)
        })?;
        let n = match &found.named {
            Some(src) => renamed_body(feature, serial, src)?,
            None => name_body(feature, serial, &found.shape)?,
        };
        if let Ok(mut m) = self.named.lock() {
            m.insert((feature, serial), n.clone());
        }
        Ok(n)
    }
}

/// A body read from a file, named: its elements roots of Import
/// `feature`'s body `serial`.
pub fn name_body(feature: u64, serial: u32, shape: &Shape) -> Result<NamedShape, BuildError> {
    cad_topo::name(
        feature,
        &format!("import {serial}"),
        &[],
        Operation {
            shape: shape.clone(),
            links: vec![],
            deleted: vec![],
        },
    )
    .map_err(|e| {
        BuildError::new(words::DOES_NOT_BUILD, words::ITS_BODY_COULD_NOT_BE_NAMED)
            .detail(e.to_string())
    })
}

/// A body an algorithmic part's script made, as Import `feature`'s body
/// `serial`: each element's id minted from the Import, the
/// serial and the id the script's part gave it, so the element the script
/// names the same from one set of arguments to the next is the same here, and
/// a later feature's reference to it holds; all of it the Import's making.
pub fn renamed_body(feature: u64, serial: u32, src: &NamedShape) -> Result<NamedShape, BuildError> {
    let ids = |list: &[Element]| -> Vec<Element> {
        list.iter()
            .map(|e| Element {
                id: IdHasher::new("import set")
                    .number(feature)
                    .number(u64::from(serial))
                    .id(e.id)
                    .finish(),
                made_by: feature,
                ambiguous: e.ambiguous,
            })
            .collect()
    };
    NamedShape::from_parts(
        src.shape.clone(),
        ids(&src.faces),
        ids(&src.edges),
        ids(&src.vertices),
        BTreeMap::new(),
    )
    .map_err(|e| {
        BuildError::new(words::DOES_NOT_BUILD, words::ITS_BODY_COULD_NOT_BE_NAMED)
            .detail(e.to_string())
    })
}

/// A shape's elements under ids no reference holds (an unticked body's,
/// shown faint): its topology, without the cost of naming.
pub fn plain_named(feature: u64, shape: Shape) -> Result<NamedShape, BuildError> {
    let fail = |e: String| {
        BuildError::new(words::DOES_NOT_BUILD, words::ITS_BODIES_COULD_NOT_BE_READ).detail(e)
    };
    let t = shape.describe().map_err(|e| fail(e.to_string()))?;
    let ids = |what: &str, n: usize| -> Vec<Element> {
        (0..n)
            .map(|i| Element {
                id: IdHasher::new(what)
                    .number(feature)
                    .number(i as u64)
                    .finish(),
                made_by: feature,
                ambiguous: false,
            })
            .collect()
    };
    NamedShape::from_parts(
        shape,
        ids("unticked face", t.faces.len()),
        ids("unticked edge", t.edges.len()),
        ids("unticked vertex", t.vertices.len()),
        BTreeMap::new(),
    )
    .map_err(|e| fail(e.to_string()))
}

/// How many reads a document keeps (each a file's every body).
const READS_KEPT: usize = 4;

#[derive(Default)]
struct Store {
    files: RwLock<HashMap<String, Arc<[u8]>>>,
    reads: Mutex<Vec<(ReadKey, Arc<Read>)>>,
    /// The Base's blobs parsed, by hash: an undo, a redo
    /// or a rebuild parses nothing twice.
    parsed: RwLock<HashMap<String, NamedShape>>,
}

/// A document's copies of its Imports' files, by hash, and the last reads
/// of them: shared by its builds (on any thread) and its handlers.
#[derive(Clone, Default)]
pub struct Imports(Arc<Store>);

impl std::fmt::Debug for Imports {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let n = self.0.files.read().map(|m| m.len()).unwrap_or(0);
        write!(f, "Imports({n} files)")
    }
}

impl Imports {
    /// Keeps `bytes` as a copy: its hash, of the file as it was read.
    pub fn attach(&self, bytes: Vec<u8>) -> String {
        let hash = hash_of(&bytes);
        self.insert(hash.clone(), bytes.into());
        hash
    }

    /// Keeps a copy under its hash (a file opened). A part's file is kept
    /// as its bodies alone (`cad_files::bodies_only`),
    /// which is all its Import reads, still under the hash of the file as
    /// it was read: the Import names the same copy, reads the same bodies
    /// and builds the same, and a copy kept whole by an earlier save is
    /// kept so from its next open, the model unchanged.
    pub fn insert(&self, hash: String, bytes: Arc<[u8]>) {
        if self.0.files.read().is_ok_and(|m| m.contains_key(&hash)) {
            return;
        }
        let bytes = kept_form(bytes);
        if let Ok(mut m) = self.0.files.write() {
            m.entry(hash).or_insert(bytes);
        }
    }

    pub fn bytes(&self, hash: &str) -> Option<Arc<[u8]>> {
        self.0.files.read().ok()?.get(hash).cloned()
    }

    /// A copy as a save writes it: one kept from a file of before packs has
    /// its bodies in a pack from here on (`cad_files::packed`), here too, so one save does the work and the open
    /// that took it did not.
    pub fn packed(&self, hash: &str, bytes: &Arc<[u8]>) -> Arc<[u8]> {
        let Ok(Some(small)) = cad_files::packed(bytes) else {
            return bytes.clone();
        };
        let small: Arc<[u8]> = small.into();
        if let Ok(mut m) = self.0.files.write()
            && let Some(kept) = m.get_mut(hash)
        {
            *kept = small.clone();
        }
        small
    }

    /// Every copy, by hash.
    pub fn files(&self) -> Vec<(String, Arc<[u8]>)> {
        self.0
            .files
            .read()
            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default()
    }

    /// The body a Base's blob holds, parsed once and kept by its hash.
    pub fn shape(&self, hash: &str) -> Result<NamedShape, String> {
        if let Some(n) = self.0.parsed.read().ok().and_then(|m| m.get(hash).cloned()) {
            return Ok(n);
        }
        let bytes = self
            .bytes(hash)
            .ok_or_else(|| words::the_parts_copy_of_its_shape(hash).to_string())?;
        let n = crate::base::decode(&bytes)?;
        if let Ok(mut m) = self.0.parsed.write() {
            m.insert(hash.to_owned(), n.clone());
        }
        Ok(n)
    }

    /// Keeps a body as a Base's blob: its bytes under their hash, and the
    /// body itself as parsed (it is what the blob reads back as). The
    /// hash and the blob's size.
    pub fn keep_shape(&self, n: &NamedShape) -> Result<(String, u64), String> {
        let bytes = crate::base::encode(n)?;
        let size = bytes.len() as u64;
        let hash = self.attach(bytes);
        if let Ok(mut m) = self.0.parsed.write() {
            m.entry(hash.clone()).or_insert_with(|| n.clone());
        }
        Ok((hash, size))
    }

    /// Lets go of every copy and parsed shape `keep` does not name: what
    /// no step of the history, no row and no Import names any longer. A
    /// save in flight holds its own copies of what it writes.
    pub fn retain(&self, keep: &std::collections::HashSet<String>) {
        if let Ok(mut m) = self.0.files.write() {
            m.retain(|h, _| keep.contains(h));
        }
        if let Ok(mut m) = self.0.parsed.write() {
            m.retain(|h, _| keep.contains(h));
        }
    }

    /// Whether it holds any Base's body parsed: a Base was made here, so
    /// its blobs may need letting go of.
    pub fn has_shapes(&self) -> bool {
        self.0.parsed.read().is_ok_and(|m| !m.is_empty())
    }

    /// The bytes it holds, copies and blobs alike.
    pub fn held(&self) -> u64 {
        self.0
            .files
            .read()
            .map(|m| m.values().map(|b| b.len() as u64).sum())
            .unwrap_or(0)
    }

    /// The read of `key` kept, if it is.
    pub fn kept(&self, key: &ReadKey) -> Option<Arc<Read>> {
        let mut reads = self.0.reads.lock().ok()?;
        let at = reads.iter().position(|(k, _)| k == key)?;
        // the newest last
        let entry = reads.remove(at);
        let r = entry.1.clone();
        reads.push(entry);
        Some(r)
    }

    /// Keeps a read as `key`'s.
    pub fn keep(&self, key: ReadKey, read: Arc<Read>) {
        if let Ok(mut reads) = self.0.reads.lock() {
            reads.retain(|(k, _)| *k != key);
            reads.push((key, read));
            while reads.len() > READS_KEPT {
                reads.remove(0);
            }
        }
    }

    /// The copy `key` names read (kept, else read now): `progress` hears
    /// how far the read is, `cancel` stops it.
    pub fn read(
        &self,
        key: &ReadKey,
        file_name: &str,
        cancel: &Cancel,
        progress: Option<&mut dyn FnMut(f64)>,
    ) -> Result<Arc<Read>, ReadError> {
        if let Some(r) = self.kept(key) {
            return Ok(r);
        }
        let bytes = self.bytes(&key.hash).ok_or_else(|| ReadError::NotStep {
            message: words::the_parts_copy_of_file_name(file_name),
            raw: words::no_file_of_hash_hash(&key.hash).english(),
        })?;
        let found = if let Some(algo) = &key.algo {
            read_script(&bytes, algo, cancel)?
        } else if crate::base::is_blob(&bytes) {
            read_surface(&bytes, file_name)?
        } else if is_cad(&bytes) {
            read_part(&bytes, file_name)?
        } else {
            crate::step::read(
                &bytes,
                file_name,
                &key.stem,
                key.make,
                ReadOptions {
                    hidden: key.hidden,
                    sew: key.sew,
                },
                cancel,
                progress,
            )?
        };
        let read = Arc::new(Read::new(found));
        self.keep(key.clone(), read.clone());
        Ok(read)
    }
}

/// What [`read_surface`] names the one body it reads.
pub const SURFACE_KEY: &str = "Surface";

/// A surface another part offers, as a copy of it is kept (`base::encode`): one body, its elements by the ids they have in that part,
/// so what is built on the copy finds them again after an Update.
fn read_surface(bytes: &[u8], file_name: &str) -> Result<Found, ReadError> {
    let n = crate::base::decode(bytes).map_err(|raw| ReadError::NotStep {
        message: words::file_name_could_not_be_read(file_name),
        raw,
    })?;
    Ok(Found {
        bodies: vec![FoundShape {
            name: SURFACE_KEY.into(),
            kind: BodyKind::Surface,
            shape: n.shape.clone(),
            named: Some(n),
            material: None,
            finish: None,
            source: None,
        }],
        skipped: vec![],
    })
}

/// Whether a copy is a CAD file (a zip, as `cad-files` writes
/// it) rather than STEP (a text file that starts `ISO-10303-21`).
pub fn is_cad(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
}

/// A copy as a part keeps it: a part's file its bodies alone
/// ([`Imports::insert`]), anything else as it is. A file that cannot be
/// read is kept as it is, for its Import to say why.
pub fn kept_form(bytes: Arc<[u8]>) -> Arc<[u8]> {
    match cad_files::bodies_only(&bytes) {
        Ok(Some(slim)) => slim.into(),
        _ => bytes,
    }
}

/// Whether `bytes` is a whole copy of hash `hash`: its own bytes' hash, or
/// a part's file kept as its bodies alone ([`kept_form`]) that reads back
/// whole, each entry to its checksum (its hash is the file's it was cut
/// from, so its own bytes cannot be held to it).
pub fn sound_copy(hash: &str, bytes: &[u8]) -> bool {
    hash_of(bytes) == hash
        || (is_cad(bytes)
            && matches!(cad_files::bodies_only(bytes), Ok(None))
            && cad_files::from_bytes(bytes).is_ok())
}

/// A CAD part's bodies as its file keeps them (`results/<body>.bin`):
/// each under its name in the part, made unique in the file ("Body 2"
/// after a second "Body"), solid or surface as it was there, with the
/// material its manifest says it is made of and its id there. Its features
/// are not rebuilt: what it was when last saved is what comes in, as an
/// assembly takes it. An assembly or a drawing is refused: Import takes a
/// part; so is a part with no bodies. The options (`make`, `hidden`,
/// `sew`) are STEP's and change nothing here.
pub fn read_part(bytes: &[u8], file_name: &str) -> Result<Found, ReadError> {
    let not_read = |raw: String| ReadError::NotStep {
        message: words::file_name_could_not_be_read(file_name),
        raw,
    };
    let f = cad_files::from_bytes(bytes).map_err(|why| not_read(why.english()))?;
    match f.meta.kind.as_str() {
        "part" | "" => {}
        "assembly" => {
            return Err(ReadError::Empty(words::file_name_is_an_assembly_import(
                file_name,
            )));
        }
        "drawing" => {
            return Err(ReadError::Empty(words::file_name_is_a_drawing_import(
                file_name,
            )));
        }
        other => return Err(not_read(words::its_kind_is_other(other).english())),
    }
    let mut taken = std::collections::HashSet::new();
    let mut bodies = Vec::with_capacity(f.results.len());
    for r in &f.results {
        let base = if r.label.trim().is_empty() {
            r.name.clone()
        } else {
            r.label.clone()
        };
        let mut name = base.clone();
        let mut n = 2;
        while !taken.insert(name.clone()) {
            name = format!("{base} {n}");
            n += 1;
        }
        let shape = Shape::from_binary(&r.shape).map_err(|e| ReadError::NotStep {
            message: words::file_name_s_body_base_could(&base, file_name),
            raw: e.to_string(),
        })?;
        bodies.push(FoundShape {
            name,
            kind: if r.kind == "surface" {
                BodyKind::Surface
            } else {
                BodyKind::Solid
            },
            shape,
            named: None,
            // what it is made of there
            material: r.material.clone(),
            finish: r.finish.clone(),
            source: Some(r.id),
        });
    }
    if bodies.is_empty() {
        return Err(ReadError::Empty(words::file_name_holds_no_bodies_there(
            file_name,
        )));
    }
    Ok(Found {
        bodies,
        skipped: vec![],
    })
}

/// Builds an Import: its copy read (kept, or read again), each body the
/// table has for the file's bodies made under its id, ticked ones bodies
/// of the part, unticked ones in its tool (shown faint while it is
/// edited, never a body).
pub fn build(id: u64, x: &Import, imports: &Imports, cancel: &Cancel) -> Result<Built, BuildError> {
    let read = imports
        .read(&x.read_key(), &x.file.name, cancel, None)
        .map_err(|e| match e {
            ReadError::Stopped => BuildError::cancelled(),
            ReadError::NotStep { message, raw } => {
                BuildError::new(words::DOES_NOT_BUILD, message).detail(raw)
            }
            ReadError::Empty(m) => BuildError::new(words::DOES_NOT_BUILD, m),
        })?;
    let serials: HashMap<&str, u32> = x.found().map(|b| (b.key.as_str(), b.serial)).collect();
    let mut ticked: Vec<(usize, u32)> = vec![];
    let mut unticked: Vec<&FoundShape> = vec![];
    for (i, b) in read.found.bodies.iter().enumerate() {
        let Some(&serial) = serials.get(b.name.as_str()) else {
            return Err(BuildError::new(
                words::DOES_NOT_BUILD,
                words::name_holds_a_body_it_did(&x.file.name, &b.name),
            ));
        };
        if x.ticked(&b.name) {
            ticked.push((i, serial));
        } else {
            unticked.push(b);
        }
    }
    use rayon::prelude::*;
    let named: Vec<Result<Body, BuildError>> = ticked
        .par_iter()
        .map(|&(i, serial)| {
            if cancel.is_cancelled() {
                return Err(BuildError::cancelled());
            }
            Ok(Body {
                id: import_body(id, serial),
                changed_by: ObjectId(id),
                from: None,
                shape: read.named(id, serial, i)?,
                sheet: None,
            })
        })
        .collect();
    let bodies = named
        .into_iter()
        .collect::<Result<Vec<Body>, BuildError>>()?;
    let tool = if unticked.is_empty() {
        None
    } else {
        let c = Shape::compound(unticked.iter().map(|b| &b.shape)).map_err(|e| {
            BuildError::new(words::DOES_NOT_BUILD, words::ITS_BODIES_COULD_NOT_BE_READ)
                .detail(e.to_string())
        })?;
        Some(plain_named(id, c)?)
    };
    Ok(Built::Solid {
        bodies: Bodies(bodies),
        tool,
        verdicts: vec![],
        refs: vec![],
        regions: None,
        gaps: vec![],
        pieces: None,
        met: vec![],
    })
}

/// The table for a file read anew: each body read (`found`, in order)
/// paired with the table's (`was`) or new, and the serials; by `pair`'s
/// verdicts (`Some(i)`: it is `was[i]`). A body new to the Import takes
/// the next name `names` gives.
pub fn table_of(
    found: &Found,
    pairs: &[Option<usize>],
    was: &[ImportBody],
    next: u32,
    names: &mut dyn FnMut() -> String,
) -> (Vec<ImportBody>, u32) {
    let mut next = next;
    let bodies = found
        .bodies
        .iter()
        .zip(pairs)
        .map(|(b, p)| {
            let (serial, name) = match p {
                Some(i) => (was[*i].serial, was[*i].name.clone()),
                None => {
                    let s = next;
                    next += 1;
                    (s, names())
                }
            };
            ImportBody {
                key: b.name.clone(),
                serial,
                name,
                kind: b.kind,
                gone: false,
            }
        })
        .collect();
    (bodies, next)
}

/// The names the bodies of a document's Imports go by, as FreeCAD names
/// new objects of one kind: "Imported", then "Imported001" on, each after
/// the highest taken (`taken`: those the document's Imports hold).
pub fn body_names(taken: impl IntoIterator<Item = String>) -> impl FnMut() -> String {
    let mut top: Option<u32> = None;
    for n in taken {
        let k = if n == "Imported" {
            Some(0)
        } else {
            n.strip_prefix("Imported")
                .and_then(|d| d.parse::<u32>().ok())
        };
        if let Some(k) = k {
            top = Some(top.map_or(k, |t| t.max(k)));
        }
    }
    move || {
        let k = top.map_or(0, |t| t + 1);
        top = Some(k);
        if k == 0 {
            "Imported".to_owned()
        } else {
            format!("Imported{k:03}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file_of(kind: &str) -> Vec<u8> {
        cad_files::to_bytes(&cad_files::CadFile {
            meta: cad_files::Meta {
                format: cad_files::FORMAT,
                engine: "test".into(),
                uid: "u".into(),
                kind: kind.into(),
                stamp: String::new(),
                geometry: None,
            },
            document: cad_files::Json(b"{}".to_vec()),
            results: vec![],
            features: None,
            app: Default::default(),
            thumbnail: None,
            files: Default::default(),
            configurations: vec![],
            properties: Default::default(),
            numbers: Default::default(),
            interface: Default::default(),
            holes: Default::default(),
            body_checks: Default::default(),
            roles: Default::default(),
            script: None,
            inside: Default::default(),
        })
        .expect("written")
    }

    /// A part's copy is kept as its bodies alone under the hash of the file
    /// it was taken from, which no hash of its own bytes
    /// can be held to: it is sound when it reads back whole, each entry to
    /// its checksum, and not when it is cut short. Any other copy is kept
    /// whole and is sound by its own hash alone.
    #[test]
    fn a_part_is_kept_as_its_bodies_and_sound_by_the_file_it_came_from() {
        let mut whole = cad_files::from_bytes(&file_of("part")).unwrap();
        whole.document = cad_files::Json(br#"{"objects": {}}"#.to_vec());
        whole.thumbnail = Some(vec![0x89, b'P', b'N', b'G']);
        let whole = cad_files::to_bytes(&whole).unwrap();
        let hash = hash_of(&whole);
        let kept = kept_form(whole.clone().into());
        assert!(
            kept.len() < whole.len(),
            "{} of {}",
            kept.len(),
            whole.len()
        );
        assert_ne!(hash_of(&kept), hash);
        assert!(sound_copy(&hash, &whole));
        assert!(sound_copy(&hash, &kept));
        assert!(!sound_copy(&hash, &kept[..kept.len() / 2]));
        assert_eq!(*kept_form(kept.clone()), *kept, "kept as it is again");
        // the store keeps it so, under the file's hash
        let store = Imports::default();
        assert_eq!(store.attach(whole.clone()), hash);
        assert_eq!(store.bytes(&hash).as_deref(), Some(&*kept));
        // an assembly and a STEP file whole, sound by their own hash alone
        let a = file_of("assembly");
        assert_eq!(*kept_form(a.clone().into()), *a);
        let step = b"ISO-10303-21;\nHEADER;".to_vec();
        assert_eq!(*kept_form(step.clone().into()), *step);
        assert!(sound_copy(&hash_of(&step), &step));
        assert!(!sound_copy(&hash, &step));
    }

    /// Import takes a part: an assembly's or a drawing's file is refused
    /// by what it is, a part with no bodies as having nothing to bring,
    /// and a file that is no `.vola` is read as STEP.
    #[test]
    fn a_cad_file_imports_only_as_a_part_with_bodies() {
        let a = file_of("assembly");
        assert!(is_cad(&a));
        let said = |r: Result<Found, ReadError>| match r {
            Err(e) => e.to_string(),
            Ok(_) => "read".into(),
        };
        assert_eq!(
            said(read_part(&a, "Frame.vola")),
            "Frame.vola is an assembly. Only a part can be imported."
        );
        assert_eq!(
            said(read_part(&file_of("drawing"), "Frame.vola")),
            "Frame.vola is a drawing. Only a part can be imported."
        );
        assert!(
            said(read_part(&file_of("part"), "Plate.vola")).contains("does not contain any bodies")
        );
        assert!(!is_cad(b"ISO-10303-21;\nHEADER;"));
    }
}
