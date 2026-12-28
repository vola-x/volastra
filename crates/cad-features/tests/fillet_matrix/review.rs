//! The fillet matrix's review page:
//! each case's part before, the edges picked, what the fillet built and, where
//! it refused, what OCCT built and why it was refused, to turn in 3D in a
//! browser (`make fillet-review`, `target/fillet-review/index.html`).
//!
//! Each case's process writes its own file (`cases/<slug>.js`, a call of
//! `REVIEW_CASE` with the case's meshes) and the run writes the list
//! (`index.js`) and the page (`review.html` beside this file), so the page
//! opens straight from the disk: scripts load from a file where a fetch may
//! not. The meshes are the view's (`drawing_params`), each face's corners
//! welded within the face, so shading and open edges are what the view has.

use cad_occt::Tessellation;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// The page itself.
const PAGE: &str = include_str!("review.html");

/// Where the review goes, when `FILLET_REVIEW` asks for one: `1` (or empty)
/// for `target/fillet-review`, else the folder it names.
pub fn dir(target: &Path) -> Option<PathBuf> {
    let v = std::env::var("FILLET_REVIEW").ok()?;
    Some(if v.is_empty() || v == "1" {
        target.join("fillet-review")
    } else {
        PathBuf::from(v)
    })
}

/// A case's name as a file name: what is not a letter or digit a dash.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if c == '.' {
            out.push('_');
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_owned()
}

fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16
            | (c.get(1).copied().unwrap_or(0) as u32) << 8
            | c.get(2).copied().unwrap_or(0) as u32;
        out.push(A[(n >> 18) as usize & 63] as char);
        out.push(A[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            A[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            A[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

fn f32s(v: &[f32]) -> String {
    base64(&v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())
}

fn u32s(v: &[u32]) -> String {
    base64(&v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())
}

/// A mesh for the page: its corners welded within each face (where position
/// and normal are the same to the bit), the triangles of the faces in `own`
/// (1-based, the fillet's) apart from the rest, and every edge's polyline.
pub fn mesh(t: &Tessellation, own: &BTreeSet<u32>) -> Value {
    let (mut p, mut n) = (Vec::<f32>::new(), Vec::<f32>::new());
    let (mut mine, mut rest) = (Vec::<u32>::new(), Vec::<u32>::new());
    let mut at = 0usize;
    for (f, &corners) in t.face_corners.iter().enumerate() {
        let mut seen: HashMap<[u32; 6], u32> = HashMap::new();
        let into = if own.contains(&(f as u32 + 1)) {
            &mut mine
        } else {
            &mut rest
        };
        for c in at..at + corners as usize {
            let pos = [
                t.positions[3 * c],
                t.positions[3 * c + 1],
                t.positions[3 * c + 2],
            ];
            let nor = match t.normals.get(3 * c..3 * c + 3) {
                Some(x) => [x[0], x[1], x[2]],
                None => [0.0; 3],
            };
            let key = [
                pos[0].to_bits(),
                pos[1].to_bits(),
                pos[2].to_bits(),
                nor[0].to_bits(),
                nor[1].to_bits(),
                nor[2].to_bits(),
            ];
            let i = *seen.entry(key).or_insert_with(|| {
                p.extend_from_slice(&pos);
                n.extend_from_slice(&nor);
                (p.len() / 3 - 1) as u32
            });
            into.push(i);
        }
        at += corners as usize;
    }
    json!({
        "p": f32s(&p),
        "n": f32s(&n),
        "own": u32s(&mine),
        "rest": u32s(&rest),
        "edges": lines(t, None),
        "triangles": (mine.len() + rest.len()) / 3,
    })
}

/// The polylines of the edges `only` names (1-based, in the shape's map
/// order), or of every edge: their points and each one's count.
pub fn lines(t: &Tessellation, only: Option<&[u32]>) -> Value {
    let (mut p, mut c) = (Vec::<f32>::new(), Vec::<u32>::new());
    let mut at = 0usize;
    for (e, &count) in t.edge_points.iter().enumerate() {
        let take = only.is_none_or(|o| o.contains(&(e as u32 + 1)));
        if take && count >= 2 {
            p.extend_from_slice(&t.edge_positions[3 * at..3 * (at + count as usize)]);
            c.push(count);
        }
        at += count as usize;
    }
    json!({"p": f32s(&p), "c": u32s(&c)})
}

/// The pieces of the mesh's triangles' sides that no other triangle shares the
/// other way round (corners welded by their bits, as the matrix counts them):
/// where the drawing is open.
pub fn open_edges(t: &Tessellation) -> Value {
    let key = |i: usize| {
        [
            t.positions[3 * i].to_bits(),
            t.positions[3 * i + 1].to_bits(),
            t.positions[3 * i + 2].to_bits(),
        ]
    };
    let mut sides: HashMap<([u32; 3], [u32; 3]), (u32, i32, usize, usize)> = HashMap::new();
    for k in 0..t.positions.len() / 9 {
        for (x, y) in [
            (3 * k, 3 * k + 1),
            (3 * k + 1, 3 * k + 2),
            (3 * k + 2, 3 * k),
        ] {
            let (kx, ky) = (key(x), key(y));
            if kx == ky {
                continue;
            }
            let e = sides
                .entry(if kx < ky { (kx, ky) } else { (ky, kx) })
                .or_insert((0, 0, x, y));
            e.0 += 1;
            e.1 += if kx < ky { 1 } else { -1 };
        }
    }
    let mut p = Vec::<f32>::new();
    for (n, way, x, y) in sides.values() {
        if *n != 2 || *way != 0 {
            p.extend_from_slice(&t.positions[3 * x..3 * x + 3]);
            p.extend_from_slice(&t.positions[3 * y..3 * y + 3]);
        }
    }
    json!({"p": f32s(&p), "count": p.len() / 6})
}

/// Writes one case's file.
pub fn write_case(dir: &Path, name: &str, data: &Value) {
    let cases = dir.join("cases");
    let _ = std::fs::create_dir_all(&cases);
    let _ = std::fs::write(
        cases.join(format!("{}.js", slug(name))),
        format!("REVIEW_CASE({data});\n"),
    );
}

/// Writes the list of cases and the page.
pub fn write_index(dir: &Path, summary: &Value) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(
        dir.join("index.js"),
        format!("window.REVIEW_INDEX = {summary};\n"),
    );
    let _ = std::fs::write(dir.join("index.html"), PAGE);
}
