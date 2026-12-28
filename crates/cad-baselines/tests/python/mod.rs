//! What Python gives for the numbers, names and escapes an exported file is
//! written with (`cases/python.json`), which the engine's writers follow to the
//! bit.
#![allow(dead_code)]

use serde::Deserialize;

#[derive(Deserialize)]
pub struct Tables {
    pub python: Python,
    /// `[float.hex(), '%.6f' % x]` of awkward numbers.
    pub formats: Vec<(String, String)>,
}

/// The tables, read once.
pub fn tables() -> &'static Tables {
    static TABLES: std::sync::LazyLock<Tables> =
        std::sync::LazyLock::new(|| cad_baselines::cases("python"));
    &TABLES
}

pub fn python() -> &'static Python {
    &tables().python
}

/// Python's `float.hex()` back to the float (`inf`, `-inf` and `nan` too).
pub fn parse_hex_float(s: &str) -> f64 {
    match s {
        "inf" => return f64::INFINITY,
        "-inf" => return f64::NEG_INFINITY,
        "nan" | "-nan" => return f64::NAN,
        _ => {}
    }
    let (neg, s) = s.strip_prefix('-').map_or((false, s), |r| (true, r));
    let s = s
        .strip_prefix("0x")
        .unwrap_or_else(|| panic!("a hex float: {s}"));
    let (mantissa, exp) = s.split_once('p').expect("p");
    let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let mut m = u64::from_str_radix(int, 16).expect("hex digits") as f64;
    let mut scale = 1.0 / 16.0;
    for c in frac.chars() {
        m += c.to_digit(16).expect("hex digit") as f64 * scale;
        scale /= 16.0;
    }
    let e: i32 = exp.parse().expect("an exponent");
    // two steps: 2^-1074 is below what `powi` takes in one
    let v = m * 2f64.powi(e / 2) * 2f64.powi(e - e / 2);
    if neg { -v } else { v }
}

/// Arithmetic, formatting, file names and the files of awkward names.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Python {
    pub squares: Squares,
    pub formats: Formats,
    pub file_names: Vec<FileNames>,
    pub word_runs: WordRuns,
    pub exports: Vec<PyExport>,
    /// `[text, escape(text), quoteattr(text)]`: what the 3MF writer's escapes
    /// make of each awkward name.
    #[serde(default)]
    pub escapes: Vec<(String, String, String)>,
}

/// `x ** 2` over the floats `seed` makes (`SplitMix`): those where it is not
/// `x * x`, `[index, python's hex, x * x's hex]`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Squares {
    pub seed: u64,
    pub count: usize,
    pub e_lo: i32,
    pub e_hi: i32,
    pub diffs: Vec<(usize, String, String)>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FormatSample {
    pub seed: u64,
    pub count: usize,
    pub block: usize,
    pub e_lo: i32,
    pub e_hi: i32,
    /// The digests of each block's `%.6f` strings, joined by newlines.
    pub blocks: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Formats {
    /// `[float.hex(), '%.6f' % x]`.
    pub specials: Vec<(String, String)>,
    pub sample: FormatSample,
}

/// `_file_per_body` for one path and the labels of bodies in turn.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FileNames {
    pub path: String,
    pub labels: Vec<String>,
    pub outs: Vec<String>,
}

/// Runs of code points (inclusive) Python's `\w` matches and its Unicode
/// data assigns.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct WordRuns {
    pub unicode: String,
    pub python: String,
    pub word: Vec<(u32, u32)>,
    pub assigned: Vec<(u32, u32)>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PyObject {
    pub name: String,
    pub rgb: Option<[u8; 3]>,
    pub material: String,
    pub points: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

/// The kernel's STL and 3MF of small meshes under awkward names.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PyExport {
    pub name: String,
    pub title: String,
    pub triangles: usize,
    pub stl_sha: String,
    pub stl_bytes: usize,
    pub three_mf: Vec<(String, String, u64, u32)>,
    pub objects: Vec<PyObject>,
}
