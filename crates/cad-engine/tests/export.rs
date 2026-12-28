//! `part.export` through the protocol: STL and 3MF of a part's solid
//! bodies: how the files are named and laid out, each body meshed from a copy of
//! it and wound outward, nothing written over unless asked, and what cannot be
//! exported refused in the app's words. The bytes are kept in `cad-baselines`.

mod common;

use cad_engine::Engine;
use common::*;
use serde_json::json;
use std::io::Read;
use std::path::Path;

/// Two boxes, the first with a rounded corner: two solid bodies.
fn two_bodies(e: &mut Engine) -> cad_core::ids::DocId {
    let doc = part(e, "Bracket");
    boss(e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let r = fillet(e, doc, 20.0, 0.0, 2.0);
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    boss(e, doc, 40.0, 0.0, 8.0, 8.0, 8.0);
    doc
}

fn bodies(e: &mut Engine, doc: cad_core::ids::DocId) -> Vec<(String, String)> {
    tree(e, doc)["part"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["name"].as_str().unwrap().to_owned(),
                b["label"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn f32_at(b: &[u8], at: usize) -> f64 {
    f32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as f64
}

/// A binary STL read: its header and every triangle's normal and corners.
fn stl(path: &Path) -> (String, Vec<[[f64; 3]; 4]>) {
    let b = std::fs::read(path).unwrap();
    let header = String::from_utf8_lossy(&b[..80]).trim_end().to_owned();
    let count = u32::from_le_bytes(b[80..84].try_into().unwrap()) as usize;
    assert_eq!(b.len(), 84 + 50 * count, "{}", path.display());
    let tris = (0..count)
        .map(|t| {
            let at = 84 + 50 * t;
            let v = |k: usize| {
                [
                    f32_at(&b, at + 12 * k),
                    f32_at(&b, at + 12 * k + 4),
                    f32_at(&b, at + 12 * k + 8),
                ]
            };
            assert_eq!(&b[at + 48..at + 50], &[0, 0]);
            [v(0), v(1), v(2), v(3)]
        })
        .collect();
    (header, tris)
}

/// Each triangle's normal unit and its own, and the whole wound outward
/// (a positive volume).
fn assert_outward(tris: &[[[f64; 3]; 4]]) {
    let mut volume = 0.0;
    for [n, a, b, c] in tris {
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let w = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let len = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
        let nl = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        assert!((nl - 1.0).abs() < 1e-5, "{n:?}");
        if len > 1e-9 {
            assert!(
                (n[0] * w[0] + n[1] * w[1] + n[2] * w[2]) / len > 0.99,
                "{n:?} against {w:?}"
            );
        }
        volume += (a[0] * (b[1] * c[2] - c[1] * b[2]) - a[1] * (b[0] * c[2] - c[0] * b[2])
            + a[2] * (b[0] * c[1] - c[0] * b[1]))
            / 6.0;
    }
    assert!(volume > 0.0, "wound inward: {volume}");
}

fn zip_entries(path: &Path) -> Vec<(String, String)> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index(i).unwrap();
            assert_eq!(f.compression(), zip::CompressionMethod::Deflated);
            let mut s = String::new();
            f.read_to_string(&mut s).unwrap();
            (f.name().expect("a name").to_string(), s)
        })
        .collect()
}

#[test]
fn a_parts_bodies_export_as_one_stl_wound_outward() {
    let dir = scratch("export-stl");
    let mut e = Engine::default();
    let doc = two_bodies(&mut e);
    let path = dir.join("bracket.stl");
    let r = call(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": path, "format": "stl"}),
    );
    assert_eq!(r["files"], json!([path]));
    assert_eq!(r["bodies"], 2);
    assert_eq!(
        r.get("skipped")
            .map_or(0, |s| s.as_array().map_or(0, Vec::len)),
        0
    );
    let (header, tris) = stl(&path);
    assert_eq!(header, format!("{} Bracket", cad_brand::APP));
    assert_eq!(tris.len() as u64, r["triangles"].as_u64().unwrap());
    assert_outward(&tris);
    // finer, more triangles; the box stays two triangles a face
    let fine = dir.join("fine.stl");
    let r2 = call(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": fine, "format": "stl", "tolerance": 0.002}),
    );
    assert!(
        r2["triangles"].as_u64() > r["triangles"].as_u64(),
        "{r2} {r}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn per_body_stl_files_are_named_after_their_bodies() {
    let dir = scratch("export-per-body");
    let mut e = Engine::default();
    let doc = two_bodies(&mut e);
    let named = bodies(&mut e, doc);
    let path = dir.join("bracket.stl");
    let r = call(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": path, "format": "stl", "per_body": true}),
    );
    let files: Vec<String> = r["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap().to_owned())
        .collect();
    let want: Vec<String> = named
        .iter()
        .map(|(_, label)| {
            dir.join(format!("bracket - {label}.stl"))
                .display()
                .to_string()
        })
        .collect();
    assert_eq!(files, want);
    for (f, (_, label)) in files.iter().zip(&named) {
        let (header, tris) = stl(Path::new(f));
        assert_eq!(header, format!("{} Bracket {label}", cad_brand::APP));
        assert_outward(&tris);
    }
    // one body asked: one file, the path itself
    let one = dir.join("one.stl");
    let r = call(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": one, "format": "stl", "per_body": true, "bodies": [named[1].0]}),
    );
    assert_eq!(r["files"], json!([one]));
    assert_eq!(r["bodies"], 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_3mf_has_an_object_a_body_coloured_by_its_look() {
    let dir = scratch("export-3mf");
    let mut e = Engine::default();
    let doc = two_bodies(&mut e);
    let named = bodies(&mut e, doc);
    let path = dir.join("bracket.3mf");
    let r = call(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": path, "format": "3mf",
               "looks": [{"body": named[0].0, "name": "Brushed \"steel\" & 'oak'", "color": [10, 200, 255]}]}),
    );
    assert_eq!(r["bodies"], 2);
    let entries = zip_entries(&path);
    let names: Vec<&str> = entries.iter().map(|e| e.0.as_str()).collect();
    assert_eq!(
        names,
        ["[Content_Types].xml", "_rels/.rels", "3D/3dmodel.model"]
    );
    let model = &entries[2].1;
    assert!(
        model.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\"")
    );
    assert!(model.contains("<metadata name=\"Title\">Bracket</metadata>"));
    // the look's name quoted as Python's quoteattr quotes it
    assert!(
        model.contains(
            "<base name=\"Brushed &quot;steel&quot; &amp; 'oak'\" displaycolor=\"#0AC8FFFF\"/>"
        ),
        "{}",
        &model[..600]
    );
    assert!(model.contains(&format!(
        "<object id=\"1\" type=\"model\" name=\"{}\" pid=\"3\" pindex=\"0\">",
        named[0].1
    )));
    assert!(model.contains(&format!(
        "<object id=\"2\" type=\"model\" name=\"{}\"><mesh>",
        named[1].1
    )));
    assert!(model.ends_with("<item objectid=\"1\"/>\n<item objectid=\"2\"/>\n</build></model>"));
    // every number with six decimals, as %.6f writes it
    let vertex = model.lines().find(|l| l.starts_with("<vertex ")).unwrap();
    for part in vertex.split('"').skip(1).step_by(2) {
        let (_, frac) = part.split_once('.').unwrap();
        assert_eq!(frac.len(), 6, "{vertex}");
    }
    let triangles = model.matches("<triangle ").count() as u64;
    assert_eq!(triangles, r["triangles"].as_u64().unwrap());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn nothing_is_written_over_unless_asked() {
    let dir = scratch("export-replace");
    let mut e = Engine::default();
    let doc = two_bodies(&mut e);
    // (joined a folder at a time: the engine says it with the system's separators)
    let path = dir.join("nested").join("bracket.stl");
    call(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": path, "format": "stl"}),
    );
    let before = std::fs::read(&path).unwrap();
    std::fs::write(&path, b"mine").unwrap();
    let r = call(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": path, "format": "stl"}),
    );
    assert_eq!(r["files"], json!([]));
    assert_eq!(r["exists"], json!([path]));
    assert_eq!(
        std::fs::read(&path).unwrap(),
        b"mine",
        "written over unasked"
    );
    let r = call(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": path, "format": "stl", "replace": true}),
    );
    assert_eq!(r["files"], json!([path]));
    assert_eq!(
        std::fs::read(&path).unwrap(),
        before,
        "the same file again, to the byte"
    );
    // per body: asked about every file it would write
    let each = dir.join("each.stl");
    let made = call(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": each, "format": "stl", "per_body": true}),
    );
    let r = call(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": each, "format": "stl", "per_body": true}),
    );
    assert_eq!(r["exists"], made["files"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn what_cannot_be_exported_is_refused_in_cads_words() {
    let dir = scratch("export-refused");
    let mut e = Engine::default();
    let empty = part(&mut e, "Empty");
    let path = dir.join("x.stl");
    assert_eq!(
        refused(
            &mut e,
            "part.export",
            json!({"doc": empty, "path": path, "format": "stl"})
        ),
        "The part does not have any bodies to export yet"
    );
    let doc = two_bodies(&mut e);
    for tolerance in [json!(0.0), json!(-1.0)] {
        assert_eq!(
            refused(
                &mut e,
                "part.export",
                json!({"doc": doc, "path": path, "format": "stl", "tolerance": tolerance})
            ),
            "Type a tolerance of more than 0 mm"
        );
    }
    assert_eq!(
        refused(
            &mut e,
            "part.export",
            json!({"doc": doc, "path": path, "format": "stl", "bodies": ["NotThere"]})
        ),
        "A body to export is no longer in the part"
    );
    assert_eq!(
        refused(
            &mut e,
            "part.export",
            json!({"doc": doc, "path": "", "format": "stl"})
        ),
        "Choose where to export to"
    );
    // STEP takes them all (tests/import.rs); refused alike
    assert_eq!(
        refused(
            &mut e,
            "part.export",
            json!({"doc": empty, "path": dir.join("x.step"), "format": "step"})
        ),
        "The part does not have any bodies to export yet"
    );
    assert!(
        !path.exists() && !dir.join("x.step").exists(),
        "nothing written"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_that_cannot_be_written_says_why() {
    let dir = scratch("export-unwritable");
    let mut e = Engine::default();
    let doc = two_bodies(&mut e);
    // a folder where the file would go
    let path = dir.join("taken.stl");
    std::fs::create_dir_all(&path).unwrap();
    let why = refused(
        &mut e,
        "part.export",
        json!({"doc": doc, "path": path, "format": "stl", "replace": true}),
    );
    assert!(why.starts_with("taken.stl could not be written"), "{why}");
    let _ = std::fs::remove_dir_all(dir);
}
