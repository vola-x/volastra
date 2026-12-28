//! Decoding binary attachments into typed vectors. Attachments arrive as
//! `Vec<u8>` with no alignment guarantee, so everything copies through
//! `bytemuck::pod_collect_to_vec`.

use crate::envelope::{AttachmentMeta, DType};
use crate::methods::shape::TessellateResult;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AttachmentError {
    #[error("missing attachment `{0}`")]
    Missing(String),
    #[error("attachment `{name}` has dtype {actual:?}, expected {expected:?}")]
    WrongType {
        name: String,
        expected: DType,
        actual: DType,
    },
    #[error("attachment `{name}` has {len} bytes, not a multiple of {elem}")]
    BadLength {
        name: String,
        len: usize,
        elem: usize,
    },
}

pub struct Attachments<'a> {
    pub metas: &'a [AttachmentMeta],
    pub buffers: &'a [Vec<u8>],
}

impl<'a> Attachments<'a> {
    pub fn new(metas: &'a [AttachmentMeta], buffers: &'a [Vec<u8>]) -> Self {
        Self { metas, buffers }
    }

    fn find(&self, name: &str, dtype: DType) -> Result<&'a [u8], AttachmentError> {
        let (idx, meta) = self
            .metas
            .iter()
            .enumerate()
            .find(|(_, m)| m.name == name)
            .ok_or_else(|| AttachmentError::Missing(name.to_owned()))?;
        if meta.dtype != dtype {
            return Err(AttachmentError::WrongType {
                name: name.to_owned(),
                expected: dtype,
                actual: meta.dtype,
            });
        }
        let buf = self.buffers.get(idx).map(Vec::as_slice).unwrap_or(&[]);
        if buf.len() % dtype.size() != 0 {
            return Err(AttachmentError::BadLength {
                name: name.to_owned(),
                len: buf.len(),
                elem: dtype.size(),
            });
        }
        Ok(buf)
    }

    pub fn f32s(&self, name: &str) -> Result<Vec<f32>, AttachmentError> {
        Ok(bytemuck::pod_collect_to_vec(self.find(name, DType::F32)?))
    }

    pub fn u32s(&self, name: &str) -> Result<Vec<u32>, AttachmentError> {
        Ok(bytemuck::pod_collect_to_vec(self.find(name, DType::U32)?))
    }

    pub fn vec3s(&self, name: &str) -> Result<Vec<[f32; 3]>, AttachmentError> {
        let flat = self.f32s(name)?;
        if flat.len() % 3 != 0 {
            return Err(AttachmentError::BadLength {
                name: name.to_owned(),
                len: flat.len() * 4,
                elem: 12,
            });
        }
        Ok(flat.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect())
    }
}

/// A mesh's corners as points and the triangles' indices into them: within
/// a face, corners of the same position and normal, bit for bit, are one
/// point, in the order they are first met. Never across faces, as a point
/// carries the face it is of (its pick id). `faces`: how many corners each
/// has. `table`: scratch, kept from one mesh to the next.
pub fn share_corners(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    faces: impl IntoIterator<Item = usize>,
    table: &mut Vec<u32>,
) -> (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<u32>) {
    const FREE: u32 = u32::MAX;
    let mut points = Vec::with_capacity(positions.len() / 3);
    let mut facing = Vec::with_capacity(positions.len() / 3);
    let mut indices = Vec::with_capacity(positions.len());
    let mut from = 0;
    for corners in faces {
        let to = from + corners;
        // never over two thirds full, were no corner shared
        let size = (corners * 3 / 2).next_power_of_two();
        if table.len() < size {
            table.resize(size, FREE);
        }
        let table = &mut table[..size];
        table.fill(FREE);
        for (p, n) in positions[from..to].iter().zip(&normals[from..to]) {
            // (-0.0 made 0.0: the same place, and two meshes made of one shape's
            // bytes were seen to differ in nothing else)
            let (p, n) = (&p.map(|x| x + 0.0), &n.map(|x| x + 0.0));
            let bits = [p.map(f32::to_bits), n.map(f32::to_bits)];
            let mut slot = spread(bits) as usize & (size - 1);
            let index = loop {
                match table[slot] {
                    FREE => {
                        let new = points.len() as u32;
                        table[slot] = new;
                        points.push(*p);
                        facing.push(*n);
                        break new;
                    }
                    i if [
                        points[i as usize].map(f32::to_bits),
                        facing[i as usize].map(f32::to_bits),
                    ] == bits =>
                    {
                        break i;
                    }
                    _ => slot = (slot + 1) & (size - 1),
                }
            };
            indices.push(index);
        }
        from = to;
    }
    points.shrink_to_fit();
    facing.shrink_to_fit();
    (points, facing, indices)
}

/// A corner's bits spread over 64, for the table above.
fn spread([p, n]: [[u32; 3]; 2]) -> u64 {
    let two = |a: u32, b: u32| u64::from(a) << 32 | u64::from(b);
    let mut h = 0u64;
    for word in [two(p[0], p[1]), two(p[2], n[0]), two(n[1], n[2])] {
        h = (h ^ word).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        h ^= h >> 32;
    }
    h
}

/// A mesh's list, held by whoever has the mesh, once for them all: the points
/// of a big sub-assembly are over a gigabyte, and what the view draws of it
/// kept a copy of its own, made again at every body hidden. Read as the `Vec` it is; one changed is a copy first,
/// where another holds it.
#[derive(Debug, PartialEq)]
pub struct Shared<T>(std::sync::Arc<Vec<T>>);

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Default for Shared<T> {
    fn default() -> Self {
        Self(Default::default())
    }
}

impl<T> From<Vec<T>> for Shared<T> {
    fn from(v: Vec<T>) -> Self {
        Self(std::sync::Arc::new(v))
    }
}

impl<T> FromIterator<T> for Shared<T> {
    fn from_iter<I: IntoIterator<Item = T>>(i: I) -> Self {
        Vec::from_iter(i).into()
    }
}

impl<T> std::ops::Deref for Shared<T> {
    type Target = Vec<T>;
    fn deref(&self) -> &Vec<T> {
        &self.0
    }
}

impl<T: Clone> std::ops::DerefMut for Shared<T> {
    fn deref_mut(&mut self) -> &mut Vec<T> {
        std::sync::Arc::make_mut(&mut self.0)
    }
}

impl<'a, T> IntoIterator for &'a Shared<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl<'a, T: Clone> IntoIterator for &'a mut Shared<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        std::ops::DerefMut::deref_mut(self).iter_mut()
    }
}

impl<T: PartialEq> PartialEq<Vec<T>> for Shared<T> {
    fn eq(&self, other: &Vec<T>) -> bool {
        *self.0 == *other
    }
}

/// A tessellated shape ready for upload, with element ranges for picking.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TessellatedShape {
    pub positions: Shared<[f32; 3]>,
    pub normals: Shared<[f32; 3]>,
    pub indices: Vec<u32>,
    pub edge_positions: Vec<[f32; 3]>,
    pub vertex_positions: Vec<[f32; 3]>,
    pub result: TessellateResult,
}

impl TessellatedShape {
    pub fn decode(result: TessellateResult, buffers: &[Vec<u8>]) -> Result<Self, AttachmentError> {
        let att = Attachments::new(&result.attachments, buffers);
        Ok(Self {
            positions: att.vec3s("positions")?.into(),
            normals: att.vec3s("normals")?.into(),
            indices: att.u32s("indices")?,
            edge_positions: att.vec3s("edge_positions")?,
            vertex_positions: att.vec3s("vertex_positions")?,
            result,
        })
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A face's corners that are one point facing one way are one point; not
    /// where the normal differs, nor across two faces. Read through the
    /// indices, every corner is as it was sent.
    #[test]
    fn a_faces_corners_are_shared() {
        let up = [0.0, 0.0, 1.0];
        let quad = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        let positions: Vec<[f32; 3]> = quad.iter().chain(&quad).copied().collect();
        let mut normals = vec![up; 12];
        normals[9] = [0.0, 1.0, 0.0];
        let (p, n, indices) = share_corners(&positions, &normals, [6, 6], &mut vec![]);
        assert_eq!(indices, [0, 1, 2, 0, 2, 3, 4, 5, 6, 7, 6, 8]);
        assert_eq!(p.len(), 9);
        let through =
            |v: &[[f32; 3]]| -> Vec<[f32; 3]> { indices.iter().map(|&i| v[i as usize]).collect() };
        assert_eq!(through(&p), positions);
        assert_eq!(through(&n), normals);
    }

    fn meta(name: &str, dtype: DType, shape: Vec<u64>, len: usize) -> AttachmentMeta {
        AttachmentMeta {
            name: name.into(),
            dtype,
            shape,
            len: len as u64,
        }
    }

    #[test]
    fn decodes_vec3s_from_unaligned_bytes() {
        let floats: Vec<f32> = vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let mut bytes = vec![0u8]; // force misalignment of the payload
        bytes.extend_from_slice(bytemuck::cast_slice(&floats));
        let payload = bytes[1..].to_vec();
        let metas = vec![meta("positions", DType::F32, vec![2, 3], payload.len())];
        let buffers = vec![payload];
        let att = Attachments::new(&metas, &buffers);
        assert_eq!(
            att.vec3s("positions").unwrap(),
            vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]
        );
        assert!(matches!(
            att.u32s("positions"),
            Err(AttachmentError::WrongType { .. })
        ));
        assert!(matches!(att.f32s("nope"), Err(AttachmentError::Missing(_))));
    }
}
