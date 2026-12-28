//! Meshes: each shape of `cases/mesh.json` meshed as the engine meshes a body
//! for drawing and for a file, at every deflection the case names, and written
//! as an STL and a 3MF. A mesh is kept as how many triangles each face has and
//! digests (SHA-256's first 128 bits) of the places, normals and lines as the
//! view takes them: a triangle moved by a bit is a difference.
//!
//! The digests are compared on Apple silicon, where they are kept: another
//! processor's sines end in other bits. Everywhere, the triangles are counted
//! and [`crate::mesh_checks`] holds each mesh to its shape.

use crate::{Baseline, Time, cases as read_cases, timed};
use cad_features::drawing_params;
use cad_features::export::{
    ExportMesh, ThreeMfObject, export_meshes_by, stl_bytes, three_mf_entries,
};
use cad_occt::{Cancel, MeshParams, Shape, Tessellation};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::LazyLock;

/// A shape to mesh.
#[derive(Clone, Debug, Deserialize)]
pub struct MeshCase {
    pub name: String,
    /// What is awkward about it.
    pub what: String,
    /// Its merged mesh closes.
    pub solid: bool,
    pub faces: usize,
    /// The family of difficult cases it is in: `surf`, `deg`, `place`, `topo`,
    /// `tol`.
    #[serde(default)]
    pub family: Option<String>,
    pub deflections: Vec<f64>,
    /// Where its faces' points are merged too.
    pub merged: Vec<f64>,
    /// Where it is written to files: the deflection, the title.
    pub exports: Vec<(f64, String)>,
    /// Its mesh at this deflection is timed.
    #[serde(default)]
    pub timed: Option<f64>,
    /// It takes seconds: checked against its shape only in the long runs.
    #[serde(default)]
    pub long: bool,
    /// Its binary BRep, hex.
    pub brep: String,
}

impl MeshCase {
    pub fn shape(&self) -> Shape {
        Shape::from_freecad_binary(&unhex(&self.brep)).expect("its BRep reads")
    }
}

#[derive(Deserialize)]
struct Cases {
    cases: Vec<MeshCase>,
}

/// Every case, read once.
pub fn cases() -> &'static [MeshCase] {
    static CASES: LazyLock<Vec<MeshCase>> = LazyLock::new(|| read_cases::<Cases>("mesh").cases);
    &CASES
}

/// One face as packed for drawing: its triangles, and the digests of its
/// places' and its normals' float32 bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FaceDigest(pub usize, pub String, pub String);

/// A shape drawn at a deflection.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Drawn {
    pub deflection: f64,
    /// Each face's triangles.
    pub triangles: Vec<usize>,
    #[serde(rename = "box")]
    pub bbox: Option<[[f64; 3]; 2]>,
    /// How many edges, and points on them.
    pub lines: (usize, usize),
    /// Of the triangles' places, their normals, and the edges' and vertices'
    /// points.
    pub places_sha: String,
    pub normals_sha: String,
    pub lines_sha: String,
}

/// A shape's faces' points merged, as a file has them: the points' doubles,
/// the triangles' indices.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MergedDigest {
    pub deflection: f64,
    pub points: usize,
    pub facets: usize,
    pub points_sha: String,
    pub facets_sha: String,
}

/// What is written of a shape: the STL, and the 3MF's entries by name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Written {
    pub deflection: f64,
    pub triangles: usize,
    pub stl_bytes: usize,
    pub stl_sha: String,
    pub three_mf: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub bytes: usize,
    pub entry_sha: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MeshRec {
    pub name: String,
    pub drawn: Vec<Drawn>,
    pub merged: Vec<MergedDigest>,
    pub written: Vec<Written>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Meshes {
    pub cases: Vec<MeshRec>,
}

impl Baseline for Meshes {
    const NAME: &'static str = "mesh";

    fn now() -> Meshes {
        let rec = |c: &MeshCase| {
            let shape = c.shape();
            MeshRec {
                name: c.name.clone(),
                drawn: c.deflections.iter().map(|&d| drawn(&shape, d)).collect(),
                merged: (c.merged.iter())
                    .map(|&d| merged_digest(&shape, d))
                    .collect(),
                written: (c.exports.iter())
                    .map(|(d, title)| written(&shape, *d, title))
                    .collect(),
            }
        };
        Meshes {
            cases: cases().par_iter().map(rec).collect(),
        }
    }

    fn differences(&self, now: &Meshes) -> Vec<crate::Difference> {
        let mut out = vec![];
        let value = |m: &Meshes| serde_json::to_value(m).expect("answers are JSON");
        crate::compare(Self::NAME, &value(self), &value(now), 1e-7, &mut out);
        if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            out.retain(|d| !d.case.ends_with("_sha"));
        }
        out
    }
}

/// SHA-256's first 128 bits, hex.
pub fn digest(bytes: &[u8]) -> String {
    let d = Sha256::digest(bytes);
    d.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// The name a digest is taken with where a file says what wrote it: the app's
/// own is no part of the geometry, and may change ([`cad_brand::APP`]).
pub const KEPT_APP: &str = "Palladio";

/// `stl`, an STL the engine wrote of `title`, with [`KEPT_APP`] in its
/// header: `<app> <title>` by `stl_bytes`' rule (80 characters at most,
/// each one past ASCII a `?`, then spaces). Only a header that is the
/// engine's by the same rule is replaced, so a header written wrong still
/// fails the digest.
pub fn stl_as_kept(mut stl: Vec<u8>, title: &str) -> Vec<u8> {
    let header = |app: &str| {
        let mut head: Vec<u8> = format!("{app} {title}")
            .chars()
            .take(80)
            .map(|c| if c.is_ascii() { c as u8 } else { b'?' })
            .collect();
        head.resize(80, b' ');
        head
    };
    if stl.len() >= 80 && stl[..80] == header(cad_brand::APP)[..] {
        stl[..80].copy_from_slice(&header(KEPT_APP));
    }
    stl
}

/// A 3MF entry the engine wrote, with [`KEPT_APP`] as its `Application`.
pub fn three_mf_as_kept(entry: Vec<u8>) -> Vec<u8> {
    let tag = |app: &str| format!("<metadata name=\"Application\">{app}</metadata>");
    match String::from_utf8(entry) {
        Ok(text) => text
            .replacen(&tag(cad_brand::APP), &tag(KEPT_APP), 1)
            .into_bytes(),
        Err(e) => e.into_bytes(),
    }
}

fn f32_bytes(v: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 * v.len());
    for x in v {
        out.extend_from_slice(&x.to_le_bytes());
    }
    out
}

/// A mesh's faces digested: `face_corners` corners to a face,
/// then the places' and normals' float32 bytes.
pub fn face_digests_of(
    face_corners: &[u32],
    positions: &[f32],
    normals: &[f32],
) -> Vec<FaceDigest> {
    let mut at = 0usize;
    face_corners
        .iter()
        .map(|&c| {
            let (from, to) = (3 * at, 3 * (at + c as usize));
            at += c as usize;
            FaceDigest(
                c as usize / 3,
                digest(&f32_bytes(&positions[from..to])),
                digest(&f32_bytes(&normals[from..to])),
            )
        })
        .collect()
}

/// The engine's drawing of `shape`.
fn drawn(shape: &Shape, deflection: f64) -> Drawn {
    let t: Tessellation =
        cad_occt::tessellate_bodies(&[shape], &drawing_params(deflection), &Cancel::new())
            .pop()
            .expect("one shape, one mesh")
            .expect("it is meshed");
    let mut lines = f32_bytes(&t.edge_positions);
    for c in &t.edge_points {
        lines.extend_from_slice(&c.to_le_bytes());
    }
    lines.extend(f32_bytes(&t.vertex_positions));
    Drawn {
        deflection,
        triangles: t.face_corners.iter().map(|&c| c as usize / 3).collect(),
        bbox: t.bbox,
        lines: (
            t.edge_points.len(),
            t.edge_points.iter().map(|&c| c as usize).sum(),
        ),
        places_sha: digest(&f32_bytes(&t.positions)),
        normals_sha: digest(&f32_bytes(&t.normals)),
        lines_sha: digest(&lines),
    }
}

/// A merged mesh's points' doubles and triangles' indices, digested.
fn merged_digest_of(deflection: f64, m: &cad_occt::Merged) -> MergedDigest {
    let mut pb = Vec::with_capacity(24 * m.points.len());
    for p in &m.points {
        for x in p {
            pb.extend_from_slice(&x.to_le_bytes());
        }
    }
    let mut fb = Vec::with_capacity(12 * m.facets.len());
    for f in &m.facets {
        for k in f {
            fb.extend_from_slice(&k.to_le_bytes());
        }
    }
    MergedDigest {
        deflection,
        points: m.points.len(),
        facets: m.facets.len(),
        points_sha: digest(&pb),
        facets_sha: digest(&fb),
    }
}

/// The merged mesh of a copy of `shape`, as a file is written from, digested.
pub fn merged_digest(shape: &Shape, deflection: f64) -> MergedDigest {
    let copy = shape.deep_copy().expect("copied");
    let m = cad_occt::mesh_shape(&copy, &MeshParams::freecad(deflection), &Cancel::new())
        .expect("it is meshed");
    merged_digest_of(deflection, &m.merged(0).expect("it is merged"))
}

/// What is written of `shape` in steel, red.
fn written(shape: &Shape, deflection: f64, title: &str) -> Written {
    let params = MeshParams::freecad(deflection);
    let meshes: Vec<ExportMesh> =
        export_meshes_by(&[shape], &params, &Cancel::new()).expect("it is meshed");
    let stl = stl_as_kept(stl_bytes(&[&meshes[0]], title), title);
    let object = ThreeMfObject {
        name: "Body",
        mesh: &meshes[0],
        rgb: Some([200, 30, 40]),
        material: "Steel",
    };
    Written {
        deflection,
        triangles: meshes[0].triangles.len(),
        stl_bytes: stl.len(),
        stl_sha: digest(&stl),
        three_mf: (three_mf_entries(&[object], title).into_iter())
            .map(|(name, data)| {
                let data = three_mf_as_kept(data);
                Entry {
                    name: name.to_owned(),
                    bytes: data.len(),
                    entry_sha: digest(&data),
                }
            })
            .collect(),
    }
}

/// The meshes a case says are timed, as the app draws them.
pub fn speeds() -> Vec<(String, Time)> {
    let time = |c: &MeshCase| {
        let (shape, d) = (c.shape(), c.timed?);
        let time = timed(
            || {},
            || {
                let params = drawing_params(d);
                std::hint::black_box(cad_occt::tessellate_bodies(
                    &[&shape],
                    &params,
                    &Cancel::new(),
                ));
            },
        );
        Some((format!("mesh/{}", c.name), time))
    };
    cases().iter().filter_map(time).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|k| u8::from_str_radix(&s[2 * k..2 * k + 2], 16).expect("hex"))
        .collect()
}
