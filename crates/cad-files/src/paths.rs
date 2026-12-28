//! Where a saved file keeps the files it links: relative to its own folder, never as an absolute path.
//!
//! An assembly's parts, an Import's source, a drawing's models and the parts
//! its BOM lists are kept as absolute paths in memory and on the wire. A file
//! written with them would carry the computer's folders (a home folder's name
//! among them), and a folder copied elsewhere would read the files it was
//! copied from. So a save writes each one relative to the file's folder, and
//! an open turns them back against the folder it is opened from: files moved
//! or copied together find each other wherever they go.
//!
//! The rules are by shape, not by kind of object, so a link a later kind of
//! object adds is kept relative too:
//!
//! - a member named `path` or `file` holding an absolute path is written as
//!   `path_rel` or `file_rel`, the absolute one gone;
//! - any other string holding an absolute path to a model (a document of
//!   ours, a sheet template or a STEP file), as a value, a list's item or a
//!   map's key (a BOM's row keyed by its part), is written as a relative path
//!   that starts with `./` or `../`, a `#` and what follows it kept as it is
//!   (`Hull.vola#2`, a body or a configuration of it).
//!
//! Only a path with no relative route stays absolute: on Windows, one on
//! another drive.

use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

/// The members that hold a linked file's path, each with the member its
/// relative path is written in.
const MEMBERS: [(&str, &str); 2] = [("path", "path_rel"), ("file", "file_rel")];

/// `to` as seen from the folder `from` (`../parts/Hull.vola`), `/` between
/// its parts whatever the system, so a file written on one system opens on
/// another. None where either is not absolute or the two share no root
/// (another drive on Windows).
pub fn relative(from: &Path, to: &Path) -> Option<String> {
    if !from.is_absolute() || !to.is_absolute() {
        return None;
    }
    let a: Vec<Component> = from.components().collect();
    let b: Vec<Component> = to.components().collect();
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    // on Unix every absolute path shares the root; on Windows a drive
    // apart shares nothing, and a path relative to it means nothing
    if !a
        .iter()
        .take(common)
        .any(|c| matches!(c, Component::RootDir))
    {
        return None;
    }
    let mut parts: Vec<String> = vec!["..".into(); a.len() - common];
    parts.extend(
        b[common..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    Some(parts.join("/"))
}

/// `rel` against the folder `dir`: `/` or `\` between its parts, `.` and
/// `..` taken out as written (the folder need not exist).
pub fn resolve(dir: &Path, rel: &str) -> PathBuf {
    let mut out = dir.to_path_buf();
    for part in rel.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            name => out.push(name),
        }
    }
    out
}

/// `s` split at the `#` that follows a model's name (`Hull.vola#2`): the
/// path and what follows, `#` and all. The first `#` after a model's name,
/// so a folder's `#` (`C#/Hull.vola`) is part of the path and a body's name
/// after it may hold anything (`Hull.vola#Port/Stbd`).
fn split_suffix(s: &str) -> (&str, &str) {
    s.match_indices('#')
        .map(|(i, _)| i)
        .find(|&i| a_model(&s[..i]))
        .map_or((s, ""), |i| s.split_at(i))
}

/// Whether `path` names a model: a document of ours, a sheet template or a
/// STEP file.
fn a_model(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| {
            cad_brand::is_doc_ext(x)
                || x.eq_ignore_ascii_case(cad_brand::TEMPLATE_EXT)
                || x.eq_ignore_ascii_case("step")
                || x.eq_ignore_ascii_case("stp")
        })
}

/// The string `s` as written in a file in `dir`, where it is an absolute
/// path to a model with a relative route: `./Hull.vola`, `../Hull.vola#2`.
fn written(s: &str, dir: &Path) -> Option<String> {
    let (path, suffix) = split_suffix(s);
    if !a_model(path) {
        return None;
    }
    let rel = relative(dir, Path::new(path))?;
    let rel = if rel.starts_with("../") {
        rel
    } else {
        format!("./{rel}")
    };
    Some(format!("{rel}{suffix}"))
}

/// The string `s` as read from a file in `dir`: what [`written`] made of
/// an absolute path, made absolute again.
fn read(s: &str, dir: &Path) -> Option<String> {
    if !(s.starts_with("./") || s.starts_with("../")) {
        return None;
    }
    let (path, suffix) = split_suffix(s);
    if !a_model(path) {
        return None;
    }
    Some(format!("{}{suffix}", resolve(dir, path).to_string_lossy()))
}

/// Each string of `value` (values, lists' items and maps' keys) through
/// `change`, where it gives one.
fn strings(value: &mut Value, change: &dyn Fn(&str) -> Option<String>) {
    match value {
        Value::String(s) => {
            if let Some(new) = change(s) {
                *s = new;
            }
        }
        Value::Array(items) => {
            for v in items {
                strings(v, change);
            }
        }
        Value::Object(members) => {
            let old = std::mem::take(members);
            let mut out = Map::new();
            for (key, mut v) in old {
                strings(&mut v, change);
                out.insert(change(&key).unwrap_or(key), v);
            }
            *members = out;
        }
        _ => {}
    }
}

/// The members of [`MEMBERS`] in `value`, at any depth, through `change`.
fn members(value: &mut Value, change: &dyn Fn(&mut Map<String, Value>)) {
    match value {
        Value::Object(m) => {
            change(m);
            for v in m.values_mut() {
                members(v, change);
            }
        }
        Value::Array(items) => {
            for v in items {
                members(v, change);
            }
        }
        _ => {}
    }
}

/// Every path in `value` to a file in the folder `from`, or below it, made one
/// to the same file in `to`: an assembly's own parts, which
/// lie in a folder of the app's while it is open and in its file at rest.
pub fn rebase(value: &mut Value, from: &Path, to: &Path) {
    let from = from.to_string_lossy();
    let to = to.to_string_lossy();
    strings(value, &|s| {
        let rest = s.strip_prefix(&*from)?;
        rest.starts_with(['/', '\\']).then(|| format!("{to}{rest}"))
    });
}

/// Every path in `value` to a file of `files`, by where it was, made one to
/// where it is, what follows a model's name kept as it is.
pub fn moved(value: &mut Value, files: &BTreeMap<PathBuf, PathBuf>) {
    if files.is_empty() {
        return;
    }
    strings(value, &|s| {
        let (path, suffix) = split_suffix(s);
        let to = files.get(Path::new(path)).filter(|_| a_model(path))?;
        Some(format!("{}{suffix}", to.to_string_lossy()))
    });
}

/// Every absolute path in `value` made relative to `dir`, as a file holding
/// it is written there: see the module's header.
pub fn to_relative(value: &mut Value, dir: &Path) {
    members(value, &|m| {
        for (key, rel_key) in MEMBERS {
            let rel = match m.get(key) {
                Some(Value::String(p)) => relative(dir, Path::new(p)),
                _ => None,
            };
            if let Some(rel) = rel {
                m.remove(key);
                m.insert(rel_key.into(), Value::String(rel));
            }
        }
    });
    strings(value, &|s| written(s, dir));
}

/// Every relative path [`to_relative`] wrote made absolute again against
/// `dir`, the folder of the file being read. A file written before keeps
/// its absolute paths as they are.
pub fn to_absolute(value: &mut Value, dir: &Path) {
    members(value, &|m| {
        for (key, rel_key) in MEMBERS {
            if let Some(Value::String(rel)) = m.remove(rel_key) {
                let path = resolve(dir, &rel).to_string_lossy().into_owned();
                m.insert(key.into(), Value::String(path));
            }
        }
    });
    strings(value, &|s| read(s, dir));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[cfg(unix)]
    #[test]
    fn a_path_is_kept_relative_to_the_files_folder_and_found_again_from_another() {
        let from = Path::new("/home/someone/boat");
        assert_eq!(
            relative(from, Path::new("/home/someone/boat/Hull.vola")).as_deref(),
            Some("Hull.vola")
        );
        assert_eq!(
            relative(
                Path::new("/home/someone/boat/Drawings"),
                Path::new("/home/someone/boat/Hull.vola")
            )
            .as_deref(),
            Some("../Hull.vola")
        );
        assert_eq!(relative(from, Path::new("relative.vola")), None);
        // the same layout anywhere else
        assert_eq!(
            resolve(Path::new("/elsewhere/boat/Drawings"), "../Hull.vola"),
            PathBuf::from("/elsewhere/boat/Hull.vola")
        );
        // written on Windows, read here
        assert_eq!(
            resolve(Path::new("/elsewhere/boat"), "parts\\Rudder.vola"),
            PathBuf::from("/elsewhere/boat/parts/Rudder.vola")
        );
    }

    #[cfg(unix)]
    #[test]
    fn every_absolute_path_in_a_section_goes_and_comes_back() {
        let saved_in = Path::new("/home/someone/boat");
        let mut doc = json!({"objects": {
            "1": {"data": {"kind": "component", "part": {
                "label": "Hull", "path": "/home/someone/boat/Hull.vola", "uid": "u1"}}},
            "2": {"data": {"kind": "import", "path": "/home/someone/boat/parts/Deck.step",
                "file": {"hash": "ab", "name": "Deck.step"}}},
            "3": {"links": [{"target": {"external": {"doc": "u2",
                "file": "/home/someone/Rudder.vola", "body": 1}}}]},
            "4": {"data": {"kind": "sweep", "path": [{"object": "Sketch1"}]}}
        },
        // a BOM's rows by their parts, a body of one, the parts expanded
        "bom": {"cells": {
            "/home/someone/boat/Hull.vola": {"part_number": "LIB-100"},
            "/home/someone/boat/Hardware.vola#3": {"part_number": "LIB-700"},
            "u3": {"part_number": "by its uid"},
            // a folder with a `#`, a body named with a `/`
            "/home/someone/boat/C#/Mast.vola#Port/Stbd": {"part_number": "LIB-800"}},
            "expanded": ["/home/someone/boat/Hardware.vola"]},
        // what a person typed stays as typed
        "note": "/usr/share/dict/words",
        "names": ["Hull.vola", "../not-a-path"]
        });
        let before = doc.clone();
        to_relative(&mut doc, saved_in);
        let written = doc.to_string();
        assert!(!written.contains("/home/someone"), "{written}");
        assert_eq!(doc["objects"]["1"]["data"]["part"]["path_rel"], "Hull.vola");
        assert_eq!(doc["objects"]["2"]["data"]["path_rel"], "parts/Deck.step");
        assert_eq!(
            doc["objects"]["3"]["links"][0]["target"]["external"]["file_rel"],
            "../Rudder.vola"
        );
        assert_eq!(doc["bom"]["cells"]["./Hull.vola"]["part_number"], "LIB-100");
        assert_eq!(
            doc["bom"]["cells"]["./Hardware.vola#3"]["part_number"],
            "LIB-700"
        );
        assert_eq!(doc["bom"]["expanded"][0], "./Hardware.vola");
        assert_eq!(
            doc["bom"]["cells"]["./C#/Mast.vola#Port/Stbd"]["part_number"],
            "LIB-800"
        );
        // what is not a path to a model stays as it is
        assert_eq!(doc["objects"]["2"]["data"]["file"]["name"], "Deck.step");
        assert_eq!(doc["objects"]["4"], before["objects"]["4"]);
        assert_eq!(doc["bom"]["cells"]["u3"], before["bom"]["cells"]["u3"]);
        assert_eq!(doc["note"], before["note"]);
        assert_eq!(doc["names"], before["names"]);

        // opened where it was saved, it is what was saved
        let mut opened = doc.clone();
        to_absolute(&mut opened, saved_in);
        assert_eq!(opened, before);
        // opened from a copy of the folder, each path is the copy's
        let mut moved = doc;
        to_absolute(&mut moved, Path::new("/copies/boat"));
        assert_eq!(
            moved["objects"]["1"]["data"]["part"]["path"],
            "/copies/boat/Hull.vola"
        );
        assert_eq!(
            moved["objects"]["3"]["links"][0]["target"]["external"]["file"],
            "/copies/Rudder.vola"
        );
        assert_eq!(
            moved["bom"]["cells"]["/copies/boat/Hardware.vola#3"]["part_number"],
            "LIB-700"
        );
    }

    #[test]
    fn a_file_written_before_keeps_its_paths_as_they_are() {
        let mut doc = json!({"part": {"path": "/old/place/Hull.vola"},
                             "cells": {"/old/place/Hull.vola": {}}});
        let before = doc.clone();
        to_absolute(&mut doc, Path::new("/new/place"));
        assert_eq!(doc, before);
    }
}
