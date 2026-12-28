//! The meshes the engine has sent, kept by key.
//!
//! A part of hundreds of bodies was sent whole after every change: its
//! every body's mesh, tens of megabytes, though one body or none had
//! changed. `shape.tessellate` now takes the keys of the meshes the client
//! has (`have`) and answers with pieces, a body each, bringing the data of
//! the others only. This keeps the pieces and puts a reply back together
//! as the one [`TessellatedShape`] the app has always had, so nothing
//! above the client changes.
//!
//! The pieces kept are bounded by [`BUDGET`]: the least recently used go
//! first. A reply naming a piece no longer here is asked again with none
//! (`KernelClient::shape_tessellate`).

use crate::error::KernelError;
use cad_core::ids::ElementName;
use cad_protocol::attachments::{Attachments, TessellatedShape};
use cad_protocol::methods::shape::{EdgeRange, FaceRange, MeshPiece, TessellateResult};
use cad_words::kernel::meshes as words;
use std::collections::HashMap;
use std::sync::Arc;

/// How many bytes of meshes are kept: a big part's every body several
/// times over (its own, a feature's before and after), well under what
/// the app holds for the view.
pub const BUDGET: usize = 1 << 30;

/// One body's mesh as sent, numbered on its own (`Face1` its first).
#[derive(Debug)]
struct Piece {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    /// Its triangles' corners in turn, face after face: what `faces` say
    /// their `start` and `count` in.
    indices: Vec<u32>,
    edge_positions: Vec<[f32; 3]>,
    vertex_positions: Vec<[f32; 3]>,
    faces: Vec<FaceRange>,
    edges: Vec<EdgeRange>,
}

impl Piece {
    fn bytes(&self) -> usize {
        12 * (self.positions.len()
            + self.normals.len()
            + self.edge_positions.len()
            + self.vertex_positions.len())
            + 4 * self.indices.len()
            + 64 * (self.faces.len() + self.edges.len())
    }
}

/// The pieces kept, by key, each with when it was last used.
#[derive(Debug, Default)]
pub struct MeshCache {
    pieces: HashMap<String, (Arc<Piece>, u64)>,
    bytes: usize,
    clock: u64,
}

/// A reply put back together needs a piece that is not kept (evicted
/// since the request listed it): ask again with none.
#[derive(Debug, PartialEq, Eq)]
pub struct Missing(pub String);

impl MeshCache {
    /// The keys to send as `have`.
    pub fn keys(&self) -> Vec<String> {
        self.pieces.keys().cloned().collect()
    }

    pub fn len(&self) -> usize {
        self.pieces.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    fn put(&mut self, key: String, piece: Arc<Piece>) {
        self.clock += 1;
        self.bytes += piece.bytes();
        if let Some((old, _)) = self.pieces.insert(key, (piece, self.clock)) {
            self.bytes -= old.bytes();
        }
    }

    fn get(&mut self, key: &str) -> Option<Arc<Piece>> {
        self.clock += 1;
        let clock = self.clock;
        self.pieces.get_mut(key).map(|(piece, used)| {
            *used = clock;
            Arc::clone(piece)
        })
    }

    /// Drops the least recently used pieces until the rest fit `budget`.
    fn trim(&mut self, budget: usize) {
        if self.bytes <= budget {
            return;
        }
        let mut by_use: Vec<(u64, String)> = self
            .pieces
            .iter()
            .map(|(k, (_, used))| (*used, k.clone()))
            .collect();
        by_use.sort_unstable();
        for (_, key) in by_use {
            if self.bytes <= budget {
                break;
            }
            if let Some((piece, _)) = self.pieces.remove(&key) {
                self.bytes -= piece.bytes();
            }
        }
    }

    /// A reply sent as pieces (`result.pieces` not empty), as one shape:
    /// the sent pieces kept, the others taken from here, numbered on as a
    /// compound of them numbers its elements. `Ok(Err(Missing))` when a
    /// piece it names is not here.
    pub fn assemble(
        &mut self,
        result: TessellateResult,
        buffers: &[Vec<u8>],
    ) -> Result<Result<TessellatedShape, Missing>, KernelError> {
        self.assemble_within(result, buffers, BUDGET)
    }

    fn assemble_within(
        &mut self,
        mut result: TessellateResult,
        buffers: &[Vec<u8>],
        budget: usize,
    ) -> Result<Result<TessellatedShape, Missing>, KernelError> {
        let att = Attachments::new(&result.attachments, buffers);
        let sent = Sent {
            positions: att.vec3s("positions")?,
            normals: att.vec3s("normals")?,
            indices: att.u32s("indices")?,
            edge_positions: att.vec3s("edge_positions")?,
            vertex_positions: att.vec3s("vertex_positions")?,
        };
        let mut at = [0usize; 4];
        let mut pieces = Vec::with_capacity(result.pieces.len());
        for p in &mut result.pieces {
            let piece = match (p.faces.take(), p.edges.take()) {
                (Some(faces), Some(edges)) => {
                    let piece = Arc::new(sent.take(&mut at, faces, edges, p)?);
                    self.put(p.key.clone(), Arc::clone(&piece));
                    piece
                }
                _ => match self.get(&p.key) {
                    Some(piece) => piece,
                    None => return Ok(Err(Missing(p.key.clone()))),
                },
            };
            pieces.push(piece);
        }
        if at
            != [
                sent.positions.len(),
                sent.indices.len(),
                sent.edge_positions.len(),
                sent.vertex_positions.len(),
            ]
        {
            return Err(KernelError::Pieces(
                words::THE_PIECES_COUNTS_DO_NOT_ACCOUNT.text().into(),
            ));
        }
        let shape = join(&pieces, result);
        self.trim(budget);
        Ok(Ok(shape))
    }
}

/// The arrays a reply brought: the sent pieces' one after another.
struct Sent {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    indices: Vec<u32>,
    edge_positions: Vec<[f32; 3]>,
    vertex_positions: Vec<[f32; 3]>,
}

impl Sent {
    /// The next sent piece's share of the arrays, from `at` (points,
    /// triangles' corners, edge points, vertices taken so far), which moves
    /// on past it.
    fn take(
        &self,
        at: &mut [usize; 4],
        faces: Vec<FaceRange>,
        edges: Vec<EdgeRange>,
        p: &MeshPiece,
    ) -> Result<Piece, KernelError> {
        let corners: usize = faces.iter().map(|f| f.count as usize).sum();
        let points: usize = edges.iter().map(|e| e.count as usize).sum();
        let vertices = p.counts[2] as usize;
        let shared = p.points as usize;
        let short = at[0] + shared > self.positions.len()
            || at[0] + shared > self.normals.len()
            || at[1] + corners > self.indices.len()
            || at[2] + points > self.edge_positions.len()
            || at[3] + vertices > self.vertex_positions.len();
        // (each index among its own points, or one would be another's)
        let astray = |indices: &[u32]| indices.iter().any(|&i| i >= p.points);
        if short || astray(&self.indices[at[1]..at[1] + corners]) {
            return Err(KernelError::Pieces(
                words::piece_key_runs_past_the_arrays(&p.key).to_string(),
            ));
        }
        let piece = Piece {
            positions: self.positions[at[0]..at[0] + shared].to_vec(),
            normals: self.normals[at[0]..at[0] + shared].to_vec(),
            indices: self.indices[at[1]..at[1] + corners].to_vec(),
            edge_positions: self.edge_positions[at[2]..at[2] + points].to_vec(),
            vertex_positions: self.vertex_positions[at[3]..at[3] + vertices].to_vec(),
            faces,
            edges,
        };
        at[0] += shared;
        at[1] += corners;
        at[2] += points;
        at[3] += vertices;
        Ok(piece)
    }
}

/// The pieces as one shape: arrays one after another, faces and edges
/// numbered on (the second piece's `Face1` the first's last face plus one)
/// and their starts moved with them, the triangles' indices with the points.
fn join(pieces: &[Arc<Piece>], mut result: TessellateResult) -> TessellatedShape {
    // where each sits, for a sub-assembly's (`MeshPiece::at`)
    let uses = std::mem::take(&mut result.pieces);
    let total = |f: fn(&Piece) -> usize| pieces.iter().map(|p| f(p)).sum::<usize>();
    let mut positions = Vec::with_capacity(total(|p| p.positions.len()));
    let mut normals = Vec::with_capacity(total(|p| p.normals.len()));
    let mut indices = Vec::with_capacity(total(|p| p.indices.len()));
    let mut out = TessellatedShape {
        edge_positions: Vec::with_capacity(total(|p| p.edge_positions.len())),
        vertex_positions: Vec::with_capacity(total(|p| p.vertex_positions.len())),
        ..Default::default()
    };
    let mut faces = Vec::with_capacity(total(|p| p.faces.len()));
    let mut edges = Vec::with_capacity(total(|p| p.edges.len()));
    for (p, used) in pieces.iter().zip(&uses) {
        let (corner, point) = (indices.len() as u32, out.edge_positions.len() as u32);
        let first = positions.len() as u32;
        indices.extend(p.indices.iter().map(|i| i + first));
        for f in &p.faces {
            faces.push(FaceRange {
                element: ElementName(format!("Face{}", faces.len() + 1)),
                start: f.start + corner,
                body: used.body.clone().or_else(|| f.body.clone()),
                ..f.clone()
            });
        }
        for e in &p.edges {
            edges.push(EdgeRange {
                element: ElementName(format!("Edge{}", edges.len() + 1)),
                start: e.start + point,
                ..e.clone()
            });
        }
        let Some(at) = &used.at else {
            positions.extend_from_slice(&p.positions);
            normals.extend_from_slice(&p.normals);
            out.edge_positions.extend_from_slice(&p.edge_positions);
            out.vertex_positions.extend_from_slice(&p.vertex_positions);
            continue;
        };
        let to = |v: &[f32; 3], far: f64| -> [f32; 3] {
            let [x, y, z] = v.map(f64::from);
            std::array::from_fn(|r| {
                (at[4 * r] * x + at[4 * r + 1] * y + at[4 * r + 2] * z + far * at[4 * r + 3]) as f32
            })
        };
        positions.extend(p.positions.iter().map(|v| to(v, 1.0)));
        normals.extend(p.normals.iter().map(|v| to(v, 0.0)));
        out.edge_positions
            .extend(p.edge_positions.iter().map(|v| to(v, 1.0)));
        out.vertex_positions
            .extend(p.vertex_positions.iter().map(|v| to(v, 1.0)));
    }
    // the engine's box is round each piece's box turned, looser than the
    // points are
    if uses.iter().any(|u| u.at.is_some()) {
        let mut b = [[f32::MAX; 3], [f32::MIN; 3]];
        for v in positions.iter().chain(&out.edge_positions) {
            for k in 0..3 {
                b[0][k] = b[0][k].min(v[k]);
                b[1][k] = b[1][k].max(v[k]);
            }
        }
        if b[0][0] <= b[1][0] {
            result.bbox = b.map(|p| p.map(f64::from));
        }
    }
    result.pieces = uses;
    out.indices = indices;
    out.positions = positions.into();
    out.normals = normals.into();
    result.faces = faces;
    result.edges = edges;
    result.vertex_count = out.vertex_positions.len() as u32;
    result.attachments.clear();
    // what the app may go by later: each piece's key and counts
    for p in &mut result.pieces {
        p.bbox = None;
    }
    out.result = result;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_protocol::envelope::{AttachmentMeta, DType};
    use cad_protocol::methods::shape::BodyElements;

    /// A body's mesh as the engine would send it: `n` triangles, one a
    /// face, an edge of two points a face, a vertex a face, all placed
    /// by `x`.
    fn body(key: &str, n: u32, x: f32) -> (MeshPiece, [Vec<[f32; 3]>; 4]) {
        let faces = (0..n)
            .map(|i| FaceRange {
                element: ElementName(format!("Face{}", i + 1)),
                start: 3 * i,
                count: 3,
                made_by: Some(format!("F{key}").as_str().into()),
                opens: None,
                body: Some(key.into()),
                kind: None,
            })
            .collect();
        let edges = (0..n)
            .map(|i| EdgeRange {
                element: ElementName(format!("Edge{}", i + 1)),
                start: 2 * i,
                count: 2,
                made_by: None,
                kind: None,
            })
            .collect();
        let p = |k: u32| [x, k as f32, 0.0];
        (
            MeshPiece {
                key: key.into(),
                counts: [n, n, n],
                points: 3 * n,
                faces: Some(faces),
                edges: Some(edges),
                bbox: None,
                at: None,
                body: None,
            },
            [
                (0..3 * n).map(p).collect(),
                vec![[0.0, 0.0, 1.0]; 3 * n as usize],
                (0..2 * n).map(p).collect(),
                (0..n).map(p).collect(),
            ],
        )
    }

    /// A reply of these bodies, the ones in `have` as keys alone.
    fn reply(
        bodies: &[(MeshPiece, [Vec<[f32; 3]>; 4])],
        have: &[&str],
    ) -> (TessellateResult, Vec<Vec<u8>>) {
        let mut arrays: [Vec<[f32; 3]>; 4] = Default::default();
        let mut indices: Vec<u32> = vec![];
        let mut pieces = vec![];
        for (piece, data) in bodies {
            let mut piece = piece.clone();
            if have.contains(&piece.key.as_str()) {
                piece.faces = None;
                piece.edges = None;
            } else {
                for (all, mine) in arrays.iter_mut().zip(data) {
                    all.extend_from_slice(mine);
                }
                indices.extend(0..data[0].len() as u32);
            }
            pieces.push(piece);
        }
        let names = ["positions", "normals", "edge_positions", "vertex_positions"];
        let mut buffers: Vec<Vec<u8>> = arrays
            .iter()
            .map(|a| bytemuck::cast_slice::<[f32; 3], u8>(a).to_vec())
            .collect();
        let mut attachments: Vec<AttachmentMeta> = names
            .iter()
            .zip(&buffers)
            .map(|(name, b)| AttachmentMeta {
                name: (*name).into(),
                dtype: DType::F32,
                shape: vec![b.len() as u64 / 12, 3],
                len: b.len() as u64,
            })
            .collect();
        attachments.push(AttachmentMeta {
            name: "indices".into(),
            dtype: DType::U32,
            shape: vec![indices.len() as u64],
            len: 4 * indices.len() as u64,
        });
        buffers.push(bytemuck::cast_slice(&indices).to_vec());
        let result = TessellateResult {
            bbox: [[0.0; 3], [1.0; 3]],
            bodies: bodies
                .iter()
                .map(|(p, _)| BodyElements {
                    body: Some(p.key.as_str().into()),
                    faces: p.counts[0],
                    edges: p.counts[1],
                    vertices: p.counts[2],
                })
                .collect(),
            attachments,
            pieces,
            ..Default::default()
        };
        (result, buffers)
    }

    fn whole(
        cache: &mut MeshCache,
        bodies: &[(MeshPiece, [Vec<[f32; 3]>; 4])],
        have: &[&str],
    ) -> TessellatedShape {
        let (result, buffers) = reply(bodies, have);
        cache.assemble(result, &buffers).unwrap().unwrap()
    }

    #[test]
    fn pieces_join_as_a_compound_numbers_them() {
        let mut cache = MeshCache::default();
        let bodies = [body("a", 2, 1.0), body("b", 3, 2.0)];
        let s = whole(&mut cache, &bodies, &[]);
        assert_eq!(s.positions.len(), 15);
        assert_eq!(s.indices, (0..15).collect::<Vec<u32>>());
        let names: Vec<&str> = s
            .result
            .faces
            .iter()
            .map(|f| f.element.0.as_str())
            .collect();
        assert_eq!(names, ["Face1", "Face2", "Face3", "Face4", "Face5"]);
        // the second body's first face starts after the first body's corners
        assert_eq!((s.result.faces[2].start, s.result.faces[2].count), (6, 3));
        assert_eq!(s.result.faces[2].body, Some("b".into()));
        assert_eq!(s.result.faces[2].made_by, Some("Fb".into()));
        assert_eq!(s.positions[6], [2.0, 0.0, 0.0]);
        assert_eq!(
            (
                s.result.edges[2].element.0.as_str(),
                s.result.edges[2].start
            ),
            ("Edge3", 4)
        );
        assert_eq!(s.result.vertex_count, 5);
        assert_eq!(s.result.bodies.len(), 2);
        assert_eq!(cache.len(), 2);
    }

    #[test]
    fn a_piece_the_client_has_comes_as_its_key_and_is_the_same() {
        let mut cache = MeshCache::default();
        let bodies = [body("a", 2, 1.0), body("b", 3, 2.0)];
        let first = whole(&mut cache, &bodies, &[]);
        let again = whole(&mut cache, &bodies, &["a", "b"]);
        assert_eq!(again, first, "nothing sent, the same shape");
        // one body changed: only it comes, the rest from here
        let changed = [body("a", 2, 1.0), body("c", 1, 3.0)];
        let (result, buffers) = reply(&changed, &["a"]);
        assert_eq!(buffers[0].len(), 3 * 12, "only the new body's corners");
        let s = cache.assemble(result, &buffers).unwrap().unwrap();
        assert_eq!(s.result.faces.len(), 3);
        assert_eq!(s.positions[6], [3.0, 0.0, 0.0]);
    }

    #[test]
    fn a_piece_not_kept_asks_again() {
        let mut cache = MeshCache::default();
        let (result, buffers) = reply(&[body("a", 2, 1.0)], &["a"]);
        assert_eq!(
            cache.assemble(result, &buffers).unwrap(),
            Err(Missing("a".into()))
        );
    }

    #[test]
    fn the_least_recently_used_go_past_the_budget() {
        let mut cache = MeshCache::default();
        let (a, b, c) = (body("a", 10, 1.0), body("b", 10, 2.0), body("c", 10, 3.0));
        let (r, buf) = reply(&[a.clone(), b.clone()], &[]);
        cache.assemble_within(r, &buf, usize::MAX).unwrap().unwrap();
        let one = cache.bytes() / 2;
        // a used again, then c: b is the one to go
        let (r, buf) = reply(&[a.clone(), c.clone()], &["a"]);
        cache.assemble_within(r, &buf, 2 * one).unwrap().unwrap();
        let mut keys = cache.keys();
        keys.sort();
        assert_eq!(keys, ["a", "c"]);
    }

    #[test]
    fn counts_that_do_not_match_the_arrays_are_an_error() {
        let mut cache = MeshCache::default();
        let (mut result, buffers) = reply(&[body("a", 2, 1.0)], &[]);
        result.pieces[0].counts[2] = 9;
        assert!(matches!(
            cache.assemble(result, &buffers),
            Err(KernelError::Pieces(_))
        ));
    }
}
