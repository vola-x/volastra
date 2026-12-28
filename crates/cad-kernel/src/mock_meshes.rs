//! The mock's part meshes as pieces, as FreeCAD's adapter
//! sends them when asked with `have`: a body each, the same key for the
//! same mesh (here, by what it holds), only those the client has not got
//! sent, a face's triangles sharing their corners. So the client's
//! keeping and putting back together runs under the mock too.

use cad_core::ids::ElementName;
use cad_protocol::attachments::{TessellatedShape, share_corners};
use cad_protocol::envelope::{AttachmentMeta, DType};
use cad_protocol::methods::shape::{EdgeRange, FaceRange, MeshPiece, TessellateResult};
use serde_json::{Value, json};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

type Attachment = (AttachmentMeta, Vec<u8>);

/// A whole mesh with `bodies` as pieces; any other answered as it is.
pub(crate) fn pieces(
    (value, attachments): (Value, Vec<Attachment>),
    have: &[String],
) -> (Value, Vec<Attachment>) {
    let Ok(result) = serde_json::from_value::<TessellateResult>(value.clone()) else {
        return (value, attachments);
    };
    if result.bodies.is_empty() {
        return (value, attachments);
    }
    let metas: Vec<AttachmentMeta> = attachments.iter().map(|(m, _)| m.clone()).collect();
    let buffers: Vec<Vec<u8>> = attachments.iter().map(|(_, b)| b.clone()).collect();
    let decoded = TessellateResult {
        attachments: metas,
        ..result.clone()
    };
    let Ok(whole) = TessellatedShape::decode(decoded, &buffers) else {
        return (value, attachments);
    };
    let mut sent: [Vec<[f32; 3]>; 4] = Default::default();
    let mut sent_indices: Vec<u32> = vec![];
    let mut out = vec![];
    let (mut face, mut edge, mut vertex) = (0usize, 0usize, 0usize);
    for b in &result.bodies {
        let (nf, ne, nv) = (b.faces as usize, b.edges as usize, b.vertices as usize);
        let mut positions = vec![];
        let mut normals = vec![];
        let mut faces = vec![];
        for (i, f) in whole.result.faces[face..face + nf].iter().enumerate() {
            let start = positions.len() as u32;
            for &k in &whole.indices[f.start as usize..(f.start + f.count) as usize] {
                positions.push(whole.positions[k as usize]);
                normals.push(whole.normals[k as usize]);
            }
            faces.push(FaceRange {
                element: ElementName(format!("Face{}", i + 1)),
                start,
                count: f.count,
                ..f.clone()
            });
        }
        let mut edge_positions = vec![];
        let mut edges = vec![];
        for (i, e) in whole.result.edges[edge..edge + ne].iter().enumerate() {
            let start = edge_positions.len() as u32;
            edge_positions.extend_from_slice(
                &whole.edge_positions[e.start as usize..(e.start + e.count) as usize],
            );
            edges.push(EdgeRange {
                element: ElementName(format!("Edge{}", i + 1)),
                start,
                count: e.count,
                made_by: None,
                kind: e.kind,
            });
        }
        let vertices = whole.vertex_positions[vertex..vertex + nv].to_vec();
        (face, edge, vertex) = (face + nf, edge + ne, vertex + nv);
        let mut h = DefaultHasher::new();
        for p in positions
            .iter()
            .chain(&normals)
            .chain(&edge_positions)
            .chain(&vertices)
        {
            p.map(f32::to_bits).hash(&mut h);
        }
        for f in &faces {
            (
                f.made_by.as_ref().map(|m| m.0.clone()),
                f.opens.clone(),
                f.body.as_ref().map(|m| m.0.clone()),
            )
                .hash(&mut h);
        }
        let key = format!("mock.{:016x}", h.finish());
        let had = have.contains(&key);
        let corners = faces.iter().map(|f| f.count as usize);
        let (positions, normals, indices) =
            share_corners(&positions, &normals, corners, &mut vec![]);
        if !had {
            sent_indices.extend_from_slice(&indices);
            for (all, mine) in
                sent.iter_mut()
                    .zip([&positions, &normals, &edge_positions, &vertices])
            {
                all.extend_from_slice(mine);
            }
        }
        out.push(MeshPiece {
            key,
            counts: [b.faces, b.edges, b.vertices],
            points: positions.len() as u32,
            faces: (!had).then_some(faces),
            edges: (!had).then_some(edges),
            bbox: None,
            at: None,
            body: None,
        });
    }
    let names = ["positions", "normals", "edge_positions", "vertex_positions"];
    let mut attachments: Vec<Attachment> = names
        .iter()
        .zip(&sent)
        .map(|(name, a)| {
            let bytes = bytemuck::cast_slice::<[f32; 3], u8>(a).to_vec();
            let meta = AttachmentMeta {
                name: (*name).into(),
                dtype: DType::F32,
                shape: vec![a.len() as u64, 3],
                len: bytes.len() as u64,
            };
            (meta, bytes)
        })
        .collect();
    let bytes = bytemuck::cast_slice::<u32, u8>(&sent_indices).to_vec();
    attachments.push((
        AttachmentMeta {
            name: "indices".into(),
            dtype: DType::U32,
            shape: vec![sent_indices.len() as u64],
            len: bytes.len() as u64,
        },
        bytes,
    ));
    let result = TessellateResult {
        faces: vec![],
        edges: vec![],
        vertex_count: 0,
        attachments: attachments.iter().map(|(m, _)| m.clone()).collect(),
        pieces: out,
        ..result
    };
    (json!(result), attachments)
}
