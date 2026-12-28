//! Meshes for manufacturing (`part.export`): a part's solid bodies as binary
//! STL or 3MF, written as the app's kernel writes them, to the byte: each
//! body meshed as `Shape.tessellate` meshes it (the faces' points merged,
//! [`export_mesh`]), wound outward, and the files' every number worked out
//! as the kernel's Python works it out.
//!
//! Three things make "the same" exact rather than close: the angle FreeCAD
//! meshes with is one fused multiply-add (`freecad_angular`); Python's
//! `x ** 2` is the platform's `pow`, which is not always `x * x`
//! ([`py_square`]); and a 3MF's numbers are Python's `%.6f`, which Rust's
//! `{:.6}` gives alike (both round the exact binary value, ties to even).
//! A 3MF's zip holds the time it was written, and its deflate stream is
//! the library's own, so two packages are never the same bytes: the same
//! entries, in the same order, with the same contents, are.

use cad_brand::{APP, app};
use cad_occt::{Cancel, MeshParams, OcctError, Shape, mesh_parts, mesh_shape};
use rayon::prelude::*;
use std::io::Write;
use std::path::{Path, PathBuf};

/// A body's mesh for a file: its points, and its triangles wound outward.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExportMesh {
    pub points: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

/// `shape` meshed as the kernel's export meshes a body (`_mesh`:
/// `Shape.tessellate(tolerance)` of `Shape.copy()`, wound outward when its
/// volume comes out negative), its faces on rayon's pool. The copy is
/// FreeCAD's (`BRepBuilderAPI_Copy`, the geometry copied too): a located
/// body's triangles come out of a copy a rounding away from its own, and
/// the file is to be the kernel's.
pub fn export_mesh(
    shape: &Shape,
    tolerance: f64,
    cancel: &Cancel,
) -> Result<ExportMesh, OcctError> {
    if shape.is_null() {
        return Ok(ExportMesh::default());
    }
    let copy = shape.deep_copy()?;
    let merged = mesh_shape(&copy, &MeshParams::freecad(tolerance), cancel)?.merged(0)?;
    Ok(outward(merged))
}

/// Every shape meshed as [`export_mesh`] meshes one, in one pipeline (the
/// copies of a part's bodies), in order.
pub fn export_meshes(
    shapes: &[&Shape],
    tolerance: f64,
    cancel: &Cancel,
) -> Result<Vec<ExportMesh>, OcctError> {
    export_meshes_by(shapes, &MeshParams::freecad(tolerance), cancel)
}

/// [`export_meshes`] with `params`: `MeshParams::as_freecad` for the
/// kernel's files to the bit, the engine's improvements left out.
pub fn export_meshes_by(
    shapes: &[&Shape],
    params: &MeshParams,
    cancel: &Cancel,
) -> Result<Vec<ExportMesh>, OcctError> {
    let copies: Vec<Shape> = shapes
        .par_iter()
        .map(|s| s.deep_copy())
        .collect::<Result<_, _>>()?;
    let present: Vec<&Shape> = copies.iter().filter(|s| !s.is_null()).collect();
    let meshed = if present.is_empty() {
        None
    } else {
        Some(mesh_parts(&present, params, cancel)?)
    };
    let mut part = 0u32;
    let mut out = Vec::with_capacity(copies.len());
    for c in &copies {
        if c.is_null() {
            out.push(ExportMesh::default());
            continue;
        }
        let m = meshed.as_ref().expect("meshed when any is not null");
        out.push(outward(m.merged(part)?));
        part += 1;
    }
    Ok(out)
}

/// export.py's `_mesh`'s winding: turned over where the volume comes out
/// negative.
fn outward(merged: cad_occt::Merged) -> ExportMesh {
    let mut triangles = merged.facets;
    if volume(&merged.points, &triangles) < 0.0 {
        for t in &mut triangles {
            t.swap(1, 2);
        }
    }
    ExportMesh {
        points: merged.points,
        triangles,
    }
}

/// export.py's `_volume`: the signed volume, summed in the triangles'
/// order as Python sums it.
fn volume(points: &[[f64; 3]], triangles: &[[u32; 3]]) -> f64 {
    let mut v = 0.0;
    for t in triangles {
        let [x1, y1, z1] = points[t[0] as usize];
        let [x2, y2, z2] = points[t[1] as usize];
        let [x3, y3, z3] = points[t[2] as usize];
        v += (x1 * (y2 * z3 - y3 * z2) - y1 * (x2 * z3 - x3 * z2) + z1 * (x2 * y3 - x3 * y2)) / 6.0;
    }
    v
}

unsafe extern "C" {
    /// The platform's `pow`, as CPython's float power calls it.
    fn pow(x: f64, y: f64) -> f64;
}

/// Python's `x ** 2` for a float (CPython's `float_pow`): 0 for 0, 1 for
/// ±1, else the platform's `pow(|x|, 2)`, which on macOS is not always
/// `x * x` (a last bit off for about one value in 700). The exponent goes
/// through `black_box`: LLVM would turn `pow(x, 2.0)` into `x * x`.
pub fn py_square(x: f64) -> f64 {
    if x == 0.0 {
        return 0.0;
    }
    let a = x.abs();
    if a == 1.0 {
        return 1.0;
    }
    // SAFETY: libm's pow, a pure function of two doubles
    unsafe { pow(a, std::hint::black_box(2.0)) }
}

/// export.py's `_normal`: the triangle's unit normal, as Python works it.
fn normal(p: [f64; 3], q: [f64; 3], r: [f64; 3]) -> [f64; 3] {
    let (ux, uy, uz) = (q[0] - p[0], q[1] - p[1], q[2] - p[2]);
    let (vx, vy, vz) = (r[0] - p[0], r[1] - p[1], r[2] - p[2]);
    let n = [uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx];
    let mut length = (py_square(n[0]) + py_square(n[1]) + py_square(n[2])).sqrt();
    if length == 0.0 {
        length = 1.0;
    }
    [n[0] / length, n[1] / length, n[2] / length]
}

/// export.py's `write_stl`'s bytes: binary STL of every mesh in one, its
/// header the product's name and the title (`{APP} <title>`, 80 characters
/// at most, each one past ASCII a `?`, then spaces).
pub fn stl_bytes(meshes: &[&ExportMesh], title: &str) -> Vec<u8> {
    let count: usize = meshes.iter().map(|m| m.triangles.len()).sum();
    let mut out = Vec::with_capacity(84 + 50 * count);
    let header: String = format!("{APP} {title}").chars().take(80).collect();
    let mut head: Vec<u8> = header
        .chars()
        .map(|c| if c.is_ascii() { c as u8 } else { b'?' })
        .collect();
    head.resize(80, b' ');
    out.extend_from_slice(&head);
    out.extend_from_slice(&(count as u32).to_le_bytes());
    for m in meshes {
        for t in &m.triangles {
            let (p, q, r) = (
                m.points[t[0] as usize],
                m.points[t[1] as usize],
                m.points[t[2] as usize],
            );
            for x in normal(p, q, r).iter().chain(&p).chain(&q).chain(&r) {
                out.extend_from_slice(&(*x as f32).to_le_bytes());
            }
            out.extend_from_slice(&0u16.to_le_bytes());
        }
    }
    out
}

/// One body in a 3MF: its name, its mesh, its colour (none: uncoloured)
/// and the name of its material or finish.
pub struct ThreeMfObject<'a> {
    pub name: &'a str,
    pub mesh: &'a ExportMesh,
    pub rgb: Option<[u8; 3]>,
    pub material: &'a str,
}

/// Whether XML 1.0 has a place for `c` (its `Char`: tab, line feed,
/// carriage return, and the rest from the space up but the surrogates,
/// which a `char` never is, and U+FFFE and U+FFFF). Not even as a
/// character reference: a model holding one is not XML, and a slicer
/// cannot open it.
fn xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{FFFD}' | '\u{10000}'..)
}

/// Python's `xml.sax.saxutils.escape` of the text with the characters XML
/// 1.0 has no place for left out (a name pasted with a
/// stray control character, which saxutils, and FreeCAD's own 3MF writer,
/// write as they are), as the kernel's `_escape` does.
fn escape(s: &str) -> String {
    let kept: String;
    let s = if s.chars().all(xml_char) {
        s
    } else {
        kept = s.chars().filter(|&c| xml_char(c)).collect();
        &kept
    };
    s.replace('&', "&amp;")
        .replace('>', "&gt;")
        .replace('<', "&lt;")
}

/// Python's `xml.sax.saxutils.quoteattr` of the text XML can hold
/// ([`escape`], the kernel's `_quoteattr`): escaped, line ends and tabs as
/// character references, in double quotes, or single ones where the text
/// has a double quote and no single one.
fn quoteattr(s: &str) -> String {
    let data = escape(s)
        .replace('\n', "&#10;")
        .replace('\r', "&#13;")
        .replace('\t', "&#9;");
    if data.contains('"') {
        if data.contains('\'') {
            format!("\"{}\"", data.replace('"', "&quot;"))
        } else {
            format!("'{data}'")
        }
    } else {
        format!("\"{data}\"")
    }
}

/// export.py's 3MF model (`3D/3dmodel.model`), its lines as the kernel
/// joins them.
pub fn three_mf_model(objects: &[ThreeMfObject], title: &str) -> String {
    use std::fmt::Write as _;
    let points: usize = objects.iter().map(|o| o.mesh.points.len()).sum();
    let triangles: usize = objects.iter().map(|o| o.mesh.triangles.len()).sum();
    let mut out = String::with_capacity(512 + 60 * points + 50 * triangles);
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(
        "<model unit=\"millimeter\" xml:lang=\"en-US\" \
         xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n",
    );
    let _ = writeln!(out, "<metadata name=\"Title\">{}</metadata>", escape(title));
    out.push_str(concat!(
        "<metadata name=\"Application\">",
        app!(),
        "</metadata>\n"
    ));
    out.push_str("<resources>");
    let base_id = objects.len() + 1;
    // a material's index, by name, the first colour given it
    let mut index: Vec<&str> = vec![];
    if objects.iter().any(|o| o.rgb.is_some()) {
        let _ = write!(out, "\n<basematerials id=\"{base_id}\">");
        for o in objects {
            let Some([r, g, b]) = o.rgb else { continue };
            if index.contains(&o.material) {
                continue;
            }
            index.push(o.material);
            let _ = write!(
                out,
                "\n<base name={} displaycolor=\"#{r:02X}{g:02X}{b:02X}FF\"/>",
                quoteattr(o.material)
            );
        }
        out.push_str("\n</basematerials>");
    }
    for (i, o) in objects.iter().enumerate() {
        let props = match o.rgb {
            Some(_) => {
                let k = index.iter().position(|m| *m == o.material).unwrap_or(0);
                format!(" pid=\"{base_id}\" pindex=\"{k}\"")
            }
            None => String::new(),
        };
        let _ = write!(
            out,
            "\n<object id=\"{}\" type=\"model\" name={}{props}><mesh><vertices>",
            i + 1,
            quoteattr(o.name)
        );
        for [x, y, z] in &o.mesh.points {
            let _ = write!(out, "\n<vertex x=\"{x:.6}\" y=\"{y:.6}\" z=\"{z:.6}\"/>");
        }
        out.push_str("\n</vertices><triangles>");
        for [a, b, c] in &o.mesh.triangles {
            let _ = write!(out, "\n<triangle v1=\"{a}\" v2=\"{b}\" v3=\"{c}\"/>");
        }
        out.push_str("\n</triangles></mesh></object>");
    }
    out.push_str("\n</resources><build>");
    for i in 1..=objects.len() {
        let _ = write!(out, "\n<item objectid=\"{i}\"/>");
    }
    out.push_str("\n</build></model>");
    out
}

/// A 3MF's content types.
pub const THREE_MF_TYPES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/>\
</Types>";

/// A 3MF's relationships.
pub const THREE_MF_RELS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" \
Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/>\
</Relationships>";

/// A 3MF package's entries, in the kernel's order: (name, contents).
pub fn three_mf_entries(objects: &[ThreeMfObject], title: &str) -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("[Content_Types].xml", THREE_MF_TYPES.as_bytes().to_vec()),
        ("_rels/.rels", THREE_MF_RELS.as_bytes().to_vec()),
        (
            "3D/3dmodel.model",
            three_mf_model(objects, title).into_bytes(),
        ),
    ]
}

/// A 3MF package's bytes: its entries deflated, as the kernel's
/// `zipfile.ZIP_DEFLATED` writes them.
pub fn three_mf_bytes(objects: &[ThreeMfObject], title: &str) -> std::io::Result<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in three_mf_entries(objects, title) {
        zip.start_file(name, options)
            .map_err(std::io::Error::other)?;
        zip.write_all(&data)?;
    }
    Ok(zip.finish().map_err(std::io::Error::other)?.into_inner())
}

/// export.py's `_file_per_body`: `<stem> - <label><ext>`, the label's
/// characters other than letters, digits, `_`, space, `.` and `-` made
/// `_` (letters and digits as Python's `\w` has them,
/// the file a body has always been written to), the
/// ends' spaces cut, `Body` for nothing, numbered on (` 2`, ` 3`...) where
/// the name is taken.
///
/// Taken as the disk compares names: the Mac's and Windows' disks fold
/// case, so `Brkt` and `brkt` are one file there, and the second is
/// numbered on ([`fold`]). `taken` holds the names
/// given so far so folded, one for each; it is scanned once a name, so
/// a thousand bodies of one label cost a million comparisons, never the
/// billion that trying each number against all of it would.
pub fn file_per_body(path: &Path, label: &str, taken: &mut Vec<PathBuf>) -> PathBuf {
    let (stem, ext) = split_ext(path);
    let clean: String = label
        .chars()
        .map(|c| {
            if python_word(c) || matches!(c, ' ' | '.' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    // after the cleaning only the space is white (Python's `strip`)
    let clean = clean.trim_matches(' ');
    let clean = if clean.is_empty() { "Body" } else { clean };
    let base = format!("{stem} - {clean}");
    // the names as the disk sees them: folded a character at a time, so a
    // number and the extension after the base fold as they stand
    let (key_base, key_ext) = (fold(&base), fold(&ext));
    let alone = format!("{key_base}{key_ext}");
    // which of the base's own name and its numbered ones are taken: the
    // first number free is at most one past the names there are
    let mut base_taken = false;
    let mut numbers = vec![false; taken.len() + 3];
    for t in taken.iter() {
        let Some(t) = t.to_str() else { continue };
        if t == alone {
            base_taken = true;
            continue;
        }
        let Some(n) = t
            .strip_prefix(key_base.as_str())
            .and_then(|r| r.strip_suffix(key_ext.as_str()))
            .and_then(|r| r.strip_prefix(' '))
        else {
            continue;
        };
        // the number as `{n}` writes it: digits, the first not 0
        if !n.is_empty()
            && !n.starts_with('0')
            && n.bytes().all(|b| b.is_ascii_digit())
            && let Ok(k) = n.parse::<usize>()
            && k < numbers.len()
        {
            numbers[k] = true;
        }
    }
    let (out, key) = if !base_taken {
        (format!("{base}{ext}"), alone)
    } else {
        let n = (2..numbers.len())
            .find(|&k| !numbers[k])
            .expect("one number in the last taken.len() + 1 is free");
        (
            format!("{base} {n}{ext}"),
            format!("{key_base} {n}{key_ext}"),
        )
    };
    taken.push(PathBuf::from(key));
    PathBuf::from(out)
}

/// Whether Python's `\w` takes `c` (letters, digits and `_` as Python
/// 3.13 has them, Unicode 15.1: [`crate::python_word::WORD`]).
fn python_word(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric() || c == '_';
    }
    let c = c as u32;
    let runs = crate::python_word::WORD;
    let k = runs.partition_point(|r| r.1 < c);
    runs.get(k).is_some_and(|r| r.0 <= c)
}

/// A name as a disk that folds case compares it, a character at a time:
/// lowered, raised and lowered again, so every case of a letter is one
/// (`Brkt`, `brkt`, `BRKT`; `ß`, `ẞ` and `ss`; `ς` and `σ`; `ı` and `i`).
/// At least as coarse as the folding of the Mac's APFS and of NTFS: a name
/// numbered on that a disk would not have folded costs a number, one it
/// would have folded an overwritten file. The kernel's `_fold` is the same.
fn fold(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_ascii() {
            out.push(c.to_ascii_lowercase());
            continue;
        }
        for l in c.to_lowercase() {
            for u in l.to_uppercase() {
                out.extend(u.to_lowercase());
            }
        }
    }
    out
}

/// Python's `os.path.splitext`, as text: the extension from the last dot
/// of the file's name, unless the name only starts with dots.
fn split_ext(path: &Path) -> (String, String) {
    let s = path.to_string_lossy().into_owned();
    let name_at = s.rfind('/').map_or(0, |k| k + 1);
    let name = &s[name_at..];
    let lead = name.len() - name.trim_start_matches('.').len();
    match name[lead..].rfind('.') {
        Some(k) => {
            let at = name_at + lead + k;
            (s[..at].to_owned(), s[at..].to_owned())
        }
        None => (s, String::new()),
    }
}
