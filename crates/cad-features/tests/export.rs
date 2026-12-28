//! The writers of `part.export` without a
//! shape: `file_per_body` held to a model of its rule on thousands of random
//! sequences of labels, and to its cost on thousands of bodies alike; the STL's
//! layout byte by byte on meshes made by hand. (The same writers
//! are held to Python's bytes in `cad-baselines`, `mesh_python.rs`.)

use cad_brand::app;
use cad_features::export::{ExportMesh, ThreeMfObject, file_per_body, stl_bytes, three_mf_model};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

/// The rule, written plainly: `<stem> - <label><ext>` with every character of the
/// label but a letter, digit, `_`, space, `.` and `-` made `_`, the ends' spaces
/// cut and "Body" for nothing, numbered on (` 2`, ` 3`...) where the name was taken,
/// whatever its case (a disk that folds case has one file for both). Letters here are ASCII: the model is for the labels
/// generated below.
fn model(path: &str, label: &str, taken: &mut HashSet<String>) -> String {
    let (stem, ext) = match path.rfind('.') {
        Some(at) if at > path.rfind('/').map_or(0, |s| s + 1) => (&path[..at], &path[at..]),
        _ => (path, ""),
    };
    let clean: String = label
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | ' ' | '.' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let clean = clean.trim_matches(' ');
    let clean = if clean.is_empty() { "Body" } else { clean };
    let mut out = format!("{stem} - {clean}{ext}");
    let mut n = 2;
    while taken.contains(&out.to_ascii_lowercase()) {
        out = format!("{stem} - {clean} {n}{ext}");
        n += 1;
    }
    taken.insert(out.to_ascii_lowercase());
    out
}

/// A seeded stream (xorshift).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// Over three thousand random sequences of up to forty labels from an alphabet
/// of a few characters (so that names meet), on paths with and without an
/// extension, a dotted folder, a leading dot: each body's file is the model's.
#[test]
fn file_names_follow_their_rule_over_thousands_of_random_label_sequences() {
    let alphabet: Vec<&str> = vec![
        "a", "B", "a ", " b", "a/b", "a_b", "a?b", ".", "..", " ", "", "Body", "Body 2", "x-y",
        "x.y", "9",
    ];
    let paths = [
        "/o/m.stl", "/o/m", "/o.d/m", "/o/.stl", "/o/a.b.c", "m.stl", "/o/m.",
    ];
    let mut rng = Rng(0x9E3779B97F4A7C15);
    let mut checked = 0;
    for round in 0..3500 {
        let path = paths[round % paths.len()];
        let n = 1 + (rng.next() % 40) as usize;
        let labels: Vec<&str> = (0..n)
            .map(|_| alphabet[(rng.next() % alphabet.len() as u64) as usize])
            .collect();
        let mut taken = vec![];
        let mut want_taken = HashSet::new();
        for label in &labels {
            let got = file_per_body(Path::new(path), label, &mut taken)
                .display()
                .to_string();
            assert_eq!(
                got,
                model(path, label, &mut want_taken),
                "{path} with {labels:?}, at {label:?}"
            );
        }
        checked += 1;
    }
    assert!(checked > 2500, "{checked}");
}

/// A label met many times is numbered on, each name once: three hundred
/// bodies alike are `Body`, `Body 2` to `Body 300`, then another label that
/// collides with one of the numbered goes on past it.
#[test]
fn three_hundred_bodies_alike_are_numbered_to_three_hundred() {
    let mut taken = vec![];
    let names: Vec<String> = (0..300)
        .map(|_| {
            file_per_body(Path::new("/o/m.stl"), "Body", &mut taken)
                .display()
                .to_string()
        })
        .collect();
    assert_eq!(names[0], "/o/m - Body.stl");
    for (k, n) in names.iter().enumerate().skip(1) {
        assert_eq!(*n, format!("/o/m - Body {}.stl", k + 1));
    }
    // a body labelled as one of the numbered names goes past the rest
    let more = file_per_body(Path::new("/o/m.stl"), "Body 7", &mut taken)
        .display()
        .to_string();
    assert_eq!(more, "/o/m - Body 7 2.stl");
    assert_eq!(
        file_per_body(Path::new("/o/m.stl"), "Body", &mut taken)
            .display()
            .to_string(),
        "/o/m - Body 301.stl"
    );
}

/// Numbering three thousand bodies alike takes work that grows as the square of
/// them (about 4.5 million names tried), where a scan of the names taken for each
/// try makes it the cube (10^10 comparisons, minutes). The kernel's set does the square
/// in a fraction of a second.
#[test]
fn naming_a_thousand_bodies_alike_is_quadratic_not_cubic() {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let began = std::time::Instant::now();
        let mut taken: Vec<PathBuf> = vec![];
        for _ in 0..3000 {
            file_per_body(Path::new("/o/m.stl"), "Body", &mut taken);
        }
        let _ = tx.send(began.elapsed());
    });
    let took = rx
        .recv_timeout(Duration::from_secs(10))
        .unwrap_or_else(|_| panic!("3000 names alike took over 10 s"));
    assert!(
        took < Duration::from_secs(5),
        "3000 names alike took {took:?}"
    );
}

fn mesh(points: &[[f64; 3]], triangles: &[[u32; 3]]) -> ExportMesh {
    ExportMesh {
        points: points.to_vec(),
        triangles: triangles.to_vec(),
    }
}

fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// The binary STL laid out byte by byte: 80 of header (`the app <title>` to 80
/// characters, `?` for each one past ASCII, spaces after), the count, and for each
/// triangle fifty bytes, the normal and three corners as float32 and two zero bytes.
#[test]
fn an_stl_is_an_80_byte_header_a_count_and_fifty_bytes_a_triangle() {
    let a = mesh(
        &[
            [0.0, 0.0, 0.0],
            [4.0, 0.0, 0.0],
            [0.0, 3.0, 0.0],
            [0.0, 0.0, 2.0],
        ],
        &[[0, 1, 2], [0, 3, 1]],
    );
    let b = mesh(
        &[[0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [0.0, 1.0, 1.0]],
        &[[0, 1, 2], [0, 0, 1]],
    );
    let bytes = stl_bytes(&[&a, &ExportMesh::default(), &b], "Été");
    assert_eq!(bytes.len(), 84 + 50 * 4);
    assert_eq!(
        &bytes[..80],
        format!("{:<80}", concat!(app!(), " ?t?")).as_bytes()
    );
    assert_eq!(u32::from_le_bytes(bytes[80..84].try_into().unwrap()), 4);
    // the first triangle: counter-clockwise in z=0: its normal +z, then its three corners
    let t0 = 84;
    assert_eq!(
        [
            f32_at(&bytes, t0),
            f32_at(&bytes, t0 + 4),
            f32_at(&bytes, t0 + 8)
        ],
        [0.0, 0.0, 1.0]
    );
    assert_eq!(f32_at(&bytes, t0 + 12 + 4), 0.0);
    assert_eq!(f32_at(&bytes, t0 + 24), 4.0);
    assert_eq!(&bytes[t0 + 48..t0 + 50], [0, 0]);
    // the second: (0,0,0) (0,0,2) (4,0,0): its normal -y... and unit
    let t1 = 84 + 50;
    let n = [
        f32_at(&bytes, t1),
        f32_at(&bytes, t1 + 4),
        f32_at(&bytes, t1 + 8),
    ];
    assert!(
        (n[0] * n[0] + n[1] * n[1] + n[2] * n[2] - 1.0).abs() < 1e-6,
        "{n:?}"
    );
    assert_eq!(n, [0.0, 1.0, 0.0]);
    // the third body's first triangle follows the first body's two (an empty body between adds none)
    assert_eq!(f32_at(&bytes, 84 + 100 + 12 + 8), 1.0);
    // a triangle with its three corners on one place has no normal: zeros, not NaN
    let t3 = 84 + 150;
    assert_eq!(
        [
            f32_at(&bytes, t3),
            f32_at(&bytes, t3 + 4),
            f32_at(&bytes, t3 + 8)
        ],
        [0.0, 0.0, 0.0]
    );
    // a mesh of nothing is a header and a count of nought
    assert_eq!(stl_bytes(&[], "x").len(), 84);
    assert_eq!(stl_bytes(&[&ExportMesh::default()], "x").len(), 84);
    assert_eq!(&stl_bytes(&[], "x")[80..84], [0, 0, 0, 0]);
}

/// The 3MF's number of base materials and objects, and its ids: the materials'
/// group is one past the last object, each look's material once.
#[test]
fn a_3mf_numbers_its_objects_and_puts_its_materials_one_past_them() {
    let m = mesh(
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        &[[0, 1, 2]],
    );
    let objects: Vec<ThreeMfObject> = (0..7)
        .map(|k| ThreeMfObject {
            name: "n",
            mesh: &m,
            rgb: (k % 2 == 0).then_some([k as u8, 0, 255]),
            material: if k % 4 == 0 { "A" } else { "B" },
        })
        .collect();
    let text = three_mf_model(&objects, "T");
    assert!(text.contains("<basematerials id=\"8\">"));
    assert_eq!(text.matches("<base name=").count(), 2);
    assert_eq!(text.matches("<object id=").count(), 7);
    // object 5 (the third coloured, of material A) and object 7 (of B) take their material's place
    assert!(
        text.contains("<object id=\"5\" type=\"model\" name=\"n\" pid=\"8\" pindex=\"0\">"),
        "{text}"
    );
    assert!(
        text.contains("<object id=\"7\" type=\"model\" name=\"n\" pid=\"8\" pindex=\"1\">"),
        "{text}"
    );
    // the objects with no look have no property
    assert!(
        text.contains("<object id=\"2\" type=\"model\" name=\"n\"><mesh>"),
        "{text}"
    );
    // each material's first colour is the first object that gave it
    assert!(
        text.contains("<base name=\"A\" displaycolor=\"#0000FFFF\"/>"),
        "{text}"
    );
    assert!(
        text.contains("<base name=\"B\" displaycolor=\"#0200FFFF\"/>"),
        "{text}"
    );
    // nothing coloured: no group of materials at all
    let plain: Vec<ThreeMfObject> = (0..3)
        .map(|_| ThreeMfObject {
            name: "n",
            mesh: &m,
            rgb: None,
            material: "n",
        })
        .collect();
    assert!(!three_mf_model(&plain, "T").contains("basematerials"));
    // and no objects: a model with a resources element holding nothing
    assert!(
        three_mf_model(&[], "T").contains("<resources>\n</resources><build>\n</build></model>")
    );
}
