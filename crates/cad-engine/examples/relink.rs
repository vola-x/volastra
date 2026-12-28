//! Files copied together to another folder, made to link each other there: every path a file links under `<from>` becomes the same
//! place under `<to>`, kept relative to the file as every save keeps it now,
//! for files saved before links were kept relative. Only the links change:
//! each file is read back and must hold what it held before in every other
//! part (model, results, the copies its Imports keep, configurations), or the
//! tool stops, naming what differs, to be copied again. Then each assembly is opened, to say
//! which of its parts were not found under `<to>`.
//!
//! The copies an Import keeps of a part (packages inside the package) are
//! relinked the same way, to the folder of the part they were read from, and
//! named by their new hash: their bodies, and so the Import's, stay as they
//! were, and the Import builds again from them when the part next opens.
//!
//! `cargo run --release -p cad-engine --example relink -- <from> <to> <file>...`
use cad_engine::Engine;
use cad_files::{CadFile, Json, paths};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Each path under `from` in `v` (a value, a list's item or a map's key,
/// `#` and what follows kept) put under `to`; how many.
fn moved(v: &mut Value, from: &Path, to: &Path) -> usize {
    let change = |s: &str| -> Option<String> {
        let name = s.rfind(['/', '\\']).map_or(0, |i| i + 1);
        let cut = s[name..].find('#').map_or(s.len(), |i| name + i);
        let rest = Path::new(&s[..cut]).strip_prefix(from).ok()?;
        Some(format!("{}{}", to.join(rest).to_string_lossy(), &s[cut..]))
    };
    match v {
        Value::String(s) => match change(s) {
            Some(new) => {
                *s = new;
                1
            }
            None => 0,
        },
        Value::Array(items) => items.iter_mut().map(|v| moved(v, from, to)).sum(),
        Value::Object(members) => {
            let mut n = 0;
            for (key, mut v) in std::mem::take(members) {
                n += moved(&mut v, from, to);
                let key = match change(&key) {
                    Some(new) => {
                        n += 1;
                        new
                    }
                    None => key,
                };
                members.insert(key, v);
            }
            n
        }
        _ => 0,
    }
}

/// The file at `path` whole: what `read` gives and each configuration kept.
fn whole(path: &Path) -> CadFile {
    let fail = |e: cad_files::FileError| -> ! { panic!("{}: {e}", path.display()) };
    let mut f = cad_files::read(path).unwrap_or_else(|e| fail(e));
    f.configurations = cad_files::read_configurations(path)
        .unwrap_or_else(|e| fail(e))
        .1;
    // a kept configuration's entries are read with it, or a write drops them
    for c in &mut f.configurations {
        if !c.showing && !c.fingerprint.is_empty() {
            c.entries = Some(
                cad_files::read_configuration(path, c.id, None, &|_| true)
                    .unwrap_or_else(|e| fail(e)),
            );
        }
    }
    f
}

/// Every linked path `v` holds, as written (`path_rel` and `file_rel`
/// relative, any other absolute).
fn links(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(members) => {
            for key in ["path", "file", "path_rel", "file_rel"] {
                if let Some(Value::String(p)) = members.get(key)
                    && (key.ends_with("_rel") || Path::new(p).is_absolute())
                {
                    out.push(format!("{key} {p}"));
                }
            }
            members.values().for_each(|v| links(v, out));
        }
        Value::Array(items) => items.iter().for_each(|v| links(v, out)),
        _ => {}
    }
}

/// Every string of `v` equal to `old` (a value or a map's key) made `new`.
fn renamed(v: &mut Value, old: &str, new: &str) {
    match v {
        Value::String(s) if s == old => *s = new.to_owned(),
        Value::Array(items) => items.iter_mut().for_each(|v| renamed(v, old, new)),
        Value::Object(members) => {
            for (key, mut v) in std::mem::take(members) {
                renamed(&mut v, old, new);
                members.insert(if key == old { new.to_owned() } else { key }, v);
            }
        }
        _ => {}
    }
}

/// The folder of the file an Import in `document` kept the copy `hash` of,
/// as its path says once moved.
fn source_folder(document: &Value, hash: &str) -> Option<PathBuf> {
    let objects = document["model"]["objects"].as_object()?;
    objects.values().find_map(|o| {
        let data = &o["data"];
        (data["kind"] == "import" && data["file"]["hash"] == hash)
            .then(|| {
                Path::new(data["path"].as_str()?)
                    .parent()
                    .map(Path::to_owned)
            })
            .flatten()
    })
}

/// The file at `file` relinked in place, its links kept relative to `dir`,
/// and each copy its Imports keep relinked the same way (in `scratch`, so
/// it is read whole, configurations and all) and named by its new hash:
/// how many paths moved, and what it links now. Stops where more than the
/// links (and the copies they are in) changed.
fn relink(file: &Path, dir: &Path, from: &Path, to: &Path, scratch: &Path) -> (usize, Vec<String>) {
    let was = whole(file);
    let mut f = was.clone();
    let mut document = f.document.value().expect("its document");
    let mut n = moved(&mut document, from, to);
    for (hash, bytes) in &was.files {
        if !bytes.starts_with(b"PK") || cad_files::from_bytes(bytes).is_err() {
            continue; // a STEP file: it links nothing
        }
        let copy = scratch.join(format!("{hash}.vola"));
        std::fs::write(&copy, bytes).expect("a kept copy written out");
        let folder = source_folder(&document, hash).unwrap_or_else(|| dir.to_owned());
        let (k, _) = relink(&copy, &folder, from, to, scratch);
        if k > 0 {
            let bytes = std::fs::read(&copy).expect("a kept copy read back");
            let new = cad_features::import::hash_of(&bytes);
            renamed(&mut document, hash, &new);
            // the Import naming it says its size too
            if let Some(objects) = document["model"]["objects"].as_object_mut() {
                for o in objects.values_mut() {
                    if o["data"]["file"]["hash"] == new.as_str() {
                        o["data"]["file"]["size"] = json!(bytes.len());
                    }
                }
            }
            f.files.remove(hash);
            f.files.insert(new, bytes);
            n += k;
        }
        let _ = std::fs::remove_file(&copy);
    }
    paths::to_relative(&mut document, dir);
    f.document = Json::of(&document);
    for section in f.app.values_mut() {
        n += moved(section, from, to);
        paths::to_relative(section, dir);
    }
    cad_files::write(file, &f).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    // read back, it is what was written, and nothing but the links and the
    // kept copies holding them changed
    let back = whole(file);
    let differ: Vec<&str> = [
        ("meta", back.meta != was.meta),
        ("results", back.results != was.results),
        ("features", back.features != was.features),
        ("thumbnail", back.thumbnail != was.thumbnail),
        ("configurations", back.configurations != was.configurations),
        ("properties", back.properties != was.properties),
        ("numbers", back.numbers != was.numbers),
        ("script", back.script != was.script),
        ("document", back.document != f.document),
        ("app", back.app != f.app),
        ("files", back.files != f.files),
    ]
    .into_iter()
    .filter_map(|(name, differs)| differs.then_some(name))
    .collect();
    if !differ.is_empty() {
        panic!(
            "{}: more than its links changed ({}): copy it again from where it came from",
            file.display(),
            differ.join(", ")
        );
    }
    let mut kept = vec![];
    links(&document, &mut kept);
    for section in f.app.values() {
        links(section, &mut kept);
    }
    (n, kept)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let from = PathBuf::from(args.next().expect("the folder they were copied from"));
    let to = PathBuf::from(args.next().expect("the folder they were copied to"));
    // each file's own folder is what its links are kept relative to
    let files: Vec<PathBuf> = args
        .map(|f| std::path::absolute(f).expect("a file's place"))
        .collect();
    let scratch = std::env::temp_dir().join(format!("relink-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).expect("a scratch folder");
    for file in &files {
        let dir = file.parent().expect("a file in a folder").to_owned();
        let (n, kept) = relink(file, &dir, &from, &to, &scratch);
        println!("{}: {n} moved; {}", file.display(), kept.join("; "));
    }
    let _ = std::fs::remove_dir_all(&scratch);
    // opened from where they are now: what each links, found or not
    let mut e = Engine::new(0);
    e.events = Some(std::sync::Arc::new(|_: &str, _, _: Vec<_>| {}));
    let mut wrong = 0;
    for file in &files {
        // an assembly's parts are what an open finds; a part's Imports keep
        // their copies, and a big part opened costs its memory for nothing
        let kind = cad_files::read_meta(file).map(|(m, _)| m.kind);
        if kind.as_deref().ok() != Some("assembly") {
            continue;
        }
        let Ok((info, _)) = e.handle("doc.open", json!({ "path": file })) else {
            println!("{}: does not open", file.display());
            wrong += 1;
            continue;
        };
        let Ok((tree, _)) = e.handle("doc.tree", json!({ "doc": info["id"] })) else {
            continue;
        };
        for c in tree["assembly"]["components"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let path = c["part"]["path"].as_str().unwrap_or_default();
            let found = c["part"].get("missing").is_none();
            if !found || !Path::new(path).starts_with(&to) {
                println!(
                    "{}: {} at {path} (found: {found})",
                    file.display(),
                    c["name"]
                );
                wrong += 1;
            }
        }
        let _ = e.handle("doc.close", json!({ "doc": info["id"] }));
    }
    println!(
        "{} files, {wrong} with a link not found under {}",
        files.len(),
        to.display()
    );
}
