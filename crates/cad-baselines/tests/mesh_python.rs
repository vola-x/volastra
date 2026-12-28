//! What a file is written with, held to Python's own (`cases/python.json`), whose
//! rules the first exports followed: `x ** 2` (libm's `pow`, a last bit from
//! `x * x` for one float in 800), `%.6f`, the names of the files a body of its own
//! is written to, the STL's header and normals, the 3MF's escaping of names,
//! titles and looks.

mod python;

use cad_baselines::mesh::{digest, stl_as_kept, three_mf_as_kept};
use cad_features::export::{
    ExportMesh, ThreeMfObject, file_per_body, py_square, stl_bytes, three_mf_bytes,
    three_mf_entries, three_mf_model,
};
use python::{PyObject, parse_hex_float, python};
use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;

/// splitmix64: the floats the tables were made of.
struct SplitMix(u64);

impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A float of either sign, an exponent in `[e_lo, e_hi]`, any mantissa.
    fn float(&mut self, e_lo: i32, e_hi: i32) -> f64 {
        let a = self.next();
        let b = self.next();
        let e = e_lo as i64 + ((a & 0xFFFF) % (e_hi - e_lo + 1) as u64) as i64;
        let bits = ((a >> 63) << 63) | (((1023 + e) as u64) << 52) | (b & ((1 << 52) - 1));
        f64::from_bits(bits)
    }
}

/// Python's `x ** 2` is libm's `pow`, which is not always `x * x`: over four
/// hundred thousand floats of every sign and a wide range of sizes, the
/// engine's square is Python's, to the last bit, including the 500 or so
/// where it parts from `x * x`.
#[test]
fn x_squared_is_pythons_over_four_hundred_thousand_floats() {
    let sq = &python().squares;
    let mut rng = SplitMix(sq.seed);
    let mut next_diff = sq.diffs.iter().peekable();
    let mut differing = 0;
    for k in 0..sq.count {
        let x = rng.float(sq.e_lo, sq.e_hi);
        let ours = py_square(x);
        match next_diff.peek() {
            Some((i, python, plain)) if *i == k => {
                assert_eq!(
                    ours.to_bits(),
                    parse_hex_float(python).to_bits(),
                    "float {k}: {x:e}"
                );
                assert_eq!(
                    (x * x).to_bits(),
                    parse_hex_float(plain).to_bits(),
                    "float {k}: the table's x * x"
                );
                assert_ne!(
                    ours,
                    x * x,
                    "float {k}: the case is for floats where pow is not x * x"
                );
                differing += 1;
                next_diff.next();
            }
            _ => assert_eq!(ours.to_bits(), (x * x).to_bits(), "float {k}: {x:e}"),
        }
    }
    assert!(next_diff.next().is_none());
    assert!(
        differing > 300,
        "{differing} floats where x ** 2 is not x * x"
    );
}

/// `x ** 2` of the floats that are special to Python's `float_pow`: zero of
/// either sign is zero, plus and minus one are one, a NaN stays one, infinity
/// stays infinity.
#[test]
fn x_squared_of_the_special_floats_is_pythons() {
    assert_eq!(py_square(0.0).to_bits(), 0.0f64.to_bits());
    assert_eq!(
        py_square(-0.0).to_bits(),
        0.0f64.to_bits(),
        "(-0.0) ** 2 is +0.0"
    );
    assert_eq!(py_square(1.0), 1.0);
    assert_eq!(py_square(-1.0), 1.0);
    assert!(py_square(f64::NAN).is_nan());
    assert_eq!(py_square(f64::INFINITY), f64::INFINITY);
    assert_eq!(py_square(f64::NEG_INFINITY), f64::INFINITY);
    assert_eq!(py_square(5e-324), 0.0, "underflow is zero, not an error");
    assert_eq!(py_square(3.0), 9.0);
    assert_eq!(py_square(-3.0), 9.0);
}

/// `%.6f` is Rust's `{:.6}`: ties to even at the seventh decimal on the exact
/// binary value, a negative zero signed, the neighbours of a tie either side
/// of it, the largest and least floats whole; and over forty thousand floats
/// of sizes from 1e-7 to 1e12 the same text.
#[test]
fn six_decimals_are_pythons_on_awkward_floats_and_forty_thousand_generated() {
    let f = &python().formats;
    assert!(f.specials.len() > 900, "{}", f.specials.len());
    for (hex, text) in &f.specials {
        let x = parse_hex_float(hex);
        assert_eq!(&format!("{x:.6}"), text, "{hex}");
    }
    let s = &f.sample;
    let mut rng = SplitMix(s.seed);
    for (b, want) in s.blocks.iter().enumerate() {
        let text: Vec<String> = (0..s.block)
            .map(|_| format!("{:.6}", rng.float(s.e_lo, s.e_hi)))
            .collect();
        assert_eq!(
            &digest(text.join("\n").as_bytes()),
            want,
            "block {b} of {}",
            s.block
        );
    }
    assert_eq!(s.blocks.len() * s.block, s.count);
}

fn mesh_of(o: &PyObject) -> ExportMesh {
    ExportMesh {
        points: o.points.clone(),
        triangles: o.triangles.clone(),
    }
}

/// The STL and 3MF of small meshes under every awkward name: the
/// header cut at eighty characters with `?` for each one past ASCII, the
/// escaping of `&`, `<`, `>`, quotes of both kinds, tabs and line ends, 80
/// and 81 characters, 5000, control characters, emoji, right-to-left text.
#[test]
fn the_stl_and_3mf_of_awkward_names_and_looks_are_right_to_the_byte() {
    let mut bad = vec![];
    for x in &python().exports {
        let meshes: Vec<ExportMesh> = x.objects.iter().map(mesh_of).collect();
        let refs: Vec<&ExportMesh> = meshes.iter().collect();
        let stl = stl_as_kept(stl_bytes(&refs, &x.title), &x.title);
        if (digest(&stl), stl.len()) != (x.stl_sha.clone(), x.stl_bytes) {
            bad.push(format!("{}: the STL of {:?}", x.name, trim(&x.title)));
        }
        let objects: Vec<ThreeMfObject> = x
            .objects
            .iter()
            .zip(&meshes)
            .map(|(o, mesh)| ThreeMfObject {
                name: &o.name,
                mesh,
                rgb: o.rgb,
                material: &o.material,
            })
            .collect();
        let got: Vec<(String, String, u64)> = three_mf_entries(&objects, &x.title)
            .into_iter()
            .map(|(n, d)| (n.to_owned(), three_mf_as_kept(d)))
            .map(|(n, d)| (n, digest(&d), d.len() as u64))
            .collect();
        let want: Vec<(String, String, u64)> = x
            .three_mf
            .iter()
            .map(|e| (e.0.clone(), e.1.clone(), e.2))
            .collect();
        if got != want {
            let at = got.iter().zip(&want).position(|(a, b)| a != b);
            bad.push(format!(
                "{}: the 3MF of {:?} differs at entry {at:?}",
                x.name,
                trim(&x.title)
            ));
        }
    }
    assert!(python().exports.len() >= 50);
    assert!(
        bad.is_empty(),
        "{} exports differ:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

fn trim(s: &str) -> String {
    s.chars().take(30).collect()
}

/// The file names of bodies written one to a file, numbered on
/// where two names meet, for the paths and labels whose characters Python and
/// Rust agree on: ASCII, collisions, spaces, dots, long names, dotted folders,
/// letters of scripts without combining marks.
#[test]
fn per_body_file_names_are_pythons_where_the_characters_agree() {
    let differing = differing_characters();
    let mut checked = 0;
    for c in &python().file_names {
        if c.labels
            .iter()
            .any(|l| l.chars().any(|ch| differing.contains(&(ch as u32))))
        {
            continue;
        }
        let mut taken = vec![];
        let got: Vec<String> = c
            .labels
            .iter()
            .map(|l| {
                file_per_body(Path::new(&c.path), l, &mut taken)
                    .display()
                    .to_string()
            })
            .collect();
        assert_eq!(got, c.outs, "{} with {:?}", c.path, c.labels);
        checked += 1;
    }
    assert!(checked >= 60, "{checked} cases");
}

/// The code points Python's Unicode data assigns where Python's `\w` and
/// Rust's alphanumeric disagree.
fn differing_characters() -> BTreeSet<u32> {
    let w = &python().word_runs;
    let in_runs = |runs: &[(u32, u32)], c: u32| {
        let k = runs.partition_point(|r| r.1 < c);
        runs.get(k).is_some_and(|r| r.0 <= c)
    };
    let mut out = BTreeSet::new();
    for c in 0..=0x10FFFFu32 {
        let Some(ch) = char::from_u32(c) else {
            continue;
        };
        if !in_runs(&w.assigned, c) {
            continue;
        }
        let rust = ch.is_alphanumeric() || ch == '_';
        if rust != in_runs(&w.word, c) {
            out.insert(c);
        }
    }
    out
}

/// What a body's name becomes in the name of its file (`re.sub(r"[^\w .-]",
/// "_", label)`): a letter, digit or underscore stays, and so does a space, a
/// dot and a hyphen, and the rest is an underscore, one character at a time, for
/// every character Python knows: not the combining marks of
/// Hebrew, Arabic and the scripts of India nor the enclosed letters, which
/// Rust's `char::is_alphanumeric` calls alphabetic and Python's `\w` does not
/// (the file a body has always been written to).
#[test]
fn every_character_a_file_name_keeps_is_one_python_keeps() {
    let w = &python().word_runs;
    let in_runs = |runs: &[(u32, u32)], c: u32| {
        let k = runs.partition_point(|r| r.1 < c);
        runs.get(k).is_some_and(|r| r.0 <= c)
    };
    let mut wrong = vec![];
    for c in 0..=0x10FFFFu32 {
        let Some(ch) = char::from_u32(c) else {
            continue;
        };
        if !in_runs(&w.assigned, c) {
            continue;
        }
        let label = format!("a{ch}b");
        let name = file_per_body(Path::new("/x/m.stl"), &label, &mut vec![])
            .display()
            .to_string();
        let kept = name == format!("/x/m - a{ch}b.stl");
        // the regex lets a space, a dot and a hyphen through besides `\w`
        if kept != (in_runs(&w.word, c) || matches!(ch, ' ' | '.' | '-')) {
            wrong.push(c);
        }
    }
    assert!(
        wrong.is_empty(),
        "{} characters are kept or replaced against Python, the first: {:?}",
        wrong.len(),
        wrong
            .iter()
            .take(8)
            .map(|c| format!("U+{c:04X}"))
            .collect::<Vec<_>>()
    );
}

/// The 3MF package is a zip of three entries, deflated, in this order,
/// holding the model the entries give; and 3MF with a thousand objects.
#[test]
fn a_3mf_package_holds_its_three_entries_deflated_in_order() {
    let tetra = |k: f64| ExportMesh {
        points: vec![
            [k, 0.0, 0.0],
            [k + 1.0, 0.0, 0.0],
            [k, 1.0, 0.0],
            [k, 0.0, 1.0],
        ],
        triangles: vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]],
    };
    let meshes: Vec<ExportMesh> = (0..1000).map(|k| tetra(3.0 * k as f64)).collect();
    let names: Vec<String> = (0..1000).map(|k| format!("Body{}", k + 1)).collect();
    let objects: Vec<ThreeMfObject> = meshes
        .iter()
        .zip(&names)
        .enumerate()
        .map(|(k, (mesh, name))| ThreeMfObject {
            name,
            mesh,
            rgb: (k % 3 != 1).then_some([k as u8, 255 - k as u8, 7]),
            material: if k % 2 == 0 { "Steel" } else { "Oak & <Ash>" },
        })
        .collect();
    let bytes = three_mf_bytes(&objects, "A thousand").unwrap();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let entries = three_mf_entries(&objects, "A thousand");
    assert_eq!(z.len(), 3);
    for (i, (name, data)) in entries.iter().enumerate() {
        let mut f = z.by_index(i).unwrap();
        assert_eq!(f.name().expect("a name"), *name);
        assert_eq!(f.compression(), zip::CompressionMethod::Deflated, "{name}");
        let mut got = vec![];
        f.read_to_end(&mut got).unwrap();
        assert_eq!(&got, data, "{name}");
    }
    let model = three_mf_model(&objects, "A thousand");
    assert_eq!(model.matches("<object ").count(), 1000);
    assert_eq!(model.matches("<item objectid=").count(), 1000);
    // two materials, the first colour each is given: one entry each
    assert_eq!(model.matches("<base name=").count(), 2);
}

/// XML 1.0's characters: tab, line feed, carriage return and anything from
/// the space up that is not a surrogate or U+FFFE and U+FFFF.
fn xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}')
}

/// A body named by a user may hold any character, and a part's name too; the
/// 3MF has to stay XML a slicer can open, so every character in the model
/// is one XML 1.0 allows and every `&` begins an entity (the characters XML has no place for are left out).
#[test]
fn a_3mf_is_xml_whatever_the_names_are() {
    let mut bad = vec![];
    for x in &python().exports {
        let meshes: Vec<ExportMesh> = x.objects.iter().map(mesh_of).collect();
        let objects: Vec<ThreeMfObject> = x
            .objects
            .iter()
            .zip(&meshes)
            .map(|(o, mesh)| ThreeMfObject {
                name: &o.name,
                mesh,
                rgb: o.rgb,
                material: &o.material,
            })
            .collect();
        let model = three_mf_model(&objects, &x.title);
        if let Some(c) = model.chars().find(|&c| !xml_char(c)) {
            bad.push(format!("{}: U+{:04X} in the model", x.name, c as u32));
        }
        let mut rest = model.as_str();
        while let Some(at) = rest.find('&') {
            rest = &rest[at + 1..];
            let ok = ["amp;", "lt;", "gt;", "quot;", "apos;", "#"]
                .iter()
                .any(|e| rest.starts_with(e));
            if !ok {
                bad.push(format!("{}: a bare & before {:?}", x.name, trim(rest)));
                break;
            }
        }
    }
    assert!(
        bad.is_empty(),
        "{} models are not XML:\n{}",
        bad.len(),
        bad.join("\n")
    );
}
