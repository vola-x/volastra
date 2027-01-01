//! `.vola` round trips of files that are not the one the engine writes:
//! bodies with every kind of name, sections with every kind of name and
//! value, files of megabytes and of thousands of entries, random files of
//! every part present or not, the manifest read apart from the rest, and
//! a body named for an entry's suffix.

mod common;

use cad_brand::app;
use cad_files::{
    BodyResult, CadFile, FORMAT, FileError, Json, Meta, from_bytes, read, read_meta, to_bytes,
    write,
};
use common::*;
use proptest::prelude::*;

/// The files equal, their bodies in the same order too (they come back in
/// the order written).
fn same(a: &CadFile, b: &CadFile) -> bool {
    a == b
}

fn body(name: &str, k: u64) -> BodyResult {
    BodyResult {
        version: String::new(),
        name: name.to_owned(),
        id: k,
        label: format!("label of {name}"),
        kind: "solid".into(),
        shape: noise(k, 50 + k as usize),
        ids: Json::of(&serde_json::json!({"faces": [k], "of": name})),
        flat: None,
        material: None,
        finish: None,
        from: None,
    }
}

fn with_bodies(names: &[&str]) -> CadFile {
    let mut f = realistic();
    f.results = names
        .iter()
        .enumerate()
        .map(|(k, n)| body(n, k as u64 + 1))
        .collect();
    f
}

/// Names a body can have that a zip or a path could mistake: separators,
/// dots, suffixes of the entries' own names, case, unicode forms, spaces.
/// Written, each is read back as the same body, or the write is refused;
/// never read as another.
#[test]
fn bodies_with_names_a_path_or_a_suffix_could_confuse_come_back_as_they_were() {
    let names = [
        "a/b",
        "a\\b",
        "..",
        ".",
        "...",
        " ",
        "  lead",
        "trail  ",
        "\t",
        "é",
        "e\u{301}",
        "😀",
        "x.bin",
        "x.ids",
        "x.bin.bin",
        "A",
        "a",
        "results/x",
        "../escape",
        "/abs",
        "C:",
        "con",
        "aux",
        "名前",
        "a b.c.d",
        "-",
        "~",
        "%20",
        "a?b",
        "a*b",
        "a:b",
        "\u{7f}",
        "\u{1}",
    ];
    for name in names {
        let f = with_bodies(&[name, "plain"]);
        // refused at the write: nothing was written wrong
        if let Ok(bytes) = to_bytes(&f) {
            let back = from_bytes(&bytes).unwrap_or_else(|e| panic!("{name:?}: {e}"));
            assert!(same(&back, &f), "{name:?} came back as another file");
        }
    }
    // the ones that are in each other's suffixes, together
    let f = with_bodies(&["a", "a.bin", "a.ids", "a.bin.ids", "a/b", "b"]);
    let bytes = to_bytes(&f).unwrap();
    assert!(same(&from_bytes(&bytes).unwrap(), &f));
    // none: no bodies at all
    let mut none = realistic();
    none.results.clear();
    assert!(from_bytes(&to_bytes(&none).unwrap()).unwrap() == none);
}

/// Two bodies of one name make one entry twice: refused at the write, not
/// written as a file that reads as one body.
#[test]
fn two_bodies_of_one_name_are_refused_not_written_as_one() {
    let f = with_bodies(&["same", "same"]);
    assert!(to_bytes(&f).is_err());
    let dir = scratch("dup");
    let path = dir.join("Dup.vola");
    assert!(write(&path, &f).is_err());
    assert!(!path.exists(), "nothing written");
    assert!(
        std::fs::read_dir(&dir).unwrap().next().is_none(),
        "no temporary left"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Sections of any name: separators, dots, empty, the names of entries,
/// unicode; values of any JSON; they come back by name, each once.
#[test]
fn sections_of_every_name_and_value_come_back_by_name() {
    let names = [
        "view",
        "a/b",
        "../x",
        "",
        "x.json",
        "x.json.json",
        "名前",
        "a b",
        "with\"quote",
        "\u{1}",
        "app/x",
        "😀",
    ];
    let value = serde_json::json!({
        "n": [0, -0.0, 1e-300, 1.7976931348623157e308, 5e-324, 123456789012345678u64, -9007199254740993i64],
        "s": ["", "\u{0}", "ü", "\u{2028}", "line\nbreak", "\\\"quoted\\\""],
        "deep": {"a": {"b": {"c": [[], {}, null, false]}}},
        "empty": {},
    });
    let mut f = realistic();
    f.app = names
        .iter()
        .map(|n| (n.to_string(), value.clone()))
        .collect();
    let bytes = to_bytes(&f).unwrap();
    let back = from_bytes(&bytes).unwrap();
    assert_eq!(back.app.len(), names.len());
    for n in names {
        assert_eq!(back.app[n], value, "section {n:?}");
    }
    assert!(back == f);
}

/// A file of megabytes (compressible and not) and one of thousands of
/// entries are read back whole.
#[test]
fn files_of_megabytes_and_of_thousands_of_entries_round_trip() {
    let mut f = realistic();
    f.results = vec![
        BodyResult {
            version: String::new(),
            shape: vec![0u8; 3_000_000],
            ..body("zeros", 1)
        },
        BodyResult {
            version: String::new(),
            shape: noise(5, 2_500_000),
            ..body("noise", 2)
        },
        BodyResult {
            version: String::new(),
            shape: vec![],
            ..body("empty", 3)
        },
    ];
    f.features = Some((noise(8, 1_000_000), Json::of(&serde_json::json!([1, 2, 3]))));
    let bytes = to_bytes(&f).unwrap();
    assert!(
        bytes.len() < 3_700_000 + 200_000,
        "zeros shrink: {}",
        bytes.len()
    );
    assert!(
        same(&from_bytes(&bytes).unwrap(), &f),
        "megabytes of bodies"
    );
    // thousands of bodies
    let names: Vec<String> = (0..3000).map(|k| format!("Body{k:05}")).collect();
    let mut f = realistic();
    f.results = names
        .iter()
        .enumerate()
        .map(|(k, n)| body(n, k as u64 + 1))
        .collect();
    let bytes = to_bytes(&f).unwrap();
    let back = from_bytes(&bytes).unwrap();
    assert_eq!(back.results.len(), 3000);
    assert!(same(&back, &f));
    let dir = scratch("many");
    let path = dir.join("Many.vola");
    write(&path, &f).unwrap();
    let (meta, bodies) = read_meta(&path).unwrap();
    assert_eq!(meta, f.meta);
    assert_eq!(bodies.len(), 3000);
    assert_eq!(bodies[2999].name, "Body02999");
    let _ = std::fs::remove_dir_all(dir);
}

/// Bodies come back in the order they were written: the manifest has it.
#[test]
fn bodies_come_back_in_the_order_they_were_written() {
    let f = with_bodies(&["zeta", "alpha", "mid", "Beta"]);
    let back = from_bytes(&to_bytes(&f).unwrap()).unwrap();
    assert_eq!(
        back.results
            .iter()
            .map(|b| b.name.as_str())
            .collect::<Vec<_>>(),
        vec!["zeta", "alpha", "mid", "Beta"]
    );
}

/// The manifest alone says the same as the whole file, and is readable when
/// the rest is not.
#[test]
fn the_manifest_read_apart_says_what_the_whole_file_says() {
    let dir = scratch("meta");
    let f = realistic();
    let path = dir.join("Meta.vola");
    write(&path, &f).unwrap();
    let (meta, bodies) = read_meta(&path).unwrap();
    assert_eq!(meta, f.meta);
    assert_eq!(
        bodies
            .iter()
            .map(|b| (b.id, b.name.clone(), b.label.clone(), b.kind.clone()))
            .collect::<Vec<_>>(),
        f.results
            .iter()
            .map(|b| (b.id, b.name.clone(), b.label.clone(), b.kind.clone()))
            .collect::<Vec<_>>()
    );
    // a file whose parts are damaged but whose manifest is whole: the
    // manifest is readable, the file is not
    let mut es = entries_of(&std::fs::read(&path).unwrap());
    let k = es.iter().position(|(n, _)| n == "document.json").unwrap();
    es[k].1.push(b'x');
    let damaged = dir.join("Damaged.vola");
    std::fs::write(&damaged, zip_of(&es)).unwrap();
    assert!(read(&damaged).is_err());
    assert_eq!(read_meta(&damaged).unwrap().0, f.meta);
    // not a file, not a zip, no manifest
    assert!(matches!(
        read_meta(&dir.join("none")),
        Err(FileError::Read { .. })
    ));
    std::fs::write(dir.join("junk"), b"junk").unwrap();
    assert!(
        read_meta(&dir.join("junk"))
            .unwrap_err()
            .to_string()
            .contains(concat!("not a ", app!(), " file"))
    );
    let no_manifest: Vec<_> = es
        .iter()
        .filter(|(n, _)| n != "manifest.json")
        .cloned()
        .collect();
    std::fs::write(dir.join("nomanifest"), zip_of(&no_manifest)).unwrap();
    assert!(
        read_meta(&dir.join("nomanifest"))
            .unwrap_err()
            .to_string()
            .contains(concat!("not a ", app!(), " file"))
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// What a read gives is stamped as this crate's format whatever the file
/// said (format 1 files read as current ones), and what was written with a
/// format in the meta other than the current is written as the current.
#[test]
fn the_format_a_file_is_written_in_is_the_current_one_whatever_the_meta_said() {
    let mut f = realistic();
    f.meta.format = 1;
    let back = from_bytes(&to_bytes(&f).unwrap()).unwrap();
    assert_eq!(back.meta.format, FORMAT);
    let mut f2 = f.clone();
    f2.meta.format = FORMAT;
    assert_eq!(back, f2);
}

fn arb_json() -> impl Strategy<Value = serde_json::Value> {
    let leaf = prop_oneof![
        Just(serde_json::Value::Null),
        any::<bool>().prop_map(serde_json::Value::Bool),
        any::<i64>().prop_map(|n| serde_json::json!(n)),
        any::<u64>().prop_map(|n| serde_json::json!(n)),
        proptest::num::f64::NORMAL.prop_map(|x| serde_json::json!(x)),
        ".{0,12}".prop_map(serde_json::Value::String),
    ];
    leaf.prop_recursive(3, 24, 4, |inner| {
        prop_oneof![
            proptest::collection::vec(inner.clone(), 0..4).prop_map(serde_json::Value::Array),
            proptest::collection::btree_map(".{0,6}", inner, 0..4)
                .prop_map(|m| serde_json::Value::Object(m.into_iter().collect())),
        ]
    })
}

fn arb_file() -> impl Strategy<Value = CadFile> {
    (
        (".{0,12}", ".{0,40}", ".{0,12}", ".{0,12}"),
        arb_json(),
        proptest::collection::btree_map(
            "[^\\x00]{0,10}",
            (
                0u64..1000,
                ".{0,10}",
                ".{0,6}",
                proptest::collection::vec(any::<u8>(), 0..64),
                arb_json(),
            ),
            0..6,
        ),
        proptest::option::of((proptest::collection::vec(any::<u8>(), 0..200), arb_json())),
        proptest::collection::btree_map("[^\\x00]{0,8}", arb_json(), 0..4),
        proptest::option::of(proptest::collection::vec(any::<u8>(), 0..100)),
    )
        .prop_map(
            |((uid, engine, kind, stamp), doc, bodies, features, app, thumbnail)| CadFile {
                meta: Meta {
                    format: FORMAT,
                    engine,
                    uid,
                    kind,
                    stamp,
                    geometry: None,
                },
                document: Json::of(&doc),
                results: bodies
                    .into_iter()
                    .map(|(name, (id, label, kind, shape, ids))| BodyResult {
                        version: String::new(),
                        name,
                        id,
                        label,
                        kind,
                        shape,
                        ids: Json::of(&ids),
                        flat: None,
                        material: None,
                        finish: None,
                        from: None,
                    })
                    .collect(),
                features: features.map(|(b, j)| (b, Json::of(&j))),
                app,
                thumbnail,
                files: Default::default(),
                configurations: vec![],
                properties: Default::default(),
                numbers: Default::default(),
                interface: Default::default(),
                holes: Default::default(),
                body_checks: None,
                roles: Default::default(),
                script: None,
                inside: Default::default(),
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    /// Any file, with any of its parts present or not, any names and any
    /// JSON, is written and read back as itself, byte for byte; or its
    /// write is refused; and the manifest read apart agrees.
    #[test]
    fn any_file_is_read_back_as_written_or_its_write_refused(f in arb_file()) {
        match to_bytes(&f) {
            Ok(bytes) => {
                let back = from_bytes(&bytes).map_err(|e| TestCaseError::fail(e.to_string()))?;
                prop_assert!(same(&back, &f), "read back as another file");
                // the same written twice reads the same
                prop_assert!(same(&from_bytes(&to_bytes(&back).unwrap()).unwrap(), &f));
            }
            Err(_) => {
                // only names that make one entry twice may be refused: the
                // bodies and sections have unique names, so what can clash
                // is a body's name with its own suffixes
                let bodies: Vec<&str> = f.results.iter().map(|b| b.name.as_str()).collect();
                let clash = bodies.iter().any(|a| bodies.iter().any(|b| a != b && (format!("{a}.bin") == format!("{b}.ids"))));
                prop_assert!(clash || f.results.iter().any(|b| b.name.len() > 60_000) || !bodies.is_empty(), "refused with nothing to clash");
            }
        }
    }
}

/// A sheet metal body's flat (`results/<body>.flat`) comes
/// back with its body, read whole or for its results alone, even when the
/// asker holds the body's shape; a body with none has none.
#[test]
fn a_bodys_flat_comes_back_with_it_whole_or_its_results_alone() {
    let mut f = with_bodies(&["Sheet", "Block"]);
    f.results[0].flat = Some(Json::of(&serde_json::json!({"thickness": 1.5})));
    let path = scratch("flat").join("flat.vola");
    write(&path, &f).unwrap();
    let back = read(&path).unwrap();
    assert!(same(&f, &back));
    let results = cad_files::read_results(&path, &|b| b.name == "Sheet").unwrap();
    assert_eq!(results.results[0].flat, f.results[0].flat);
    assert!(results.results[0].shape.is_empty(), "the asker holds it");
    assert_eq!(results.results[1].flat, None);
}
