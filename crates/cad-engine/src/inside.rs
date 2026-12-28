//! The parts and sub-assemblies an assembly keeps in its own file (virtual
//! ones): made in it, or brought into it, with no file of
//! their own until the user gives them one.
//!
//! Each is a whole document, a file as any other. At rest it is an entry of
//! the assembly's file (`cad_files::CadFile::inside`). While the
//! assembly is open it lies as a file in a folder of the assembly's alone
//! ([`Folder`]), so everything that takes a part by its file (a tab and its own
//! engine, Edit in Context, `part.result`, configurations, a kept result, a
//! release) takes it as it takes any other. A link to it is a path there, and
//! that is all that makes it the assembly's own: [`is_own`].
//!
//! - A save of the assembly takes the files its components use now
//!   ([`Taken`]); what an undo left behind is not used and is not saved.
//! - The folder is this open document's: two copies of one assembly open side
//!   by side never write over each other, and an engine that only reads the
//!   assembly's file (another assembly uses it) has a folder of its own. It
//!   goes with the document.
//! - In a file no path names that folder: a link to one of these is written as
//!   one into [`at_rest`], beside the file, where nothing is. One kept inside
//!   another nests the same way, so what is in the file of one that is itself
//!   inside another stays true wherever the outer one is saved.

use crate::doc::Doc;
use cad_core::assembly::{INSIDE_FOLDER, kept_inside};
use cad_files::{CadFile, paths};
use cad_words::Text;
use cad_words::engine::files as words;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

/// Where the folders are made: the app's own place for this run of it
/// (`CAD_ENGINE_INSIDE`), else the system's temporary folder (tests, the
/// harness).
fn root() -> PathBuf {
    std::env::var_os("CAD_ENGINE_INSIDE")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("cad-inside"))
}

/// The folder one open assembly's own parts lie in; it goes when the last that
/// holds it does. A file in it ([`LOCK`]) stays locked meanwhile, which the
/// engine's end frees whatever ends it, so the app tells one left behind by a
/// crash from one in use and clears it away (`cad-ui`'s `virtual_docs`).
#[derive(Debug)]
pub struct Folder(PathBuf, OnceLock<Option<std::fs::File>>);

/// The locked file in a [`Folder`].
const LOCK: &str = ".lock";

impl Folder {
    pub fn new() -> Arc<Folder> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let since = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("{:x}-{since:x}-{n}.{INSIDE_FOLDER}", std::process::id());
        Arc::new(Folder(root().join(name), OnceLock::new()))
    }

    /// The folder an assembly opened again after its engine stopped had: the
    /// tabs of its own parts still name their files there.
    fn at(path: PathBuf) -> Arc<Folder> {
        let own = Folder(path, OnceLock::new());
        own.hold();
        Arc::new(own)
    }

    /// Makes the folder and locks it, where neither is done.
    fn hold(&self) {
        self.1.get_or_init(|| {
            std::fs::create_dir_all(&self.0).ok()?;
            let f = std::fs::File::create(self.0.join(LOCK)).ok()?;
            f.try_lock().ok()?;
            Some(f)
        });
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Where the document `uid` lies in it.
    pub fn file(&self, uid: &str, assembly: bool) -> PathBuf {
        self.hold();
        let ext = if assembly {
            cad_brand::ASSEMBLY_EXT
        } else {
            cad_brand::PART_EXT
        };
        self.0.join(format!("{uid}.{ext}"))
    }

    /// Takes it off the disk.
    pub fn remove(&self) {
        // never but a folder this module made
        if self.0.extension().is_some_and(|x| x == INSIDE_FOLDER) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        self.remove();
    }
}

/// The folder a file in `folder` names its own parts in: none is ever there.
pub fn at_rest(folder: &Path) -> PathBuf {
    folder.join(".inside-this-file")
}

/// The assembly's folder, one made for it where it had none.
pub fn folder_of(d: &mut Doc) -> Arc<Folder> {
    d.inside.get_or_insert_with(Folder::new).clone()
}

/// Whether the file at `path` is one of `d`'s own.
pub fn is_own(d: &Doc, path: Option<&Path>) -> bool {
    match (&d.inside, path) {
        (Some(f), Some(p)) => p.parent() == Some(f.path()),
        _ => false,
    }
}

/// What a save takes of an assembly's own parts: the folder, held so that it
/// outlasts the save, and the files in it that are used.
#[derive(Clone)]
pub struct Taken {
    folder: Arc<Folder>,
    files: Vec<PathBuf>,
}

impl Taken {
    pub fn of(d: &Doc, used: impl Iterator<Item = PathBuf>) -> Option<Taken> {
        let folder = d.inside.clone()?;
        let mut files: Vec<PathBuf> = vec![];
        for p in used.filter(|p| p.parent() == Some(folder.path())) {
            if !files.contains(&p) {
                files.push(p);
            }
        }
        Some(Taken { folder, files })
    }
}

/// `file`, about to be written at `target`: its links as a file there keeps
/// them, and its own parts put in it.
pub fn put_in(file: &mut CadFile, target: &Path, own: Option<&Taken>) -> Result<(), Text> {
    let target = crate::export::absolute(target);
    let folder = target.parent().unwrap_or(Path::new("")).to_owned();
    // one written into an assembly's folder links by whole paths: it goes into
    // that assembly's file, wherever that is saved
    let nested = kept_inside(&target);
    let change = |v: &mut Value| {
        if let Some(own) = own {
            paths::rebase(v, own.folder.path(), &at_rest(&folder));
        }
        if !nested {
            paths::to_relative(v, &folder);
        }
    };
    let mut document: Value = file
        .document
        .parse()
        .map_err(|e| words::its_part_could_not_be_written(&e))?;
    change(&mut document);
    file.document = cad_files::Json::of(&document);
    for section in file.app.values_mut() {
        change(section);
    }
    file.interfaces(&change);
    for path in own.iter().flat_map(|own| &own.files) {
        let bytes = std::fs::read(path).map_err(|e| words::one_inside_could_not_be_read(&e))?;
        let uid = cad_files::meta_of(&bytes)?.uid;
        file.inside
            .insert(uid, cad_files::relinked(&bytes, &change, None)?);
    }
    Ok(())
}

/// An assembly's own parts taken out of its `file`, read in `folder`, into a
/// folder for it: `had`, the one it had before its engine stopped, whose files
/// are newer than the save's and stay. `was`: [`read_in`]'s.
pub fn take_out(
    file: &mut CadFile,
    folder: &Path,
    had: Option<PathBuf>,
    was: &BTreeMap<PathBuf, PathBuf>,
) -> Result<Option<Arc<Folder>>, Text> {
    if file.meta.kind != "assembly" || (file.inside.is_empty() && had.is_none()) {
        return Ok(None);
    }
    let own = match had.filter(|p| p.extension().is_some_and(|x| x == INSIDE_FOLDER)) {
        Some(path) => Folder::at(path),
        None => Folder::new(),
    };
    for (uid, bytes) in std::mem::take(&mut file.inside) {
        // a name of its own, whatever the file says
        if uid.is_empty() || !uid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(words::its_name_is_not_one(&uid));
        }
        let meta = cad_files::meta_of(&bytes)?;
        let at = own.file(&uid, meta.kind == "assembly");
        if at.is_file() {
            continue;
        }
        let links = |v: &mut Value| read_in(v, folder, Some(&own), was);
        let bytes = cad_files::relinked(&bytes, &links, None)?;
        write(&at, &bytes)?;
    }
    Ok(Some(own))
}

/// The links of a file read in `folder` as they are in memory, those `was` has
/// where an older version had them (`cad_files::as_it_was`).
pub fn read_in(
    v: &mut Value,
    folder: &Path,
    own: Option<&Arc<Folder>>,
    was: &BTreeMap<PathBuf, PathBuf>,
) {
    paths::to_absolute(v, folder);
    paths::moved(v, was);
    if let Some(own) = own {
        paths::rebase(v, &at_rest(folder), own.path());
    }
}

/// Puts `bytes` at `at`, its folder made where it is not there yet.
pub fn write(at: &Path, bytes: &[u8]) -> Result<(), Text> {
    if let Some(folder) = at.parent() {
        std::fs::create_dir_all(folder).map_err(cad_files::said)?;
    }
    cad_files::write_bytes(at, bytes).map_err(Text::verbatim)
}

/// The document of `uid` among `paths`, files named by their uids.
fn of_uid<'a>(paths: &[&'a PathBuf], uid: &str) -> Option<&'a PathBuf> {
    let named = |p: &&PathBuf| p.file_stem().is_some_and(|s| s == uid);
    paths.iter().copied().find(named)
}

/// Those of `parts`, files in the folder `sub` lies in, that the assembly at
/// `sub` keeps in its file: each written as it is there.
pub fn out_of(sub: &Path, parts: &[&PathBuf]) -> Result<(), Text> {
    let bytes = std::fs::read(sub).map_err(cad_files::said)?;
    let folder = sub.parent().unwrap_or(Path::new(""));
    for (uid, bytes) in cad_files::from_bytes(&bytes)?.inside {
        if let Some(to) = of_uid(parts, &uid) {
            let change = |v: &mut Value| paths::rebase(v, &at_rest(folder), folder);
            write(to, &cad_files::relinked(&bytes, &change, None)?)?;
        }
    }
    Ok(())
}

/// The way back: those of `parts` the assembly at `sub` keeps in its file are,
/// in it, as `parts` have them.
pub fn into(sub: &Path, parts: &[&PathBuf]) -> Result<(), Text> {
    let bytes = std::fs::read(sub).map_err(cad_files::said)?;
    let folder = sub.parent().unwrap_or(Path::new(""));
    let mut file = cad_files::from_bytes(&bytes)?;
    let mut changed = false;
    for (uid, kept) in &mut file.inside {
        if let Some(from) = of_uid(parts, uid) {
            let now = std::fs::read(from).map_err(cad_files::said)?;
            let change = |v: &mut Value| paths::rebase(v, folder, &at_rest(folder));
            let now = cad_files::relinked(&now, &change, None)?;
            changed |= now != *kept;
            *kept = now;
        }
    }
    match changed {
        true => write(sub, &cad_files::to_bytes(&file)?),
        false => Ok(()),
    }
}

/// The document at `from` written at `to`, one of an assembly's own made a file
/// of its own or the way back: its links as a file at `to` has them, `new` what
/// makes it another document.
pub fn copy_to(from: &Path, to: &Path, new: Option<&cad_files::AsNew>) -> Result<(), Text> {
    let bytes = std::fs::read(from).map_err(cad_files::said)?;
    let (from, to) = (crate::export::absolute(from), crate::export::absolute(to));
    let here = from.parent().unwrap_or(Path::new(""));
    let there = to.parent().unwrap_or(Path::new(""));
    let nested = kept_inside(&to);
    let change = |v: &mut Value| {
        paths::to_absolute(v, here);
        paths::rebase(v, &at_rest(here), &at_rest(there));
        if !nested {
            paths::to_relative(v, there);
        }
    };
    write(&to, &cad_files::relinked(&bytes, &change, new)?)
}
