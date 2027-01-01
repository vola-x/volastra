//! Harness for the file format: files of a realistic make (bodies with
//! shapes that do not shrink, ids, a document, a feature cache, the app's
//! sections, a thumbnail), the zip's own view of where each entry's bytes
//! are, and a thread-counting allocator for the tests that measure
//! memory.

#![allow(dead_code)]

use cad_files::{BodyResult, CadFile, FORMAT, Json, MANIFEST, Meta, every_entry, to_bytes};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::PathBuf;

/// Bytes that do not compress, the same for the same seed.
pub fn noise(seed: u64, n: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

/// A file of the make the engine writes: four bodies of different sizes,
/// a document with numbers in it, a feature cache, three sections, a
/// thumbnail.
pub fn realistic() -> CadFile {
    let numbers: Vec<f64> = (0..60)
        .map(|k| (k as f64 * 0.37).sin() * 1e3 + 1.0 / 3.0)
        .collect();
    let mut app = BTreeMap::new();
    app.insert(
        "view".into(),
        serde_json::json!({"camera": {"eye": [1.5, -2.0, 3.0]}, "objects": []}),
    );
    app.insert(
        "materials".into(),
        serde_json::json!({"a": ["x", 2.5, null, true]}),
    );
    app.insert(
        "drawing".into(),
        serde_json::json!({"sheets": [{"w": 297, "h": 210}]}),
    );
    CadFile {
        meta: Meta {
            format: FORMAT,
            engine: "CAD 0.0.1".into(),
            uid: "0197e7f2-1c3b-7a40-9a55-0c4f2f6d1a11".into(),
            kind: "part".into(),
            stamp: "0197e7f2-9b2e-7c11-8d00-aa11bb22cc33".into(),
            geometry: None,
        },
        document: Json::of(&serde_json::json!({
            "label": "Brackets",
            "model": {"objects": {"1": {"id": 1, "name": "Sketch1"}}, "order": [1], "tip": 1, "next": 2},
            "numbers": numbers,
        })),
        results: (0..4)
            .map(|k| BodyResult {
                version: String::new(),
                name: format!("Body{k}"),
                id: k as u64 + 1,
                label: format!("Boss-Extrude{k}"),
                kind: "solid".into(),
                shape: noise(k as u64 + 1, 300 + 400 * k),
                ids: Json::of(&serde_json::json!({"faces": [{"id": "ab12", "k": k}], "edges": [], "vertices": []})),
                flat: None,
                material: None,
                finish: None,
                from: None,
            })
            .collect(),
        features: Some((
            noise(99, 3000),
            Json::of(&serde_json::json!([{"object": 1, "role": "body", "child": 0}])),
        )),
        app,
        thumbnail: Some(noise(7, 200)),
        files: [("3a9f".to_owned(), noise(11, 900))].into_iter().collect(),
        configurations: vec![],
        properties: Default::default(),
        numbers: Default::default(),
        body_checks: None,
        roles: Default::default(),
        interface: Default::default(),
        holes: Default::default(),
        script: None,
        inside: Default::default(),
    }
}

/// Where each entry's stored bytes lie in the zip: (name, start, end).
pub fn data_ranges(bytes: &[u8]) -> Vec<(String, usize, usize)> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = vec![];
    for i in 0..z.len() {
        let f = z.by_index_raw(i).unwrap();
        let start = f.data_start().unwrap() as usize;
        out.push((
            f.name().unwrap().into_owned(),
            start,
            start + f.compressed_size() as usize,
        ));
    }
    out
}

/// The entries of a zip, whole, in order.
pub fn entries_of(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index(i).unwrap();
            let mut b = vec![];
            f.read_to_end(&mut b).unwrap();
            (f.name().unwrap().into_owned(), b)
        })
        .collect()
}

/// A zip of these entries (stored, as a foreign writer might).
pub fn zip_of(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    for (n, b) in entries {
        w.start_file(n.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        w.write_all(b).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// A file as format 2 wrote it, every entry one of the zip's: what is on
/// disks from before packs.
pub fn older(bytes: &[u8]) -> Vec<u8> {
    let mut v: serde_json::Value = entries_of(bytes)
        .iter()
        .find(|(n, _)| n == MANIFEST)
        .map(|(_, b)| serde_json::from_slice(b).unwrap())
        .unwrap();
    v["format"] = serde_json::json!(2);
    v.as_object_mut().unwrap().remove("packs");
    let mut all = vec![(MANIFEST.to_owned(), serde_json::to_vec(&v).unwrap())];
    all.extend(every_entry(bytes).unwrap());
    zip_of(&all)
}

/// The file [`realistic`] is, written now and as format 2 wrote it.
pub fn both() -> Vec<(CadFile, Vec<u8>)> {
    let f = realistic();
    let now = to_bytes(&f).unwrap();
    let then = older(&now);
    vec![(f.clone(), now), (f, then)]
}

pub fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "cad-files-tests-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
