//! # cad-files
//!
//! `.vola`, the app's native file: a zip, written to a temporary file
//! beside its place and renamed onto it, so a crash never leaves half a
//! file, and read whole or refused, so a file is never half read:
//!
//! - `manifest.json`, the manifest: format version, engine version,
//!   document uid and kind, this save's stamp, the bodies whose results
//!   the file keeps, and every other entry with its size and checksum
//!   (xxh3): an entry missing, cut, damaged or not listed refuses the
//!   file, saying which (FreeCAD matched its side files by order and
//!   skipped one that failed to read, Base/Reader.cpp:439-505);
//! - `document.json`: the model (objects, typed fields, links with
//!   element references, timeline and rollback bar, variables, the
//!   document's attributes: bodies' names and looks);
//!   every file it links (an assembly's parts, an Import's source, a
//!   drawing's models) kept relative to the file's folder, never as an
//!   absolute path ([`paths`]), as in `app/`;
//! - `results/<body>.bin` and `results/<body>.ids`: each body's final
//!   shape (OCCT's binary BRep) and its element ids, so an assembly or a
//!   drawing loads the part without rebuilding it; and for a sheet metal
//!   body `results/<body>.flat`, its flat as a drawing draws it (JSON), which a reader that does not know it passes by;
//! - `features.bin` and `features.json`: the features' results in one
//!   binary shape set (a compound: what features share is written once)
//!   and which of its shapes is whose, so opening builds nothing;
//! - `configurations/<id>/`: what each configuration that is not the one
//!   showing came to when it was last built, listed in the
//!   manifest with the fingerprint it was built from: `<body>.bin` and
//!   `<body>.ids` for each body unlike the one showing's (a body of the same
//!   version is the one in `results/`), with `<body>.flat` beside them for a
//!   sheet metal body (its flat in that configuration), and `features.bin` and
//!   `features.json` for the features' results unlike the one showing's.
//!   Never read with the file: only when that configuration is shown or
//!   used ([`read_configuration`]), and checked then;
//! - `app/<section>.json`: what only the app holds (its sections);
//! - `files/<hash>`: the files the part keeps a copy of (an Import's STEP file), each by its
//!   content's hash, as the model names it; a part's file is kept as its bodies alone
//!   ([`bodies_only`]), still under the hash of the whole file read;
//! - `script.rb`: an algorithmic part's script, as plain text a person can
//!   read in the zip;
//! - `inside/<uid>.vola`: the parts and sub-assemblies an assembly keeps in
//!   its own file, each a whole file of this crate's, and those kept in it in
//!   turn inside that;
//! - `thumbnail.png`.
//!
//! The geometry among these (`results/`'s shapes and ids, the features'
//! results, the configurations' entries, the copies of files that are not
//! zips) is not entries of the zip but members of its packs, `bodies.zst`,
//! `features.zst`, `configurations/<id>.zst` and `files.zst`: compressed
//! together, since it repeats itself far apart ([`packs`]).
//! The manifest lists a member as it does an entry, by the name above, and
//! which pack it is in; [`every_entry`] gives them all.
//!
//! This crate knows the layout, not OCCT: shapes come and go as bytes.
//! Format 2 (no packs, every entry the zip's) and format 1 (no checksums,
//! no stamp) still read.
//!
//! ## Licence
//!
//! LGPL-2.1-or-later. Copyright (C) 2026 The Volastra authors.
//!
//! Parts are ported from FreeCAD (its `src/App`) and changed since. FreeCAD's code in them is
//! copyright (c) Juergen Riegel, Werner Mayer, Victor Titov (DeepSOIC), Nathan Miller,
//! Jan Rheinländer, Zheng Lei (realthunder), Uwe Stöhr, Eivind Kvedalen, the FreeCAD
//! Project Association and FreeCAD's other authors.

pub mod as_it_was;
mod packs;
pub mod paths;

use cad_brand::older;
use cad_words::Text;
use cad_words::files::lib as words;
use packs::{Members, Pack, Packs};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// The format this crate writes. 1: its entries not listed. 2: each
/// listed with its checksum. 3: its geometry in packs ([`packs`]).
pub const FORMAT: u32 = 3;

/// The format of a file with documents kept inside it
/// ([`CadFile::inside`]): 3 with those. Said only by a file that has
/// some, so that a version which does not know them refuses it rather than
/// saving it without them.
pub const INSIDE_FORMAT: u32 = 4;

/// The manifest's name.
pub const MANIFEST: &str = "manifest.json";

/// How a zip starts.
const ZIP: &[u8] = b"PK\x03\x04";

/// An entry's size and checksum, as the manifest lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sum {
    pub size: u64,
    /// xxh3 (64 bits), in hex.
    pub xxh3: String,
}

impl Sum {
    pub fn of(bytes: &[u8]) -> Sum {
        Sum {
            size: bytes.len() as u64,
            xxh3: format!("{:016x}", xxhash_rust::xxh3::xxh3_64(bytes)),
        }
    }
}

/// An entry's JSON as its bytes: parsed when and into what its reader
/// wants (a document's model straight into its types, a body's ids only by
/// whoever reads that body), never through an intermediate value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Json(pub Vec<u8>);

impl Json {
    pub fn of<T: Serialize + ?Sized>(v: &T) -> Json {
        Json(serde_json::to_vec(v).unwrap_or_default())
    }

    /// [`Json::of`] a list, its entries written side by side: the same bytes,
    /// for a list of much (a part's every feature's ids).
    pub fn of_list<T: Serialize + Sync>(all: &[T]) -> Json {
        use rayon::prelude::*;
        let each: Result<Vec<Vec<u8>>, _> = all.par_iter().map(serde_json::to_vec).collect();
        let Ok(each) = each else {
            return Json::default();
        };
        let size = each.iter().map(|e| e.len() + 1).sum::<usize>() + 2;
        let mut out = Vec::with_capacity(size);
        out.push(b'[');
        for (k, e) in each.iter().enumerate() {
            if k > 0 {
                out.push(b',');
            }
            out.extend_from_slice(e);
        }
        out.push(b']');
        Json(out)
    }

    pub fn parse<T: serde::de::DeserializeOwned>(&self) -> Result<T, serde_json::Error> {
        serde_json::from_slice(&self.0)
    }

    pub fn value(&self) -> Result<serde_json::Value, serde_json::Error> {
        self.parse()
    }
}

/// What `manifest.json` says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    pub format: u32,
    /// The engine that wrote it, for people.
    pub engine: String,
    /// The document's lasting identity.
    pub uid: String,
    /// `part`, `assembly`, `drawing`.
    pub kind: String,
    /// This save's own identity: a journal started at this save names it,
    /// and never replays onto another.
    #[serde(default)]
    pub stamp: String,
    /// The geometry engine version its kept results were built by
    /// (`cad_features::GEOMETRY_ENGINE`): an open
    /// that must rebuild says which it upgrades from. None in a file from
    /// before it was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<u32>,
}

/// A body's entry in the manifest: its lasting id, its name and label,
/// its kind, and where its result is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BodyEntry {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub label: String,
    /// `solid` or `surface`.
    #[serde(default)]
    pub kind: String,
    /// This state of it, as the part's engine names it when it publishes
    /// it: an assembly holding this version need not read it again.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    /// The material and finish the user gave it, by the entry's id (a name in a
    /// file from before ids):
    /// what an assembly using the part shows it in, without reading the
    /// part's model. None in a file from before them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<String>,
    /// The body (its `name`) it was made from (`Body::from`: a piece, a
    /// copy, a Mirror image), so what a display state sets of that one an
    /// assembly shows on this one too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

/// Each solid body's part number and description in one configuration, by
/// the body's name: what a BOM lists for a body that went
/// into an assembly as a part of its own. Empty for a part of one body.
pub type BodyNumbers = BTreeMap<String, [String; 2]>;

/// What [`read_results`] takes of a file.
#[derive(Clone, Debug)]
pub struct ResultsRead {
    pub meta: Meta,
    pub results: Vec<BodyResult>,
    /// Its `file` section: the name it gives itself.
    pub section: Option<serde_json::Value>,
    /// Its `view` section: what the app saved as hidden in it.
    pub view: Option<serde_json::Value>,
    /// Its `display_states` and `materials` sections, unread: what an
    /// assembly using it shows of it.
    pub display_states: Option<serde_json::Value>,
    pub materials: Option<serde_json::Value>,
    /// Its `own_looks` section, unread: its own materials and finishes, which
    /// a configuration not showing at the save may use.
    pub own_looks: Option<serde_json::Value>,
    /// Its configurations as its manifest lists them, none read.
    pub configurations: Vec<ConfigurationResults>,
    /// What its properties come to as it was saved ([`CadFile::properties`]).
    pub properties: BTreeMap<String, String>,
    /// Its bodies' numbers as it was saved ([`CadFile::numbers`]).
    pub numbers: BodyNumbers,
    /// [`CadFile::body_checks`].
    pub body_checks: Option<serde_json::Value>,
    /// [`CadFile::roles`].
    pub roles: Option<BTreeMap<u64, String>>,
    /// [`CadFile::interface`].
    pub interface: serde_json::Value,
    /// [`CadFile::holes`].
    pub holes: serde_json::Value,
}

/// A body's final result.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyResult {
    /// Its name in the file (`results/<name>.bin`): its object's.
    pub name: String,
    /// Its lasting id in the document (the object that first made it).
    pub id: u64,
    pub label: String,
    pub kind: String,
    /// This state of it ([`BodyEntry::version`]); empty in a file from
    /// before versions, whoever reads it naming it by its bytes.
    pub version: String,
    pub shape: Vec<u8>,
    /// Its element ids.
    pub ids: Json,
    /// Its material and finish ([`BodyEntry::material`]).
    pub material: Option<String>,
    pub finish: Option<String>,
    /// The body it was made from ([`BodyEntry::from`]).
    pub from: Option<String>,
    /// A sheet metal body's flat as a drawing draws it
    /// (`results/<name>.flat`); none in a file from before them.
    pub flat: Option<Json>,
}

/// What a file keeps of a configuration that was not showing when it was
/// saved: how it stood, its bodies, and its entries.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfigurationResults {
    pub id: u64,
    pub name: String,
    /// The one a new use of the part shows.
    pub default: bool,
    /// The one that was showing: the file's `results/` and `features` are
    /// its, and it has no entries of its own.
    pub showing: bool,
    /// The fingerprint of the document as that configuration when it was
    /// built, in hex: unlike the document's now, it is out of date. Empty:
    /// not kept (it was out of date when the file was saved), and whoever
    /// uses it builds it.
    pub fingerprint: String,
    /// How many of its features failed.
    pub failed: u64,
    /// Its bodies in order. One whose version is a body's of `results/` has
    /// no entries of its own: it is that one.
    pub bodies: Vec<BodyEntry>,
    /// Its entries by their names under `configurations/<id>/`; none: not
    /// read (a file as [`read`] gives it), in the file still.
    pub entries: Option<BTreeMap<String, Vec<u8>>>,
    /// What the part's properties come to in it, by key, empty where unset: an assembly using it reads them from here.
    pub properties: BTreeMap<String, String>,
    /// Its bodies' numbers in it.
    pub numbers: BodyNumbers,
    /// Made to show something, not a product: what uses
    /// the part reads it from here, its document not open.
    pub display_only: bool,
    /// [`CadFile::interface`] in it.
    pub interface: serde_json::Value,
    /// [`CadFile::holes`] in it.
    pub holes: serde_json::Value,
}

/// A configuration's entry in the manifest.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct ConfigurationEntry {
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    default: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    showing: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    fingerprint: String,
    #[serde(default)]
    failed: u64,
    #[serde(default)]
    bodies: Vec<BodyEntry>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    properties: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    numbers: BodyNumbers,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    display_only: bool,
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    interface: serde_json::Value,
    /// [`CadFile::holes`].
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    holes: serde_json::Value,
}

/// The folder a configuration's entries are in.
fn configuration_folder(id: u64) -> String {
    format!("configurations/{id}/")
}

/// Everything a `.vola` holds.
#[derive(Clone, Debug, PartialEq)]
pub struct CadFile {
    pub meta: Meta,
    pub document: Json,
    pub results: Vec<BodyResult>,
    /// The features' results: one compound's bytes and its index.
    pub features: Option<(Vec<u8>, Json)>,
    pub app: BTreeMap<String, serde_json::Value>,
    pub thumbnail: Option<Vec<u8>>,
    /// The files the part keeps a copy of, by their content's hash.
    pub files: BTreeMap<String, Vec<u8>>,
    /// What it keeps of each configuration that was not showing.
    pub configurations: Vec<ConfigurationResults>,
    /// What the part's properties come to as it is saved (the configuration
    /// showing's), by key, empty where unset: what an
    /// assembly using it reads, without reading its document.
    pub properties: BTreeMap<String, String>,
    /// Its bodies' numbers as it is saved (the configuration showing's): what an assembly's BOM reads of a body component.
    pub numbers: BodyNumbers,
    /// What the checks of its bodies' numbers found as it was saved, over
    /// every configuration (the engine's `BodyChecks`, unread): what an Add
    /// to Imbrex of an assembly reads of a part not open, which otherwise
    /// had to open it to find bodies of different shapes given one number. None for a part of one body, and in a
    /// file from before them.
    pub body_checks: Option<serde_json::Value>,
    /// What its bodies are where they are not pieces of it, by lasting id
    /// (`own`, its own part; `helper`, a modelling
    /// helper): what a user of the part reads to leave its helpers out and
    /// offer its own parts, without reading its document. None in a file
    /// from before them: what it kept of its bodies' numbers and their
    /// checks numbered every solid, and is not read as the part's now.
    pub roles: Option<BTreeMap<u64, String>>,
    /// The sketches and planes it offers to other parts, each whole, and what
    /// it uses of theirs, unread (the engine's
    /// `WholeInterface`; null: neither): what an assembly using the part
    /// reads of them, without its document.
    pub interface: serde_json::Value,
    /// What its Hole features made, unread (the engine's `PublishedHole`s):
    /// what a drawing's hole callouts read. Null in a file from before them.
    pub holes: serde_json::Value,
    /// An algorithmic part's script (`script.rb`).
    pub script: Option<String>,
    /// The parts and sub-assemblies an assembly keeps in its own file, each
    /// a whole file's bytes, by its document's uid. Those
    /// kept inside one of them are inside its bytes.
    pub inside: BTreeMap<String, Vec<u8>>,
}

/// The entry of a document kept inside a file, by its uid.
fn inside_entry(uid: &str) -> String {
    format!("{INSIDE}{uid}.{}", cad_brand::STORE_EXT)
}

/// The folder of those entries.
const INSIDE: &str = "inside/";

/// An algorithmic part's script's entry.
pub const SCRIPT: &str = "script.rb";

/// The manifest as written.
#[derive(Serialize, Deserialize)]
struct Manifest {
    #[serde(flatten)]
    meta: Meta,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    bodies: Vec<BodyEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    configurations: Vec<ConfigurationEntry>,
    /// What the properties come to as saved ([`CadFile::properties`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    properties: BTreeMap<String, String>,
    /// Its bodies' numbers as saved ([`CadFile::numbers`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    numbers: BodyNumbers,
    /// [`CadFile::body_checks`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    body_checks: Option<serde_json::Value>,
    /// [`CadFile::roles`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    roles: Option<BTreeMap<u64, String>>,
    /// [`CadFile::interface`].
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    interface: serde_json::Value,
    /// [`CadFile::holes`].
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    holes: serde_json::Value,
    /// Every other entry (format 2 on), those in packs by their own names.
    #[serde(default)]
    entries: Option<BTreeMap<String, Sum>>,
    /// Which of them are in packs, and where (format 3).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    packs: Packs,
}

/// Why a file could not be written or read, in the app's words.
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error("{}", cad_words::files::lib::name_could_not_be_written_why(.name, .why.clone()))]
    Write { name: String, why: cad_words::Text },
    #[error("{}", cad_words::files::lib::name_could_not_be_read_why(.name, .why.clone()))]
    Read { name: String, why: cad_words::Text },
}

impl FileError {
    /// What the user reads, kept as the catalogue's words so it follows the
    /// language when shown later.
    pub fn text(&self) -> Text {
        match self {
            Self::Write { name, why } => words::name_could_not_be_written_why(name, why.clone()),
            Self::Read { name, why } => words::name_could_not_be_read_why(name, why.clone()),
        }
    }
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// The longest name a folder takes (macOS's and Linux's `NAME_MAX`).
const NAME_MAX: usize = 255;

/// Where a file is written before it is renamed onto `path`: beside it,
/// so the rename stays on one disk, hidden, named for the file and the
/// process. A name too long for the folder with that added keeps its start
/// and a hash of the rest.
pub fn temporary(path: &Path) -> PathBuf {
    beside(path, "tmp")
}

/// A hidden name beside `path` for this process, ending `.<tail>`.
fn beside(path: &Path, tail: &str) -> PathBuf {
    let own = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tail = format!(".{}.{tail}", std::process::id());
    let name = if 1 + own.len() + tail.len() <= NAME_MAX {
        format!(".{own}{tail}")
    } else {
        let mut cut = 64.min(own.len());
        while !own.is_char_boundary(cut) {
            cut -= 1;
        }
        format!(
            ".{}.{:016x}{tail}",
            &own[..cut],
            xxhash_rust::xxh3::xxh3_64(own.as_bytes())
        )
    };
    path.with_file_name(name)
}

/// The paths being written in this process: one writer of a path at a
/// time, so two never share its temporary file (one's half file renamed
/// in place, or a write failing).
static WRITING: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
static WRITTEN: std::sync::Condvar = std::sync::Condvar::new();

/// A file written beside its place, not yet renamed onto it: what a save
/// does on its worker, the rename left to [`Staged::place`] (the engine
/// renames on its own thread, after it has started the journal that
/// follows the file). Dropped unplaced, the temporary file goes. The path
/// is the writer's until then.
#[derive(Debug)]
pub struct Staged {
    path: PathBuf,
    tmp: PathBuf,
    placed: bool,
}

impl Staged {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Renames the file onto its place.
    pub fn place(mut self) -> Result<(), String> {
        self.placed = true;
        std::fs::rename(&self.tmp, &self.path).map_err(|e| {
            let _ = std::fs::remove_file(&self.tmp);
            e.to_string()
        })
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        if !self.placed {
            let _ = std::fs::remove_file(&self.tmp);
        }
        let mut w = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        w.retain(|p| *p != self.path);
        WRITTEN.notify_all();
    }
}

/// Writes `bytes` to `path`'s temporary file, waiting for another writer
/// of the path in this process to finish first: a thread holding a
/// `Staged` of a path never stages the path again before it is placed or
/// dropped (it would wait for itself).
pub fn stage(path: &Path, bytes: &[u8]) -> Result<Staged, String> {
    {
        let mut w = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        while w.iter().any(|p| p == path) {
            w = WRITTEN.wait(w).unwrap_or_else(|e| e.into_inner());
        }
        w.push(path.to_owned());
    }
    let staged = Staged {
        path: path.to_owned(),
        tmp: temporary(path),
        placed: false,
    };
    // Not flushed to the disk before the rename (`sync_all` is a full
    // flush of the drive on macOS, milliseconds): what the rename keeps
    // from is a crash of the engine or the app half way through writing,
    // which never leaves half a file now. FreeCAD writes in place, so a
    // crash mid-save truncates the file it replaces.
    let written = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&staged.tmp)?;
        f.write_all(bytes)?;
        Ok(())
    })();
    match written {
        Ok(()) => Ok(staged),
        Err(e) => Err(e.to_string()),
    }
}

/// The file at `from` written to `to`, in another folder, each file it
/// links found from there as it was found from its own folder. Links are kept relative to a file's folder
/// ([`paths`]), so a version's file copied out of Imbrex's cache as it is
/// lost the parts it uses. Only the links change. A file that is not a
/// package (an algorithmic part's script) links nothing and is copied as
/// it is.
pub fn copy_to(from: &Path, to: &Path) -> Result<(), FileError> {
    let copied = |r: std::io::Result<u64>| {
        r.map(|_| ()).map_err(|e| FileError::Write {
            name: name_of(to),
            why: said(e),
        })
    };
    let (Some(src), Some(dst)) = (from.parent(), to.parent()) else {
        return copied(std::fs::copy(from, to));
    };
    let Ok(mut f) = read(from) else {
        return copied(std::fs::copy(from, to));
    };
    let damaged = |e: serde_json::Error| FileError::Read {
        name: name_of(from),
        why: words::its_document_is_damaged_e(&e),
    };
    let mut document = f.document.value().map_err(damaged)?;
    paths::to_absolute(&mut document, src);
    paths::to_relative(&mut document, dst);
    f.document = Json::of(&document);
    for section in f.app.values_mut() {
        paths::to_absolute(section, src);
        paths::to_relative(section, dst);
    }
    f.interfaces(&|v| {
        paths::to_absolute(v, src);
        paths::to_relative(v, dst);
    });
    write(to, &f)
}

impl CadFile {
    /// `change` made to the interface the manifest lists, its own and each
    /// configuration's: they name the parts items were copied from, so their
    /// links go as the model's do ([`paths`]).
    pub fn interfaces(&mut self, change: &dyn Fn(&mut serde_json::Value)) {
        change(&mut self.interface);
        for c in &mut self.configurations {
            change(&mut c.interface);
        }
    }
}

/// Writes `file` to `path`: the whole zip to a temporary file beside it,
/// then renamed over `path`. A failure leaves `path` as it was.
pub fn write(path: &Path, file: &CadFile) -> Result<(), FileError> {
    stage_file(path, file)?
        .place()
        .map_err(|why| written_not(path, Text::verbatim(why)))
}

/// Writes `file` to `path`'s temporary file, for [`Staged::place`] to put
/// in place: what a save does on its worker.
pub fn stage_file(path: &Path, file: &CadFile) -> Result<Staged, FileError> {
    // each body's results are entries of its name: two of one name would
    // be refused by the archive in its own words
    let mut names = std::collections::HashSet::new();
    if let Some(r) = file.results.iter().find(|r| !names.insert(&r.name)) {
        return Err(written_not(
            path,
            words::two_bodies_have_the_name_name(&r.name),
        ));
    }
    let bytes = to_bytes(file).map_err(|why| written_not(path, why))?;
    stage(path, &bytes).map_err(|why| written_not(path, Text::verbatim(why)))
}

/// What the system said went wrong (a file or an archive), as it said it:
/// only English has its words.
pub fn said(e: impl std::fmt::Display) -> Text {
    Text::verbatim(e.to_string())
}

/// `path` could not be written, and why, in the app's words.
pub fn written_not(path: &Path, why: Text) -> FileError {
    FileError::Write {
        name: name_of(path),
        why,
    }
}

/// Puts `bytes` at `path` by a temporary file renamed onto it.
pub fn write_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    stage(path, bytes)?.place()
}

/// Puts each file at its path, every one of them or none (an export of a
/// file a body, a failure on the second left the
/// first on the disk, half a set the user cannot tell from a whole one).
/// Each is written to its temporary file first; then each is renamed onto
/// its place, a file already there set aside until all are placed. When
/// one cannot be (a folder in its place, a locked file), those placed are
/// taken away and what was there put back. The paths differ (one writer
/// of a path at a time, [`stage`]). A failure names the path and why.
pub fn write_all<'a>(
    files: impl IntoIterator<Item = (&'a Path, Vec<u8>)>,
) -> Result<(), (PathBuf, String)> {
    let mut staged = vec![];
    for (path, bytes) in files {
        staged.push(stage(path, &bytes).map_err(|why| (path.to_owned(), why))?);
    }
    // (its place, what was there set aside)
    let mut placed: Vec<(PathBuf, Option<PathBuf>)> = Vec::with_capacity(staged.len());
    let undo = |placed: Vec<(PathBuf, Option<PathBuf>)>| {
        for (path, aside) in placed.into_iter().rev() {
            let _ = match aside {
                Some(a) => std::fs::rename(&a, &path),
                None => std::fs::remove_file(&path),
            };
        }
    };
    for s in staged {
        let path = s.path().to_owned();
        // a file (or a link) is set aside; a folder never is moved: the
        // rename onto it fails, as a single file's does
        let aside = match std::fs::symlink_metadata(&path) {
            Ok(m) if !m.is_dir() => {
                let a = beside(&path, "aside");
                if let Err(e) = std::fs::rename(&path, &a) {
                    undo(placed);
                    return Err((path, e.to_string()));
                }
                Some(a)
            }
            _ => None,
        };
        if let Err(why) = s.place() {
            if let Some(a) = &aside {
                let _ = std::fs::rename(a, &path);
            }
            undo(placed);
            return Err((path, why));
        }
        placed.push((path, aside));
    }
    for (_, aside) in placed {
        if let Some(a) = aside {
            let _ = std::fs::remove_file(a);
        }
    }
    Ok(())
}

/// The zip's bytes, or why this file cannot be one: what [`from_bytes`]
/// would refuse is never made, so a save never puts a file that does not
/// open in the place of one that does.
pub fn to_bytes(file: &CadFile) -> Result<Vec<u8>, Text> {
    to_bytes_within(file, LIMITS)
}

fn to_bytes_within(file: &CadFile, limits: Limits) -> Result<Vec<u8>, Text> {
    // every entry but the manifest, those in packs apart by their pack, then
    // the manifest listing them all
    type Member<'a> = (String, &'a [u8]);
    let mut entries: Vec<Member> = vec![];
    let mut packed: Vec<(String, Vec<Member>)> = vec![];
    let app: Vec<(String, Vec<u8>)> = file
        .app
        .iter()
        .map(|(k, v)| {
            (
                format!("app/{k}.json"),
                serde_json::to_vec(v).unwrap_or_default(),
            )
        })
        .collect();
    entries.push(("document.json".into(), &file.document.0));
    let mut bodies = vec![];
    let mut shapes: Vec<Member> = vec![];
    for r in &file.results {
        shapes.push((format!("results/{}.bin", r.name), &r.shape));
        shapes.push((format!("results/{}.ids", r.name), &r.ids.0));
        // beside the pack: whoever holds the body reads its flat alone
        if let Some(flat) = &r.flat {
            entries.push((format!("results/{}.flat", r.name), &flat.0));
        }
        bodies.push(BodyEntry {
            id: r.id,
            name: r.name.clone(),
            label: r.label.clone(),
            kind: r.kind.clone(),
            version: r.version.clone(),
            material: r.material.clone(),
            finish: r.finish.clone(),
            from: r.from.clone(),
        });
    }
    packed.push((packs::BODIES.into(), shapes));
    if let Some((shapes, index)) = &file.features {
        packed.push((
            packs::FEATURES.into(),
            vec![
                ("features.bin".into(), shapes),
                ("features.json".into(), &index.0),
            ],
        ));
    }
    for (name, bytes) in &app {
        entries.push((name.clone(), bytes));
    }
    if let Some(png) = &file.thumbnail {
        entries.push(("thumbnail.png".into(), png));
    }
    // a copy that is a zip is compressed already (a part's in a pack of its
    // own), and kept as it is
    let (zips, plain): (Vec<_>, Vec<_>) = file
        .files
        .iter()
        .map(|(hash, bytes)| (format!("files/{hash}"), bytes.as_slice()))
        .partition(|(_, bytes)| bytes.starts_with(ZIP));
    entries.extend(zips);
    packed.push((packs::FILES.into(), plain));
    if let Some(script) = &file.script {
        entries.push((SCRIPT.into(), script.as_bytes()));
    }
    // zips already, so stored as they are
    for (uid, bytes) in &file.inside {
        entries.push((inside_entry(uid), bytes));
    }
    // a configuration whose entries are not here (not read) is listed as
    // not kept: whoever saves a file opened reads them first to carry them
    // over
    let mut configurations = vec![];
    for c in &file.configurations {
        let folder = configuration_folder(c.id);
        // its bodies first: what uses the part reads them and stops
        let (features, shapes): (Vec<_>, Vec<_>) = c
            .entries
            .iter()
            .flatten()
            .map(|(name, bytes)| (format!("{folder}{name}"), bytes.as_slice()))
            .partition(|(name, _)| name[folder.len()..].starts_with("features."));
        packed.push((
            packs::of_configuration(c.id),
            shapes.into_iter().chain(features).collect(),
        ));
        let kept = c.entries.is_some() || c.showing;
        configurations.push(ConfigurationEntry {
            id: c.id,
            name: c.name.clone(),
            default: c.default,
            showing: c.showing,
            fingerprint: if kept {
                c.fingerprint.clone()
            } else {
                String::new()
            },
            failed: if kept { c.failed } else { 0 },
            bodies: if c.entries.is_some() {
                c.bodies.clone()
            } else {
                vec![]
            },
            properties: c.properties.clone(),
            numbers: c.numbers.clone(),
            display_only: c.display_only,
            interface: c.interface.clone(),
            holes: c.holes.clone(),
        });
    }
    packed.retain(|(_, members)| !members.is_empty());
    // one name twice would read back as one entry: never written. Only two
    // bodies can have one ([`stage_file`] says so first)
    let mut names = std::collections::HashSet::new();
    let every = || entries.iter().chain(packed.iter().flat_map(|(_, m)| m));
    if let Some((twice, _)) = every().find(|(n, _)| !names.insert(n.as_str())) {
        return Err(words::two_bodies_have_the_name_name(twice));
    }
    if let Some((name, _)) = every().find(|(_, b)| b.len() as u64 > limits.entry) {
        let body = file.results.iter().find(|r| {
            let own = name
                .strip_prefix("results/")
                .and_then(|n| n.rsplit_once('.'));
            own.is_some_and(|(n, _)| n == r.name)
        });
        return Err(match body {
            Some(r) => words::the_body_name_is_over_2_gb(&r.label),
            None => words::its_name_is_over_2_gb(name),
        });
    }
    let follows = packed.iter().any(|(n, _)| n == packs::BODIES);
    let manifest = Manifest {
        meta: Meta {
            format: if file.inside.is_empty() {
                FORMAT
            } else {
                INSIDE_FORMAT
            },
            ..file.meta.clone()
        },
        bodies,
        configurations,
        properties: file.properties.clone(),
        numbers: file.numbers.clone(),
        body_checks: file.body_checks.clone(),
        roles: file.roles.clone(),
        interface: file.interface.clone(),
        holes: file.holes.clone(),
        entries: Some(every().map(|(n, b)| (n.clone(), Sum::of(b))).collect()),
        packs: packed
            .iter()
            .map(|(name, members)| {
                let pack = Pack {
                    entries: members.iter().map(|(n, _)| n.clone()).collect(),
                    after: (follows && name != packs::BODIES).then(|| packs::BODIES.into()),
                };
                (name.clone(), pack)
            })
            .collect(),
    };
    // the bodies' bytes, which the other packs follow
    let after: Vec<u8> = match &packed[..] {
        [(name, members), _, ..] if name == packs::BODIES => {
            members.iter().map(|(_, b)| *b).collect::<Vec<_>>().concat()
        }
        _ => vec![],
    };
    // three at a time: each takes up to the 128 MB it looks back, and a part
    // may have many configurations
    let mut made: Vec<(&str, Vec<u8>)> = Vec::with_capacity(packed.len());
    for some in packed.chunks(3) {
        use rayon::prelude::*;
        let some: Vec<std::io::Result<(&str, Vec<u8>)>> = some
            .par_iter()
            .map(|(name, members)| {
                let parts: Vec<&[u8]> = members.iter().map(|(_, b)| *b).collect();
                let after: &[u8] = if name == packs::BODIES { &[] } else { &after };
                Ok((name.as_str(), packs::compress(&parts, after)?))
            })
            .collect();
        for one in some {
            made.push(one.map_err(said)?);
        }
    }
    drop(after);
    let manifest = serde_json::to_vec_pretty(&manifest).map_err(said)?;
    if manifest.len() as u64 > limits.manifest {
        return Err(words::IT_HAS_TOO_MANY_BODIES.into());
    }
    let zipped = || -> zip::result::ZipResult<Vec<u8>> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::with_capacity(64 * 1024)));
        // fast deflate: these files are written on every save and autosave;
        // what is compressed already is stored
        let deflate = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .compression_level(Some(1));
        let store = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        z.start_file(MANIFEST, deflate)?;
        z.write_all(&manifest)?;
        for (name, bytes) in &entries {
            let o = if name.ends_with(".png") || bytes.starts_with(ZIP) {
                store
            } else {
                deflate
            };
            z.start_file(name.as_str(), o)?;
            z.write_all(bytes)?;
        }
        for (name, bytes) in &made {
            z.start_file(
                *name,
                store.large_file(bytes.len() as u64 >= u32::MAX as u64),
            )?;
            z.write_all(bytes)?;
        }
        Ok(z.finish()?.into_inner())
    };
    zipped().map_err(said)
}

/// Reads the file at `path`, whole or not at all: a file that is not a
/// `.vola`, is cut short, lacks a part, has a part damaged or one its
/// manifest does not list, or is of a newer format is refused, saying
/// which.
pub fn read(path: &Path) -> Result<CadFile, FileError> {
    let name = name_of(path);
    let bytes = std::fs::read(path).map_err(|e| FileError::Read {
        name: name.clone(),
        why: match e.kind() {
            std::io::ErrorKind::NotFound => words::IT_IS_NOT_THERE.into(),
            _ => said(e),
        },
    })?;
    from_bytes(&bytes).map_err(|why| FileError::Read { name, why })
}

/// The bodies the manifest of the file in `bytes` lists and its app's
/// section `section`, unread, nothing else read: what an
/// Import takes of a part's display states before it keeps the part's
/// bodies alone. None for what is not a CAD file.
pub fn bodies_and_section(
    bytes: &[u8],
    section: &str,
) -> Option<(Vec<BodyEntry>, Option<serde_json::Value>)> {
    if !bytes.starts_with(ZIP) {
        return None;
    }
    let opened = Opened::of(std::io::Cursor::new(bytes)).ok()?;
    let wanted = format!("app/{section}.json");
    let read = opened.read(&|n| n == wanted).ok()?;
    let value = read
        .get(&wanted)
        .and_then(|b| serde_json::from_slice(b).ok());
    Some((opened.m.bodies, value))
}

/// What the manifest of the file in `bytes` says of it.
pub fn meta_of(bytes: &[u8]) -> Result<Meta, Text> {
    Ok(Opened::of(std::io::Cursor::new(bytes))?.m.meta)
}

/// Only the manifest of the file at `path` (its uid, kind and stamp; its
/// bodies): what a journal or an assembly asks before reading the rest.
pub fn read_meta(path: &Path) -> Result<(Meta, Vec<BodyEntry>), FileError> {
    let name = name_of(path);
    let fail = |why: Text| FileError::Read {
        name: name.clone(),
        why,
    };
    let f = std::fs::File::open(path).map_err(|e| fail(said(e)))?;
    let mut z =
        zip::ZipArchive::new(f).map_err(|_| fail(words::IT_IS_NOT_A_VOLASTRA_FILE.into()))?;
    let text = read_entry(&mut z, MANIFEST, None, MANIFEST_LIMIT)
        .map_err(fail)?
        .ok_or_else(|| fail(words::IT_IS_NOT_A_VOLASTRA_FILE_2.into()))?;
    let m: Manifest = serde_json::from_slice(&text)
        .map_err(|e| fail(words::its_manifest_is_damaged_e(&e, MANIFEST)))?;
    Ok((m.meta, m.bodies))
}

/// The longest script a file may be (`cad_algo::SCRIPT_MAX`'s, kept
/// here so this crate needs nothing of the engine's).
const SCRIPT_LIMIT: u64 = 256 << 10;

/// The room a script's file has over [`SCRIPT_LIMIT`] for the line a save
/// puts first ([`script_with_uid`]): without it a script of nearly the
/// longest saved and could not be opened.
const SCRIPT_UID_ROOM: u64 = 256;

/// What starts the line an algorithmic part's file keeps its uid on, its
/// first: the file is its script alone, so the part's
/// lasting identity is a comment there, never part of the script read
/// ([`script_text`]) and written back by every save ([`script_with_uid`]).
pub const SCRIPT_UID: &str = "# uid ";

/// The uid a script file's text keeps on its first line, and the script
/// after that line; none where it has none (a file saved before it had one,
/// or the line taken out in another editor).
pub fn script_uid(text: &str) -> (Option<String>, &str) {
    let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
    let Some(after) = first.strip_prefix(SCRIPT_UID) else {
        return (None, text);
    };
    let uid: String = after
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .collect();
    if uid.is_empty() {
        return (None, text);
    }
    (Some(uid), rest)
}

/// A script file's text as it is written: its uid on its first line, then
/// the script.
pub fn script_with_uid(script: &str, uid: &str) -> String {
    format!("{SCRIPT_UID}{uid}: keep this line, it identifies this part\n{script}")
}

/// The script the file at `path` is, without its uid's line
/// ([`script_and_uid`]); none where it is not a script.
pub fn script_text(path: &Path) -> Result<Option<String>, FileError> {
    Ok(script_and_uid(path)?.map(|(text, _)| text))
}

/// Writes `uid` into the file at `path` as its document's: a copy made a
/// document of its own, so Imbrex never takes it for its
/// original. A script's on its first line, a package's in its manifest.
pub fn give_uid(path: &Path, uid: &str) -> Result<(), FileError> {
    if let Some((script, _)) = script_and_uid(path)? {
        return stage(path, script_with_uid(&script, uid).as_bytes())
            .and_then(Staged::place)
            .map_err(|why| written_not(path, Text::verbatim(why)));
    }
    let mut f = read(path)?;
    f.meta.uid = uid.to_owned();
    write(path, &f)
}

/// The script the file at `path` is, where it is one, and
/// the uid on its first line ([`script_uid`]): an algorithmic part's file is
/// its script alone, plain text. None where it is a package of this format's
/// (a zip) or a STEP file (its header): a file is what it holds, never its
/// extension. A Unicode byte order mark is left out.
pub fn script_and_uid(path: &Path) -> Result<Option<(String, Option<String>)>, FileError> {
    let name = name_of(path);
    let fail = |why: Text| FileError::Read {
        name: name.clone(),
        why,
    };
    let f = std::fs::File::open(path).map_err(|e| {
        fail(match e.kind() {
            std::io::ErrorKind::NotFound => words::IT_IS_NOT_THERE.into(),
            _ => said(e),
        })
    })?;
    let mut bytes = vec![];
    std::io::Read::read_to_end(
        &mut std::io::Read::take(f, SCRIPT_LIMIT + SCRIPT_UID_ROOM + 1),
        &mut bytes,
    )
    .map_err(|e| fail(said(e)))?;
    if bytes.starts_with(ZIP) || bytes.starts_with(b"ISO-10303-21") {
        return Ok(None);
    }
    let longer = || fail(words::IT_IS_LONGER_THAN_A_SCRIPT.into());
    if bytes.len() as u64 > SCRIPT_LIMIT + SCRIPT_UID_ROOM {
        return Err(longer());
    }
    let not_text = || fail(words::IT_IS_NOT_A_VOLASTRA_FILE_3.into());
    let text = String::from_utf8(bytes).map_err(|_| not_text())?;
    // UTF-8 is not enough: a file of zeros is that too. Plain text holds no
    // control characters but tabs, line ends and form feeds
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r' | '\u{c}'))
    {
        return Err(not_text());
    }
    let (uid, script) = script_uid(text.strip_prefix('\u{feff}').unwrap_or(&text));
    if script.len() as u64 > SCRIPT_LIMIT {
        return Err(longer());
    }
    Ok(Some((script.to_owned(), uid)))
}

/// Only an algorithmic part's script from the file at `path`, with its
/// manifest: what `algo.declared` reads of a file, nothing
/// else read and nothing built. None where the file holds no script.
pub fn read_script(path: &Path) -> Result<(Meta, Option<String>), FileError> {
    let name = name_of(path);
    let fail = |why: Text| FileError::Read {
        name: name.clone(),
        why,
    };
    let f = std::fs::File::open(path).map_err(|e| {
        fail(match e.kind() {
            std::io::ErrorKind::NotFound => words::IT_IS_NOT_THERE.into(),
            _ => said(e),
        })
    })?;
    let mut z =
        zip::ZipArchive::new(f).map_err(|_| fail(words::IT_IS_NOT_A_VOLASTRA_FILE.into()))?;
    let text = read_entry(&mut z, MANIFEST, None, MANIFEST_LIMIT)
        .map_err(fail)?
        .ok_or_else(|| fail(words::IT_IS_NOT_A_VOLASTRA_FILE_2.into()))?;
    let m: Manifest = serde_json::from_slice(&text)
        .map_err(|e| fail(words::its_manifest_is_damaged_e(&e, MANIFEST)))?;
    let sum = m.entries.as_ref().and_then(|e| e.get(SCRIPT));
    let Some(bytes) = read_entry(&mut z, SCRIPT, sum.map(|s| s.size), ENTRY_LIMIT).map_err(fail)?
    else {
        return Ok((m.meta, None));
    };
    if sum.is_some_and(|s| *s != Sum::of(&bytes)) {
        return Err(fail(words::its_script_is_damaged_not_what(SCRIPT)));
    }
    let script =
        String::from_utf8(bytes).map_err(|_| fail(words::its_script_is_not_text(SCRIPT)))?;
    Ok((m.meta, Some(script)))
}

/// A file that each clone reads at its own place, so one archive's entries
/// are read side by side, each clone of the archive with a reader of its
/// own (`read_results`); each entry through the zip crate as
/// before, its size and CRC checked.
#[derive(Clone)]
struct ReadAt {
    file: std::sync::Arc<std::fs::File>,
    at: u64,
    len: u64,
}

impl ReadAt {
    fn new(file: std::fs::File) -> std::io::Result<ReadAt> {
        let len = file.metadata()?.len();
        Ok(ReadAt {
            file: std::sync::Arc::new(file),
            at: 0,
            len,
        })
    }
}

impl Read for ReadAt {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        #[cfg(unix)]
        let n = std::os::unix::fs::FileExt::read_at(&*self.file, buf, self.at)?;
        #[cfg(windows)]
        let n = std::os::windows::fs::FileExt::seek_read(&*self.file, buf, self.at)?;
        self.at += n as u64;
        Ok(n)
    }
}

impl std::io::Seek for ReadAt {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        let at = match to {
            std::io::SeekFrom::Start(n) => Some(n),
            std::io::SeekFrom::End(d) => self.len.checked_add_signed(d),
            std::io::SeekFrom::Current(d) => self.at.checked_add_signed(d),
        };
        let at = at.ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "a place before the start")
        })?;
        self.at = at;
        Ok(at)
    }
}

/// What an assembly or a drawing takes of a part file, read without the
/// rest of it (no model, no feature results): its manifest, each body whose
/// version is not in `have` (those it holds come back with empty bytes), and
/// the name the file gives itself (its `file` section's). Each entry read is
/// checked against the manifest, as [`read`] checks it.
pub fn read_results(
    path: &Path,
    have: &dyn Fn(&BodyEntry) -> bool,
) -> Result<ResultsRead, FileError> {
    let fail = |why: Text| FileError::Read {
        name: name_of(path),
        why,
    };
    let opened = open(path)?;
    let held: Vec<bool> = opened.m.bodies.iter().map(have).collect();
    // each body's entries; its flat however much of the body the asker has:
    // it depends on the bends' rules as well as the shape
    let mut wanted = std::collections::HashSet::new();
    for (b, held) in opened.m.bodies.iter().zip(&held) {
        wanted.insert(format!("results/{}.flat", b.name));
        if !held {
            wanted.insert(format!("results/{}.bin", b.name));
            wanted.insert(format!("results/{}.ids", b.name));
        }
    }
    for section in ["file", "view", "display_states", "materials", "own_looks"] {
        wanted.insert(format!("app/{section}.json"));
    }
    let mut read = opened.read(&|n| wanted.contains(n)).map_err(fail)?;
    let mut m = opened.m;
    found_from(&mut m, path);
    let mut results = vec![];
    for (b, held) in m.bodies.iter().zip(held) {
        let (shape, ids) = if held {
            (vec![], Json::default())
        } else {
            let mut taken = |name: String| {
                read.remove(&name)
                    .ok_or_else(|| fail(words::its_n_is_missing(name)))
            };
            (
                taken(format!("results/{}.bin", b.name))?,
                Json(taken(format!("results/{}.ids", b.name))?),
            )
        };
        results.push(BodyResult {
            name: b.name.clone(),
            id: b.id,
            label: b.label.clone(),
            kind: b.kind.clone(),
            version: b.version.clone(),
            shape,
            ids,
            flat: read.remove(&format!("results/{}.flat", b.name)).map(Json),
            material: b.material.clone(),
            finish: b.finish.clone(),
            from: b.from.clone(),
        });
    }
    let app = |name: &str| -> Option<serde_json::Value> {
        serde_json::from_slice(read.get(&format!("app/{name}.json"))?).ok()
    };
    let section = app("file");
    let view = app("view");
    let display_states = app("display_states");
    let materials = app("materials");
    let own_looks = app("own_looks");
    Ok(ResultsRead {
        meta: m.meta,
        results,
        section,
        view,
        display_states,
        materials,
        own_looks,
        properties: m.properties,
        numbers: m.numbers,
        body_checks: m.body_checks,
        roles: m.roles,
        interface: m.interface,
        holes: m.holes,
        configurations: m
            .configurations
            .into_iter()
            .map(|c| ConfigurationResults {
                id: c.id,
                name: c.name,
                default: c.default,
                showing: c.showing,
                fingerprint: c.fingerprint,
                failed: c.failed,
                bodies: c.bodies,
                entries: None,
                properties: c.properties,
                numbers: c.numbers,
                display_only: c.display_only,
                interface: c.interface,
                holes: c.holes,
            })
            .collect(),
    })
}

/// The most a manifest is read to (it lists the entries; thousands of
/// bodies take a few megabytes).
pub const MANIFEST_LIMIT: u64 = 64 << 20;

/// The most any one entry holds, 2 GB: never inflated past it, nor past what
/// the manifest lists for it, whatever its header claims, and never written over it (it was
/// 1 GiB and only the reader knew, so a part past it saved and could not be
/// opened). It is as far as Windows' C++ streams count (an `int` in MSVC's
/// `streambuf`), and OCCT reads an entry's shapes through one.
pub const ENTRY_LIMIT: u64 = i32::MAX as u64;

/// The limits a file is written and read to, one value for both; a test's
/// are small.
#[derive(Clone, Copy)]
struct Limits {
    entry: u64,
    manifest: u64,
}

const LIMITS: Limits = Limits {
    entry: ENTRY_LIMIT,
    manifest: MANIFEST_LIMIT,
};

/// Entry `name`, read to `want` bytes when the manifest lists it (else to
/// `limit`), the memory growing as the data comes and never reserved for
/// what a header claims; refused when it is more, or not what it should
/// be. `None` when the file has no such entry.
fn read_entry<R: Read + std::io::Seek>(
    z: &mut zip::ZipArchive<R>,
    name: &str,
    want: Option<u64>,
    limit: u64,
) -> Result<Option<Vec<u8>>, Text> {
    // an older file has its manifest under its older name
    let at = if name == MANIFEST && z.index_for_name(MANIFEST).is_none() {
        older::MANIFEST
    } else {
        name
    };
    let f = match z.by_name(at) {
        Ok(f) => f,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(words::its_name_is_damaged_e(&e, name)),
    };
    let cap = want.unwrap_or(limit).min(limit);
    let mut out = Vec::with_capacity(cap.min(1 << 20) as usize);
    f.take(cap.saturating_add(1))
        .read_to_end(&mut out)
        .map_err(|e| words::its_name_is_damaged_e(&e, name))?;
    if out.len() as u64 > cap {
        return Err(match want {
            Some(_) => words::its_name_is_damaged_not_what(name),
            None => words::its_name_is_larger_than_any(name),
        });
    }
    if want.is_some_and(|w| out.len() as u64 != w) {
        return Err(words::its_name_is_damaged_not_what(name));
    }
    Ok(Some(out))
}

/// A file opened to read: its archive and its manifest, whose word on its
/// entries every read is held to.
struct Opened<R> {
    z: zip::ZipArchive<R>,
    m: Manifest,
    /// The archive's length: no pack in it is longer.
    len: u64,
    limits: Limits,
}

impl<R: Read + std::io::Seek + Clone + Send + Sync> Opened<R> {
    fn of(from: R) -> Result<Opened<R>, Text> {
        Opened::within(from, LIMITS)
    }

    fn within(mut from: R, limits: Limits) -> Result<Opened<R>, Text> {
        let len = from.seek(std::io::SeekFrom::End(0)).map_err(said)?;
        from.seek(std::io::SeekFrom::Start(0)).map_err(said)?;
        let mut z =
            zip::ZipArchive::new(from).map_err(|_| Text::from(words::IT_IS_NOT_A_VOLASTRA_FILE))?;
        let text = read_entry(&mut z, MANIFEST, None, limits.manifest)?
            .ok_or(words::IT_IS_NOT_A_VOLASTRA_FILE_2)?;
        let m: Manifest = serde_json::from_slice(&text)
            .map_err(|e| words::its_manifest_is_damaged_e(&e, MANIFEST))?;
        if m.meta.format > INSIDE_FORMAT {
            return Err(words::it_was_written_by_a_newer(
                m.meta.format,
                INSIDE_FORMAT,
            ));
        }
        // none over what a save writes
        let mut sizes = m.entries.iter().flatten();
        if let Some((name, _)) = sizes.find(|(_, sum)| sum.size > limits.entry) {
            return Err(words::its_name_is_larger_than_any(name));
        }
        // each pack's members listed, each in one pack, and no pack after
        // one that is itself after another
        let damaged = || words::its_name_is_damaged_not_what(MANIFEST);
        let mut held = std::collections::HashSet::new();
        for (name, pack) in &m.packs {
            let listed = m.entries.as_ref().ok_or_else(damaged)?;
            let follows = pack.after.as_ref().map(|a| m.packs.get(a));
            if listed.contains_key(name)
                || pack.entries.is_empty()
                || follows.is_some_and(|a| a.is_none_or(|a| a.after.is_some()))
            {
                return Err(damaged());
            }
            for member in &pack.entries {
                if !listed.contains_key(member) || !held.insert(member.as_str()) {
                    return Err(damaged());
                }
            }
        }
        Ok(Opened { z, m, len, limits })
    }

    /// The bytes of the zip's entry `name`, a pack.
    fn pack(&self, z: &mut zip::ZipArchive<R>, name: &str) -> Result<Vec<u8>, Text> {
        // to its end, so the zip's own checksum holds it
        read_entry(z, name, None, self.limits.entry.max(self.len))?
            .ok_or_else(|| words::its_n_is_missing(name))
    }

    /// The entries `wanted` names, each held to the size and the checksum
    /// listed for it, read side by side (one after another
    /// they were most of an open), each through an archive of its own over
    /// the same bytes. A pack holding none of them is not read, and one that
    /// holds some no further than the last. The first refused, in the order
    /// of their names, is why the whole is. A format 1 file lists none: what
    /// it holds, to the limit.
    fn read(&self, wanted: &dyn Fn(&str) -> bool) -> Result<BTreeMap<String, Vec<u8>>, Text> {
        use rayon::prelude::*;
        let Some(listed) = &self.m.entries else {
            let mut z = self.z.clone();
            let mut out = BTreeMap::new();
            for n in self.names() {
                if wanted(&n)
                    && let Some(got) = read_entry(&mut z, &n, None, self.limits.entry)?
                {
                    out.insert(n, got);
                }
            }
            return Ok(out);
        };
        let mut left: std::collections::BTreeSet<&str> = listed
            .keys()
            .map(String::as_str)
            .filter(|n| wanted(n))
            .collect();
        // the packs that hold any of them, with how many members to read
        let mut from: Vec<(&str, &Pack, Vec<bool>)> = vec![];
        for (name, pack) in &self.m.packs {
            let mut take: Vec<bool> = pack
                .entries
                .iter()
                .map(|e| left.remove(e.as_str()))
                .collect();
            while take.last() == Some(&false) {
                take.pop();
            }
            if !take.is_empty() {
                from.push((name, pack, take));
            }
        }
        // what any of those follows, read whole first
        let mut before: BTreeMap<&str, Vec<u8>> = BTreeMap::new();
        for (_, pack, _) in &from {
            if let Some(name) = pack.after.as_deref()
                && !before.contains_key(name)
            {
                let bytes = self.pack(&mut self.z.clone(), name)?;
                let size = self.m.packs[name]
                    .entries
                    .iter()
                    .fold(0u64, |n, e| n.saturating_add(listed[e].size));
                let mut members = Members::of(name, &bytes, &[])?;
                let whole = members.next(size)?;
                members.end()?;
                before.insert(name, whole);
            }
        }
        let checked = |name: &str, bytes: &[u8]| -> Result<(), Text> {
            if Sum::of(bytes) != listed[name] {
                return Err(words::its_n_is_damaged_not_what(name));
            }
            Ok(())
        };
        type Read = Vec<(String, Vec<u8>)>;
        let packed = |z: &mut zip::ZipArchive<R>,
                      (name, pack, take): &(&str, &Pack, Vec<bool>)|
         -> Result<Read, Text> {
            let members = pack.entries.iter().zip(take);
            // read whole already: each member's part of it
            if let Some(whole) = before.get(name) {
                let mut at = 0;
                let mut parts = vec![];
                for (e, take) in members {
                    let end = at + listed[e].size as usize;
                    if *take {
                        parts.push((e, &whole[at..end]));
                    }
                    at = end;
                }
                return parts
                    .into_par_iter()
                    .map(|(e, part)| checked(e, part).map(|()| (e.clone(), part.to_vec())))
                    .collect();
            }
            let bytes = self.pack(z, name)?;
            let after = pack.after.as_deref().map_or(&[][..], |a| &before[a]);
            let mut reading = Members::of(name, &bytes, after)?;
            let mut out = vec![];
            for (e, take) in members {
                if *take {
                    let got = reading.next(listed[e].size)?;
                    checked(e, &got)?;
                    out.push((e.clone(), got));
                } else {
                    reading.skip(listed[e].size)?;
                }
            }
            if take.len() == pack.entries.len() {
                reading.end()?;
            }
            Ok(out)
        };
        enum Part<'a> {
            Entry(&'a str),
            Pack(&'a (&'a str, &'a Pack, Vec<bool>)),
        }
        let mut parts: Vec<(&str, Part)> = left.iter().map(|n| (*n, Part::Entry(n))).collect();
        parts.extend(from.iter().map(|p| (p.0, Part::Pack(p))));
        parts.sort_by_key(|(name, _)| *name);
        let got: Vec<Result<Read, Text>> = parts
            .par_iter()
            .map_init(
                || self.z.clone(),
                |z, (_, part)| match part {
                    Part::Pack(p) => packed(z, p),
                    Part::Entry(n) => {
                        let got = read_entry(z, n, Some(listed[*n].size), self.limits.entry)?
                            .ok_or_else(|| words::its_n_is_missing(*n))?;
                        checked(n, &got)?;
                        Ok(vec![((*n).to_owned(), got)])
                    }
                },
            )
            .collect();
        let mut out = BTreeMap::new();
        for some in got {
            out.extend(some?);
        }
        Ok(out)
    }

    /// The names of the zip's entries, but the manifest's.
    fn names(&self) -> Vec<String> {
        self.z
            .file_names()
            .filter_map(|n| n.ok().map(|n| n.into_owned()))
            .filter(|n| !n.ends_with('/') && n != MANIFEST && n != older::MANIFEST)
            .collect()
    }

    /// Whether the zip holds an entry its manifest does not say it holds:
    /// one not listed, or one listed as in a pack.
    fn unlisted(&self) -> Option<String> {
        let listed = self.m.entries.as_ref()?;
        let packed: std::collections::HashSet<&str> = self
            .m
            .packs
            .values()
            .flat_map(|p| p.entries.iter().map(String::as_str))
            .collect();
        self.names().into_iter().find(|n| {
            !self.m.packs.contains_key(n)
                && (!listed.contains_key(n) || packed.contains(n.as_str()))
        })
    }
}

/// The file at `path` opened to read some of it.
fn open(path: &Path) -> Result<Opened<ReadAt>, FileError> {
    let fail = |why: Text| FileError::Read {
        name: name_of(path),
        why,
    };
    let f = std::fs::File::open(path).map_err(|e| {
        fail(match e.kind() {
            std::io::ErrorKind::NotFound => words::IT_IS_NOT_THERE.into(),
            _ => said(e),
        })
    })?;
    Opened::of(ReadAt::new(f).map_err(|e| fail(said(e)))?).map_err(fail)
}

/// Everything a file of these bytes lists, by its entries' names, those in
/// packs and its configurations' too: for a tool or a test that looks at
/// what is in it.
pub fn every_entry(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, Text> {
    Opened::of(std::io::Cursor::new(bytes))?.read(&|_| true)
}

/// A file from its bytes, or why not. The manifest first: from format 2 on
/// it lists every entry with its size and checksum, so an entry it does not
/// list is refused before it is read, and one it lists is read to its
/// listed size and no further.
pub fn from_bytes(bytes: &[u8]) -> Result<CadFile, Text> {
    from_bytes_within(bytes, LIMITS)
}

fn from_bytes_within(bytes: &[u8], limits: Limits) -> Result<CadFile, Text> {
    let opened = Opened::within(std::io::Cursor::new(bytes), limits)?;
    let meta = &opened.m.meta;
    if meta.format == 0 {
        return Err(words::ITS_FORMAT_IS_NOT_ONE_VOLASTRA.into());
    }
    // format 2 always lists its entries
    if meta.format >= 2 && opened.m.entries.is_none() {
        return Err(words::its_manifest_is_damaged_it_lists(MANIFEST));
    }
    if let Some(n) = opened.unlisted() {
        return Err(words::it_holds_n_which_its_manifest(n));
    }
    // a configuration's entries wait until it is shown or used
    let mut read = opened.read(&|n| !n.starts_with("configurations/"))?;
    let manifest = opened.m;
    let meta = manifest.meta;
    let json = |bytes: &[u8], name: &str| -> Result<serde_json::Value, Text> {
        serde_json::from_slice(bytes).map_err(|e| words::its_name_is_damaged_e(&e, name))
    };
    let document = Json(
        read.remove("document.json")
            .ok_or(words::IT_HAS_NO_DOCUMENT_JSON)?,
    );
    let listed_bodies: BTreeMap<&str, &BodyEntry> = manifest
        .bodies
        .iter()
        .map(|b| (b.name.as_str(), b))
        .collect();
    // the bodies in the order written: the manifest's, else by name
    let mut order: Vec<String> = manifest.bodies.iter().map(|b| b.name.clone()).collect();
    for n in read.keys() {
        if let Some(body) = n
            .strip_prefix("results/")
            .and_then(|b| b.strip_suffix(".bin"))
            && !listed_bodies.contains_key(body)
        {
            if manifest.entries.is_some() {
                return Err(words::its_manifest_lists_no_body_body(body));
            }
            order.push(body.to_owned());
        }
    }
    let mut results = vec![];
    for body in &order {
        let bin = format!("results/{body}.bin");
        let shape = read
            .remove(&bin)
            .ok_or_else(|| words::its_bin_is_missing(&bin))?;
        let ids_name = format!("results/{body}.ids");
        let ids = Json(
            read.remove(&ids_name)
                .ok_or_else(|| words::its_ids_name_is_missing(&ids_name))?,
        );
        let entry = listed_bodies.get(body.as_str());
        let flat = read.remove(&format!("results/{body}.flat")).map(Json);
        results.push(BodyResult {
            name: body.clone(),
            id: entry.map_or(0, |e| e.id),
            label: entry.map_or_else(String::new, |e| e.label.clone()),
            kind: entry.map_or_else(String::new, |e| e.kind.clone()),
            version: entry.map_or_else(String::new, |e| e.version.clone()),
            shape,
            ids,
            flat,
            material: entry.and_then(|e| e.material.clone()),
            finish: entry.and_then(|e| e.finish.clone()),
            from: entry.and_then(|e| e.from.clone()),
        });
    }
    let features = match read.remove("features.bin") {
        Some(shapes) => {
            let index = Json(
                read.remove("features.json")
                    .ok_or(words::ITS_FEATURES_JSON_IS_MISSING)?,
            );
            Some((shapes, index))
        }
        None if read.contains_key("features.json") => {
            return Err(words::ITS_FEATURES_BIN_IS_MISSING.into());
        }
        None => None,
    };
    let mut app = BTreeMap::new();
    for (n, bytes) in &read {
        if let Some(section) = n.strip_prefix("app/").and_then(|s| s.strip_suffix(".json")) {
            let name = older::id(section).unwrap_or_else(|| section.to_owned());
            app.insert(name, json(bytes, n)?);
        }
    }
    let thumbnail = read.get("thumbnail.png").cloned();
    let script = match read.get(SCRIPT) {
        Some(bytes) => Some(
            String::from_utf8(bytes.clone()).map_err(|_| words::its_script_is_not_text(SCRIPT))?,
        ),
        None => None,
    };
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut inside: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let kept = format!(".{}", cad_brand::STORE_EXT);
    for (n, bytes) in read {
        if let Some(hash) = n.strip_prefix("files/") {
            files.insert(hash.to_owned(), bytes);
        } else if let Some(uid) = n.strip_prefix(INSIDE).and_then(|u| u.strip_suffix(&kept)) {
            inside.insert(uid.to_owned(), bytes);
        }
    }
    Ok(CadFile {
        meta: Meta {
            format: FORMAT,
            ..meta
        },
        document,
        results,
        features,
        app,
        thumbnail,
        files,
        script,
        inside,
        properties: manifest.properties,
        numbers: manifest.numbers,
        body_checks: manifest.body_checks,
        roles: manifest.roles,
        interface: manifest.interface,
        holes: manifest.holes,
        configurations: manifest
            .configurations
            .into_iter()
            .map(|c| ConfigurationResults {
                id: c.id,
                name: c.name,
                default: c.default,
                showing: c.showing,
                fingerprint: c.fingerprint,
                failed: c.failed,
                bodies: c.bodies,
                entries: None,
                properties: c.properties,
                numbers: c.numbers,
                display_only: c.display_only,
                interface: c.interface,
                holes: c.holes,
            })
            .collect(),
    })
}

/// The document of a file that keeps a part's bodies alone
/// ([`bodies_only`]): no model, nothing to open.
const NO_DOCUMENT: &[u8] = b"{}";

/// A part's file's `document.json` alone, nothing else read out of it:
/// what an Import takes of the part's model as it first reads it (each
/// body's typed mass), which its kept copy ([`bodies_only`]) leaves out.
/// None for what is not a CAD file.
pub fn document_of(bytes: &[u8]) -> Result<Option<Vec<u8>>, Text> {
    if !bytes.starts_with(ZIP) {
        return Ok(None);
    }
    let opened = Opened::of(std::io::Cursor::new(bytes))?;
    Ok(opened
        .read(&|n| n == "document.json")?
        .remove("document.json"))
}

/// A part's file as another part keeps a copy of it to import: its manifest and its bodies' results alone, which is
/// all an Import reads of it (their shapes, names, labels, kinds and
/// materials; the masses typed in its model are taken as the Import reads
/// the whole file, [`document_of`]). Its
/// model, its features' results, its configurations, the app's sections,
/// its thumbnail and the copies of files it keeps itself (a part imported
/// into it, and that one's) are left out: kept, they made a part that
/// imported another as large as both, and one that imported that as large
/// as all three. The bodies are copied as they are compressed, their pack
/// whole (in a file from before packs, each body's entries, which
/// [`packed`] packs), so it costs a copy of their bytes and no inflating.
/// None: it is not a part's file (an assembly, a drawing, a STEP file, a
/// script), or it holds nothing more than this already.
pub fn bodies_only(bytes: &[u8]) -> Result<Option<Vec<u8>>, Text> {
    if !bytes.starts_with(ZIP) {
        return Ok(None);
    }
    let Ok(opened) = Opened::of(std::io::Cursor::new(bytes)) else {
        return Ok(None);
    };
    let Opened { mut z, m, .. } = opened;
    // a format 1 file lists no entries to copy by; it is kept as it is
    let (Some(listed), "part" | "") = (&m.entries, m.meta.kind.as_str()) else {
        return Ok(None);
    };
    // the zip's entries that hold the bodies, and what each lists
    let mut keep: Vec<&str> = vec![];
    let mut entries = BTreeMap::from([("document.json".to_owned(), Sum::of(NO_DOCUMENT))]);
    let mut packs = Packs::new();
    for b in &m.bodies {
        for name in [
            format!("results/{}.bin", b.name),
            format!("results/{}.ids", b.name),
        ] {
            if entries.contains_key(&name) {
                // in the pack of one before it
                continue;
            }
            let Some((name, sum)) = listed.get_key_value(&name) else {
                return Err(words::its_n_is_missing(name));
            };
            match m.packs.iter().find(|(_, p)| p.entries.contains(name)) {
                Some((pack, of)) => {
                    // the bodies' pack follows none, or it could not be read
                    // by itself
                    if of.after.is_some() {
                        return Err(words::its_name_is_damaged_not_what(MANIFEST));
                    }
                    keep.push(pack);
                    packs.insert(pack.clone(), of.clone());
                    for e in &of.entries {
                        entries.insert(e.clone(), listed[e].clone());
                    }
                }
                None => {
                    keep.push(name);
                    entries.insert(name.clone(), sum.clone());
                }
            }
        }
    }
    if *listed == entries {
        return Ok(None);
    }
    let slim = Manifest {
        meta: Meta {
            format: FORMAT,
            ..m.meta
        },
        bodies: m.bodies,
        configurations: vec![],
        properties: m.properties,
        numbers: m.numbers,
        body_checks: None,
        roles: m.roles,
        // an Import reads none of it, and it names files from a folder the
        // copy is not in
        interface: serde_json::Value::Null,
        holes: m.holes,
        entries: Some(entries),
        packs,
    };
    let damaged = |e: zip::result::ZipError| words::its_name_is_damaged_e(&e, MANIFEST);
    let mut out = std::io::Cursor::new(Vec::with_capacity(bytes.len() / 2));
    {
        let mut w = zip::ZipWriter::new(&mut out);
        let deflate = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .compression_level(Some(1));
        w.start_file(MANIFEST, deflate).map_err(damaged)?;
        w.write_all(&serde_json::to_vec_pretty(&slim).unwrap_or_default())
            .map_err(|e| words::its_name_is_damaged_e(&e, MANIFEST))?;
        w.start_file("document.json", deflate).map_err(damaged)?;
        w.write_all(NO_DOCUMENT)
            .map_err(|e| words::its_name_is_damaged_e(&e, MANIFEST))?;
        for name in keep {
            let at = z
                .index_for_name(name)
                .ok_or_else(|| words::its_n_is_missing(name))?;
            let f = z
                .by_index_raw(at)
                .map_err(|e| words::its_name_is_damaged_e(&e, name))?;
            w.raw_copy_file(f)
                .map_err(|e| words::its_name_is_damaged_e(&e, name))?;
        }
        w.finish().map_err(damaged)?;
    }
    Ok(Some(out.into_inner()))
}

/// A copy [`bodies_only`] made of a file from before packs, its bodies in a
/// pack: many times smaller, and the work of reading and compressing them,
/// so a save does it and an open does not. None: its
/// bodies are in one already, or it is not such a copy.
pub fn packed(bytes: &[u8]) -> Result<Option<Vec<u8>>, Text> {
    if !bytes.starts_with(ZIP) || bodies_only(bytes)?.is_some() {
        return Ok(None);
    }
    let Ok(Opened { m, .. }) = Opened::of(std::io::Cursor::new(bytes)) else {
        return Ok(None);
    };
    let copy =
        m.entries.as_ref().and_then(|l| l.get("document.json")) == Some(&Sum::of(NO_DOCUMENT));
    if !copy || m.meta.kind != "part" || m.bodies.is_empty() || !m.packs.is_empty() {
        return Ok(None);
    }
    to_bytes(&from_bytes(bytes)?).map(Some)
}

/// What makes a file the document of another ([`relinked`]).
pub struct AsNew<'a> {
    pub uid: &'a str,
    /// Its name; none: as it is.
    pub label: Option<&'a str>,
    /// The app's sections it is to have instead of its own; none: it loses
    /// that one.
    pub sections: &'a BTreeMap<String, Option<serde_json::Value>>,
}

/// The file in `bytes` with `change` made to what names other files in it, its
/// model, the app's sections and the interface its manifest lists, and to the
/// same of every document kept inside it: how an assembly's own parts are taken out of its file and put back in,
/// their links following. `as_new` makes the file itself,
/// not those inside it, a document of its own. The rest is copied as it is
/// compressed, so a big part costs a copy of its bytes.
pub fn relinked(
    bytes: &[u8],
    change: &dyn Fn(&mut serde_json::Value),
    as_new: Option<&AsNew>,
) -> Result<Vec<u8>, Text> {
    let opened = Opened::of(std::io::Cursor::new(bytes))?;
    let changes = |n: &str| n == "document.json" || n.starts_with("app/") || n.starts_with(INSIDE);
    let mut changed: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (name, was) in opened.read(&changes)? {
        let now = if name.starts_with(INSIDE) {
            relinked(&was, change, None)?
        } else {
            let before: serde_json::Value = serde_json::from_slice(&was)
                .map_err(|e| words::its_name_is_damaged_e(&e, &name))?;
            let mut after = before.clone();
            change(&mut after);
            if let Some(label) = as_new.and_then(|n| n.label)
                && name == "document.json"
                && let Some(m) = after.as_object_mut()
            {
                m.insert("label".into(), label.into());
            }
            if after == before {
                continue;
            }
            serde_json::to_vec(&after).map_err(said)?
        };
        if now != was {
            changed.insert(name, now);
        }
    }
    let Opened { mut z, mut m, .. } = opened;
    let mut in_the_manifest = false;
    for v in std::iter::once(&mut m.interface)
        .chain(m.configurations.iter_mut().map(|c| &mut c.interface))
    {
        let before = v.clone();
        change(v);
        in_the_manifest |= *v != before;
    }
    if changed.is_empty() && !in_the_manifest && as_new.is_none() {
        return Ok(bytes.to_vec());
    }
    let mut dropped: Vec<String> = vec![];
    if let Some(new) = as_new {
        new.uid.clone_into(&mut m.meta.uid);
        for (section, value) in new.sections {
            let name = format!("app/{section}.json");
            match value {
                Some(v) => {
                    changed.insert(name, serde_json::to_vec(v).map_err(said)?);
                }
                None => {
                    changed.remove(&name);
                    dropped.push(name);
                }
            }
        }
    }
    if let Some(listed) = &mut m.entries {
        listed.retain(|n, _| !dropped.contains(n));
        for (name, now) in &changed {
            listed.insert(name.clone(), Sum::of(now));
        }
    }
    let damaged = |e: zip::result::ZipError| words::its_name_is_damaged_e(&e, MANIFEST);
    let mut out = std::io::Cursor::new(Vec::with_capacity(bytes.len() + bytes.len() / 8));
    {
        let mut w = zip::ZipWriter::new(&mut out);
        let deflate = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .compression_level(Some(1));
        let store = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        w.start_file(MANIFEST, deflate).map_err(damaged)?;
        w.write_all(&serde_json::to_vec_pretty(&m).map_err(said)?)
            .map_err(said)?;
        for at in 0..z.len() {
            let f = z.by_index_raw(at).map_err(damaged)?;
            let name = f.name().map_err(damaged)?.into_owned();
            // an older file's manifest too, whose name was another: beside
            // the new one it would keep what `change` took out
            let manifest = name == MANIFEST || name == older::MANIFEST;
            if manifest || changed.contains_key(&name) || dropped.contains(&name) {
                continue;
            }
            w.raw_copy_file(f).map_err(damaged)?;
        }
        for (name, now) in &changed {
            let how = if now.starts_with(ZIP) { store } else { deflate };
            w.start_file(name.as_str(), how).map_err(damaged)?;
            w.write_all(now).map_err(said)?;
        }
        w.finish().map_err(damaged)?;
    }
    Ok(out.into_inner())
}

/// The name of the file a release bakes configuration `id` of a part into,
/// beside the part's own: a file of this crate's holding
/// that configuration's entries and nothing else, of the save its manifest's
/// stamp names. Named as Imbrex's store names its files (`baked-<id>.vola`,
/// cad-brand's `STORE_EXT`), whatever a part's own extension is.
pub fn baked_name(id: u64) -> String {
    format!("baked-{id}.{}", cad_brand::STORE_EXT)
}

/// The name of the file a release bakes one set of an algorithmic part's
/// arguments into, beside the part's script: a part file
/// of its bodies alone, of the script its stamp names, named by the set's
/// key (`cad_core::algo::key`) as Imbrex's store names it.
pub fn baked_set_name(key: &str) -> String {
    format!("baked-a{key}.{}", cad_brand::STORE_EXT)
}

/// The entries the file at `path` keeps of configuration `id`, by their
/// names under its folder, each checked against the manifest: read when
/// that configuration is shown or used, never with the file. `stamp` is the
/// save they are wanted of: a file saved since is refused (what it keeps is
/// another state's). `wanted` says which entries to read, by name (a user
/// of the part takes its bodies and not its features' results).
pub fn read_configuration(
    path: &Path,
    id: u64,
    stamp: Option<&str>,
    wanted: &dyn Fn(&str) -> bool,
) -> Result<BTreeMap<String, Vec<u8>>, FileError> {
    let mut read = kept_of(path, stamp, &|of, n| of == id && wanted(n))?;
    Ok(read.remove(&id).unwrap_or_default())
}

/// Every entry the file at `path` keeps of each configuration of `ids`, as
/// [`read_configuration`] reads one's: what a save carries over, the bodies
/// they all follow read once and not once for each.
pub fn read_kept_configurations(
    path: &Path,
    ids: &[u64],
    stamp: Option<&str>,
) -> Result<BTreeMap<u64, BTreeMap<String, Vec<u8>>>, FileError> {
    kept_of(path, stamp, &|id, _| ids.contains(&id))
}

/// The entries `wanted` names of the configurations the file at `path`
/// keeps, by the configuration's id and the name under its folder.
fn kept_of(
    path: &Path,
    stamp: Option<&str>,
    wanted: &dyn Fn(u64, &str) -> bool,
) -> Result<BTreeMap<u64, BTreeMap<String, Vec<u8>>>, FileError> {
    let fail = |why: Text| FileError::Read {
        name: name_of(path),
        why,
    };
    let opened = open(path)?;
    if stamp.is_some_and(|s| s != opened.m.meta.stamp) {
        return Err(fail(words::IT_WAS_SAVED_SINCE.into()));
    }
    let own = |entry: &str| -> Option<(u64, String)> {
        let (id, name) = entry.strip_prefix("configurations/")?.split_once('/')?;
        Some((id.parse().ok()?, name.to_owned()))
    };
    let read = opened
        .read(&|n| own(n).is_some_and(|(id, name)| wanted(id, &name)))
        .map_err(fail)?;
    let mut out: BTreeMap<u64, BTreeMap<String, Vec<u8>>> = BTreeMap::new();
    for (entry, bytes) in read {
        if let Some((id, name)) = own(&entry) {
            out.entry(id).or_default().insert(name, bytes);
        }
    }
    Ok(out)
}

/// The files the interfaces in `m`, the manifest of the file at `path`, name,
/// found from its folder, as an open finds the model's.
fn found_from(m: &mut Manifest, path: &Path) {
    let folder = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let folder = folder.parent().unwrap_or(Path::new(""));
    paths::to_absolute(&mut m.interface, folder);
    for c in &mut m.configurations {
        paths::to_absolute(&mut c.interface, folder);
    }
}

/// The manifest of the file at `path`, nothing else of it read.
fn read_manifest(path: &Path) -> Result<Manifest, FileError> {
    let fail = |why: Text| FileError::Read {
        name: name_of(path),
        why,
    };
    let f = std::fs::File::open(path).map_err(|e| fail(said(e)))?;
    let mut z =
        zip::ZipArchive::new(f).map_err(|_| fail(words::IT_IS_NOT_A_VOLASTRA_FILE.into()))?;
    let text = read_entry(&mut z, MANIFEST, None, MANIFEST_LIMIT)
        .map_err(fail)?
        .ok_or_else(|| fail(words::IT_IS_NOT_A_VOLASTRA_FILE_2.into()))?;
    let mut m: Manifest = serde_json::from_slice(&text)
        .map_err(|e| fail(words::its_manifest_is_damaged_e(&e, MANIFEST)))?;
    found_from(&mut m, path);
    Ok(m)
}

/// The interface the manifest of the file at `path` lists ([`CadFile::interface`]),
/// as it was saved showing.
pub fn read_interface(path: &Path) -> Result<serde_json::Value, FileError> {
    Ok(read_manifest(path)?.interface)
}

/// What the manifest of the file at `path` says of its configurations
/// (none read), with its meta.
pub fn read_configurations(path: &Path) -> Result<(Meta, Vec<ConfigurationResults>), FileError> {
    let m = read_manifest(path)?;
    Ok((
        m.meta,
        m.configurations
            .into_iter()
            .map(|c| ConfigurationResults {
                id: c.id,
                name: c.name,
                default: c.default,
                showing: c.showing,
                fingerprint: c.fingerprint,
                failed: c.failed,
                bodies: c.bodies,
                entries: None,
                properties: c.properties,
                numbers: c.numbers,
                display_only: c.display_only,
                interface: c.interface,
                holes: c.holes,
            })
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_brand::app;

    pub(crate) fn sample() -> CadFile {
        let mut app = BTreeMap::new();
        app.insert("view".into(), serde_json::json!({"camera": null}));
        CadFile {
            meta: Meta {
                format: FORMAT,
                engine: "CAD".into(),
                uid: "u-1".into(),
                kind: "part".into(),
                stamp: "s-1".into(),
                geometry: None,
            },
            document: Json::of(
                &serde_json::json!({"objects": {}, "order": [], "tip": null, "next": 1}),
            ),
            results: vec![BodyResult {
                name: "Fillet".into(),
                id: 2,
                label: "Fillet1".into(),
                kind: "solid".into(),
                version: String::new(),
                shape: vec![1, 2, 3, 4, 250],
                ids: Json::of(&serde_json::json!({"faces": []})),
                flat: None,
                material: None,
                finish: None,
                from: None,
            }],
            features: Some((vec![9; 100], Json::of(&serde_json::json!({"Extrude": [0]})))),
            app,
            thumbnail: Some(vec![0x89, b'P', b'N', b'G']),
            files: BTreeMap::new(),
            configurations: vec![],
            properties: BTreeMap::new(),
            numbers: Default::default(),
            body_checks: None,
            roles: None,
            interface: Default::default(),
            holes: Default::default(),
            script: None,
            inside: Default::default(),
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cad-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A zip of these entries, as a damaged or foreign writer makes one.
    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let o = zip::write::SimpleFileOptions::default();
        for (n, b) in entries {
            z.start_file(*n, o).unwrap();
            z.write_all(b).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    /// The file of these bytes as format 2 wrote it: every entry the zip's.
    fn of_format_2(bytes: &[u8]) -> Vec<u8> {
        let mut m = Opened::of(std::io::Cursor::new(bytes)).unwrap().m;
        m.meta.format = 2;
        m.packs.clear();
        let manifest = serde_json::to_vec(&m).unwrap();
        let all = every_entry(bytes).unwrap();
        let mut entries: Vec<(&str, &[u8])> = vec![(MANIFEST, &manifest)];
        entries.extend(all.iter().map(|(n, b)| (n.as_str(), b.as_slice())));
        zip_of(&entries)
    }

    #[test]
    fn relinking_leaves_no_path_in_an_older_files_manifest() {
        let mut f = sample();
        let folder = if cfg!(windows) {
            "C:/work/parts"
        } else {
            "/work/parts"
        };
        let plate = format!("{folder}/Plate.vola");
        f.interface = serde_json::json!({"uses": [{"source": {"path": plate}}]});
        // as the app wrote it when its manifest had another name
        let bytes = to_bytes(&f).unwrap();
        let mut entries = vec![];
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
        for k in 0..z.len() {
            let mut e = z.by_index(k).unwrap();
            let mut b = vec![];
            e.read_to_end(&mut b).unwrap();
            let name = e.name().unwrap().into_owned();
            entries.push((
                if name == MANIFEST {
                    older::MANIFEST.into()
                } else {
                    name
                },
                b,
            ));
        }
        let older: Vec<(&str, &[u8])> = entries
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect();
        let change = |v: &mut serde_json::Value| paths::to_relative(v, Path::new(folder));
        let now = relinked(&zip_of(&older), &change, None).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(&now)).unwrap();
        assert!(z.by_name(older::MANIFEST).is_err(), "two manifests");
        let mut text = String::new();
        z.by_name(MANIFEST)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert!(!text.contains("/work/parts"), "{text}");
        assert!(text.contains("\"path_rel\""), "{text}");
    }

    #[test]
    fn a_file_round_trips_whole() {
        let dir = scratch("round");
        let path = dir.join("Part1.vola");
        let f = sample();
        write(&path, &f).unwrap();
        assert_eq!(read(&path).unwrap(), f);
        let (meta, bodies) = read_meta(&path).unwrap();
        assert_eq!(meta.stamp, "s-1");
        assert_eq!(bodies[0].id, 2);
        // nothing left beside it
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert_eq!(left.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A part as another keeps a copy of it to import: its
    /// bodies' shapes and ids byte for byte, with their names, labels, kinds
    /// and materials, and its properties, numbers and roles; nothing of its
    /// model, its features' results, its configurations, a body's flat, the
    /// app's sections, its thumbnail or the copies it keeps itself. It reads
    /// as a part, and kept again it is kept as it is. Anything that is no
    /// part's file is kept whole.
    #[test]
    fn a_part_kept_to_import_keeps_its_bodies_alone() {
        let mut f = sample();
        f.results[0].flat = Some(Json::of(&serde_json::json!({"outline": []})));
        f.results[0].material = Some("steel".into());
        f.files.insert("ab12".into(), vec![7; 300]);
        f.properties.insert("part_number".into(), "B-1".into());
        f.roles = Some(BTreeMap::from([(2, "solid".into())]));
        f.configurations = vec![ConfigurationResults {
            id: 1,
            name: "Thick".into(),
            default: true,
            showing: false,
            fingerprint: String::new(),
            failed: 0,
            bodies: vec![],
            entries: None,
            properties: BTreeMap::new(),
            numbers: Default::default(),
            display_only: false,
            interface: Default::default(),
            holes: Default::default(),
        }];
        let whole = to_bytes(&f).unwrap();
        let slim = bodies_only(&whole).unwrap().expect("a part's file");
        assert!(
            slim.len() < whole.len(),
            "{} of {}",
            slim.len(),
            whole.len()
        );
        let kept = from_bytes(&slim).unwrap();
        let mut bodies = f.results.clone();
        bodies[0].flat = None;
        assert_eq!(kept.results, bodies);
        assert_eq!(kept.meta.kind, "part");
        assert_eq!(kept.meta.uid, f.meta.uid);
        assert_eq!(kept.properties, f.properties);
        assert_eq!(kept.numbers, f.numbers);
        assert_eq!(kept.roles, f.roles);
        assert_eq!(kept.document.0, b"{}");
        assert_eq!(kept.features, None);
        assert!(kept.app.is_empty() && kept.files.is_empty() && kept.configurations.is_empty());
        assert_eq!(kept.thumbnail, None);
        assert_eq!(bodies_only(&slim).unwrap(), None, "kept as it is");
        assert_eq!(packed(&slim).unwrap(), None, "packed already");
        assert_eq!(packed(&whole).unwrap(), None, "no copy");
        // the pack is the file's own, nothing compressed again
        let pack = |bytes: &[u8]| {
            let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes.to_vec())).unwrap();
            read_entry(&mut z, packs::BODIES, None, ENTRY_LIMIT).unwrap()
        };
        assert!(pack(&slim).is_some() && pack(&slim) == pack(&whole));

        // a file from before packs: its bodies' entries as they are, then in
        // a pack at the first save, the same part
        let then = of_format_2(&whole);
        assert_eq!(from_bytes(&then).unwrap(), from_bytes(&whole).unwrap());
        let slim = bodies_only(&then).unwrap().expect("a part's file");
        assert_eq!(pack(&slim), None);
        assert_eq!(from_bytes(&slim).unwrap(), kept);
        assert_eq!(bodies_only(&slim).unwrap(), None, "kept as it is");
        let small = packed(&slim).unwrap().expect("a copy not packed");
        assert!(pack(&small).is_some());
        assert_eq!(from_bytes(&small).unwrap(), kept);
        assert_eq!(bodies_only(&small).unwrap(), None);
        assert_eq!(packed(&small).unwrap(), None);
        assert_eq!(packed(&then).unwrap(), None, "no copy");
        let mut drawing = sample();
        drawing.meta.kind = "drawing".into();
        assert_eq!(bodies_only(&to_bytes(&drawing).unwrap()).unwrap(), None);
        assert_eq!(bodies_only(b"ISO-10303-21;\nHEADER;").unwrap(), None);
    }

    #[test]
    fn a_damaged_file_is_refused_saying_why_never_half_read() {
        let bytes = to_bytes(&sample()).unwrap();
        for cut in [0, 10, bytes.len() / 3, bytes.len() / 2, bytes.len() - 1] {
            let e = from_bytes(&bytes[..cut]).unwrap_err();
            assert!(
                e.contains("part of it is missing") || e.contains("damaged"),
                "{cut}: {e}"
            );
        }
        assert!(from_bytes(b"PK\x03\x04 not really").is_err());
        // a newer format (to_bytes writes this crate's: by hand)
        let manifest = format!(
            r#"{{"format": {}, "engine": "x", "uid": "u", "kind": "part"}}"#,
            INSIDE_FORMAT + 1
        );
        let bytes = zip_of(&[(MANIFEST, manifest.as_bytes()), ("document.json", b"{}")]);
        let e = from_bytes(&bytes).unwrap_err();
        assert!(e.contains(concat!("newer version of ", app!())), "{e}");
        // a body's ids missing (format 1, no manifest of entries)
        let manifest = br#"{"format": 1, "engine": "x", "uid": "u", "kind": "part"}"#;
        let e = from_bytes(&zip_of(&[
            (MANIFEST, manifest),
            ("document.json", b"{}"),
            ("results/Body.bin", b"x"),
        ]))
        .unwrap_err();
        assert!(e.contains("results/Body.ids is missing"), "{e}");
    }

    /// Every entry checked against the manifest: one changed in place, one
    /// taken out, one put in that is not listed, all refused by name.
    #[test]
    fn an_entry_changed_missing_or_unlisted_is_refused_by_name() {
        let f = sample();
        let good = to_bytes(&f).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(&good)).unwrap();
        let mut entries: Vec<(String, Vec<u8>)> = vec![];
        for i in 0..z.len() {
            let mut e = z.by_index(i).unwrap();
            let mut b = vec![];
            e.read_to_end(&mut b).unwrap();
            entries.push((e.name().unwrap().into_owned(), b));
        }
        let rezip = |es: &[(String, Vec<u8>)]| {
            let v: Vec<(&str, &[u8])> =
                es.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
            zip_of(&v)
        };
        assert_eq!(
            from_bytes(&rezip(&entries)).unwrap(),
            f,
            "re-zipped whole: reads"
        );
        for (k, (name, _)) in entries.iter().enumerate() {
            if name == MANIFEST {
                continue;
            }
            // changed in place
            let mut changed = entries.clone();
            changed[k].1.push(b'!');
            let e = from_bytes(&rezip(&changed)).unwrap_err();
            assert!(
                e.contains(name.as_str()) && e.contains("damaged"),
                "{name}: {e}"
            );
            // taken out
            let mut gone = entries.clone();
            gone.remove(k);
            let e = from_bytes(&rezip(&gone)).unwrap_err();
            assert!(
                e.contains(name.as_str()) && e.contains("missing"),
                "{name}: {e}"
            );
        }
        let mut more = entries.clone();
        more.push(("app/extra.json".into(), b"{}".to_vec()));
        let e = from_bytes(&rezip(&more)).unwrap_err();
        assert!(
            e.contains("app/extra.json") && e.contains("is not in its list of contents"),
            "{e}"
        );
    }

    #[test]
    fn phase_zero_files_still_read() {
        let manifest = br#"{"format": 1, "engine": "CAD 0.0.1", "uid": "u-0", "kind": "part"}"#;
        let f = from_bytes(&zip_of(&[
            (MANIFEST, manifest),
            (
                "document.json",
                br#"{"label": "Slice", "model": {"objects": {}}}"#,
            ),
            ("results/Fillet.bin", b"shape"),
            ("results/Fillet.ids", b"{}"),
            ("app/view.json", b"{\"camera\": null}"),
        ]))
        .unwrap();
        assert_eq!(f.meta.uid, "u-0");
        assert_eq!(f.meta.stamp, "");
        assert_eq!(f.results[0].shape, b"shape");
        assert_eq!(f.app["view"], serde_json::json!({"camera": null}));
    }

    #[test]
    fn a_write_that_fails_leaves_the_old_file_as_it_was() {
        let dir = scratch("fail");
        let path = dir.join("Part1.vola");
        write(&path, &sample()).unwrap();
        let before = std::fs::read(&path).unwrap();
        // a folder in the way of the temporary file
        std::fs::create_dir_all(temporary(&path)).unwrap();
        let mut other = sample();
        other.meta.uid = "u-2".into();
        assert!(write(&path, &other).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Whatever is saved opens, at any size: an entry of each
    /// kind under the limit, at it and over it, and a manifest, each with one
    /// limit for the writer and the reader. Over it nothing is made, and the
    /// body is named as the user named it.
    #[test]
    fn what_is_saved_opens_whatever_its_size() {
        type Put = fn(&mut CadFile, Vec<u8>);
        let kinds: [(&str, Put); 6] = [
            ("body", |f, b| f.results[0].shape = b),
            ("ids", |f, b| f.results[0].ids = Json(b)),
            ("features.bin", |f, b| {
                f.features = Some((b, Json(b"[]".to_vec())))
            }),
            ("files/step", |f, b| {
                f.files = [("step".to_owned(), b)].into();
            }),
            ("files/zip", |f, b| {
                f.files = [("zip".to_owned(), [ZIP, &b[ZIP.len()..]].concat())].into();
            }),
            ("document.json", |f, b| f.document = Json(b)),
        ];
        let limits = Limits {
            entry: 100_000,
            ..LIMITS
        };
        for (what, put) in kinds {
            for size in [99_999usize, 100_000, 100_001] {
                let mut f = sample();
                put(&mut f, vec![b'7'; size]);
                match to_bytes_within(&f, limits) {
                    Ok(bytes) => {
                        assert!(size <= 100_000, "{what} of {size} made");
                        let back = from_bytes_within(&bytes, limits);
                        assert!(back.is_ok_and(|b| b == f), "{what} of {size}");
                    }
                    Err(why) => {
                        assert!(size > 100_000, "{what} of {size}: {why}");
                        let named = if matches!(what, "body" | "ids") {
                            f.results[0].label.as_str()
                        } else {
                            what
                        };
                        assert!(why.contains(named) && why.contains("2 GB"), "{what}: {why}");
                        // and one made without the limit is refused by the
                        // reader that has it
                        let bytes = to_bytes(&f).unwrap();
                        let e = from_bytes_within(&bytes, limits).unwrap_err();
                        assert!(e.contains("is too large to be"), "{what}: {e}");
                    }
                }
            }
        }
        // the manifest's own
        let f = sample();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(to_bytes(&f).unwrap())).unwrap();
        let size = z.by_name(MANIFEST).unwrap().size();
        for manifest in [size - 1, size] {
            let limits = Limits { manifest, ..LIMITS };
            match to_bytes_within(&f, limits) {
                Ok(bytes) => {
                    assert_eq!(manifest, size);
                    assert_eq!(from_bytes_within(&bytes, limits).unwrap(), f);
                }
                Err(why) => {
                    assert!(manifest < size && why.contains("bodies"), "{why}");
                    assert!(from_bytes_within(&to_bytes(&f).unwrap(), limits).is_err());
                }
            }
        }
    }

    /// The same at the real limit, by hand: it holds several copies of 2 GB
    /// (`cargo test --release -p cad-files -- --ignored either_side`).
    #[test]
    #[ignore = "takes many gigabytes of memory"]
    fn features_either_side_of_the_limit() {
        for size in [ENTRY_LIMIT, ENTRY_LIMIT + 1] {
            let mut f = sample();
            f.features = Some((vec![7; size as usize], Json(b"[]".to_vec())));
            match to_bytes(&f) {
                Ok(bytes) => assert!(from_bytes(&bytes).unwrap() == f && size == ENTRY_LIMIT),
                Err(why) => assert!(size > ENTRY_LIMIT, "{why}"),
            }
        }
    }

    /// A script as long as one may be opens with the line a save puts first;
    /// one longer does not.
    #[test]
    fn the_longest_script_opens_as_saved() {
        let dir = std::env::temp_dir().join(format!("cad-longest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Long.volascript");
        let uid = "0197e7f2-1c3b-7a40-9a55-0c4f2f6d1a11";
        for (size, opens) in [(SCRIPT_LIMIT, true), (SCRIPT_LIMIT + 1, false)] {
            let script = "#".repeat(size as usize);
            for saved in [script_with_uid(&script, uid), script.clone()] {
                std::fs::write(&path, saved).unwrap();
                match script_text(&path) {
                    Ok(read) => assert!(opens && read.as_deref() == Some(script.as_str())),
                    Err(e) => assert!(!opens, "{e}"),
                }
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    proptest::proptest! {
        /// A document read back is the one written, to the last bit of
        /// every number (a sketch's solved geometry is full of them).
        #[test]
        fn numbers_round_trip_exactly(xs in proptest::collection::vec(proptest::num::f64::NORMAL | proptest::num::f64::SUBNORMAL | proptest::num::f64::ZERO, 1..64)) {
            let mut f = sample();
            f.document = Json::of(&serde_json::json!({ "numbers": xs }));
            let back = from_bytes(&to_bytes(&f).unwrap()).unwrap();
            let got: Vec<f64> = serde_json::from_value(back.document.value().unwrap()["numbers"].clone()).unwrap();
            proptest::prop_assert_eq!(got.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
                xs.iter().map(|x| x.to_bits()).collect::<Vec<_>>());
        }

        /// Any one byte of a file changed: read whole and right, or
        /// refused; never read as something else.
        #[test]
        fn a_byte_changed_anywhere_is_caught(at in 0usize..4096, by in 1u8..=255) {
            let f = sample();
            let mut bytes = to_bytes(&f).unwrap();
            let at = at % bytes.len();
            bytes[at] ^= by;
            if let Ok(back) = from_bytes(&bytes) {
                proptest::prop_assert_eq!(back, f);
            }
        }
    }

    #[test]
    fn an_unreadable_place_says_so() {
        let e = read(Path::new("/nonexistent/x.vola")).unwrap_err();
        assert!(
            e.to_string()
                .contains("x.vola could not be read: the file does not exist"),
            "{e}"
        );
    }
}
