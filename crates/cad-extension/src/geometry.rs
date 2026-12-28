//! Geometry across the boundary: the part's mesh the host hands an
//! extension (`part.mesh`, read from the tessellation the view already
//! has) and the layers an extension hands back (`mode.layer`), decoded
//! from their attachments into plain vectors.

use crate::protocol::{LayerData, LayerKind};
use cad_protocol::attachments::{AttachmentError, Attachments, TessellatedShape};
use cad_protocol::envelope::AttachmentMeta;
use cad_words::extension::geometry as words;
use std::collections::HashMap;

/// The bodies' triangles, compacted and welded: only the points they use,
/// each once per body. A tessellation for the screen repeats a point for
/// every triangle corner (its normals differ); an extension wants the
/// surface (an STL, a nearest point for each sample), and a sixth of the
/// points.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartMesh {
    /// xyz, millimetres, the part's frame.
    pub positions: Vec<f32>,
    /// Three vertex indices a triangle.
    pub triangles: Vec<u32>,
    /// A triangle's index in `bodies`.
    pub body_of_triangle: Vec<u32>,
    /// The bodies' ids, in the order they first appear.
    pub bodies: Vec<String>,
}

impl PartMesh {
    pub fn triangle_count(&self) -> usize {
        self.triangles.len() / 3
    }

    /// Triangles per body, in `bodies`' order.
    pub fn counts(&self) -> Vec<u32> {
        let mut n = vec![0u32; self.bodies.len()];
        for b in &self.body_of_triangle {
            if let Some(c) = n.get_mut(*b as usize) {
                *c += 1;
            }
        }
        n
    }

    /// Adds the faces of `shape` whose body `keep` says yes to (a face
    /// without a body counts as `fallback`, the shape's own name).
    ///
    /// Welded per body by the point's bits, in a map with a cheap hash of
    /// its own (SipHash over ~2.5 M corners of a big part took most of
    /// the time); a face's body is looked up once per run of faces of one
    /// body, not as a new string per face.
    pub fn add(&mut self, shape: &TessellatedShape, fallback: &str, keep: &dyn Fn(&str) -> bool) {
        let mut remap: HashMap<(u32, [u32; 3]), u32, Fast> =
            HashMap::with_capacity_and_hasher(shape.positions.len() / 4, Fast);
        // the body of the faces before, and its index (None: left out)
        let mut last: Option<(&str, Option<u32>)> = None;
        for face in &shape.result.faces {
            let body = face.body.as_ref().map_or(fallback, |b| b.as_str());
            let b = match last {
                Some((name, b)) if name == body => b,
                _ => {
                    let b = keep(body).then(|| {
                        let i = match self.bodies.iter().position(|x| x == body) {
                            Some(i) => i,
                            None => {
                                self.bodies.push(body.to_owned());
                                self.bodies.len() - 1
                            }
                        };
                        i as u32
                    });
                    last = Some((body, b));
                    b
                }
            };
            let Some(b) = b else { continue };
            let range = face.start as usize..(face.start + face.count) as usize;
            let Some(tris) = shape.indices.get(range) else {
                continue;
            };
            for tri in tris.chunks_exact(3) {
                for &vi in tri {
                    let next = (self.positions.len() / 3) as u32;
                    let p = shape
                        .positions
                        .get(vi as usize)
                        .copied()
                        .unwrap_or([0.0; 3]);
                    // points at the same place in one body are one
                    let v = *remap.entry((b, p.map(f32::to_bits))).or_insert_with(|| {
                        self.positions.extend_from_slice(&p);
                        next
                    });
                    self.triangles.push(v);
                }
                self.body_of_triangle.push(b);
            }
        }
    }
}

/// A multiply-and-rotate hash (as rustc's FxHash) for the weld's keys:
/// small fixed-size integers, no adversary, so SipHash's cost buys
/// nothing.
#[derive(Clone, Copy, Default)]
struct Fast;

impl std::hash::BuildHasher for Fast {
    type Hasher = FastHasher;
    fn build_hasher(&self) -> FastHasher {
        FastHasher(0)
    }
}

struct FastHasher(u64);

impl std::hash::Hasher for FastHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut b = [0u8; 8];
            b[..chunk.len()].copy_from_slice(chunk);
            self.write_u64(u64::from_le_bytes(b));
        }
    }

    fn write_u32(&mut self, n: u32) {
        self.write_u64(u64::from(n));
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }

    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }
}

/// A layer's geometry, decoded.
#[derive(Clone, Debug, PartialEq)]
pub enum LayerGeometry {
    Surface {
        positions: Vec<[f32; 3]>,
        triangles: Vec<u32>,
        values: Option<Vec<f32>>,
    },
    Lines {
        positions: Vec<[f32; 3]>,
        /// Points per polyline.
        counts: Vec<u32>,
        values: Option<Vec<f32>>,
    },
    Box {
        min: [f64; 3],
        max: [f64; 3],
    },
    Arrow {
        from: [f64; 3],
        to: [f64; 3],
    },
    /// The part posed along an axis (`crate::motion`).
    Motion(Box<crate::motion::MotionTrack>),
    None,
}

#[derive(Debug, thiserror::Error)]
pub enum LayerError {
    #[error("{}", cad_words::extension::geometry::layer_value_value2(.0, .1))]
    Attachment(String, AttachmentError),
    #[error("{}", cad_words::extension::geometry::layer_value_value2(.0, .1))]
    Shape(String, String),
    #[error("{}", cad_words::extension::geometry::layer_value_value2(.0, .1))]
    Motion(String, crate::motion::MotionError),
}

impl LayerError {
    /// What the user reads, kept as the catalogue's words so it follows
    /// the language when shown later (its Display is the same words now).
    pub fn text(&self) -> cad_words::Text {
        match self {
            Self::Attachment(what, why) => {
                cad_words::extension::geometry::layer_value_value2(what, why)
            }
            Self::Shape(what, why) => cad_words::extension::geometry::layer_value_value2(what, why),
            Self::Motion(what, why) => {
                cad_words::extension::geometry::layer_value_value2(what, why)
            }
        }
    }
}

impl LayerGeometry {
    /// From a `mode.layer` event's layer and attachments; checks that the
    /// arrays agree (indices in range, one value a point).
    pub fn decode(
        layer: &LayerData,
        metas: &[AttachmentMeta],
        buffers: &[Vec<u8>],
    ) -> Result<Self, LayerError> {
        let att = Attachments::new(metas, buffers);
        let id = || layer.id.clone();
        let wrap = |e| LayerError::Attachment(id(), e);
        let bad = |m: String| LayerError::Shape(id(), m);
        let values = |n: usize| -> Result<Option<Vec<f32>>, LayerError> {
            if !metas.iter().any(|m| m.name == "values") {
                return Ok(None);
            }
            let v = att.f32s("values").map_err(wrap)?;
            if v.len() != n {
                return Err(bad(words::count_values_for_n_points(v.len(), n).to_string()));
            }
            Ok(Some(v))
        };
        Ok(match layer.kind {
            LayerKind::Surface => {
                let positions = att.vec3s("positions").map_err(wrap)?;
                let triangles = att.u32s("triangles").map_err(wrap)?;
                if triangles.len() % 3 != 0 {
                    return Err(bad(words::TRIANGLES_ARE_NOT_IN_THREES.text().into()));
                }
                if let Some(i) = triangles.iter().find(|i| **i as usize >= positions.len()) {
                    return Err(bad(
                        words::index_i_past_count_points(positions.len(), i).to_string()
                    ));
                }
                let values = values(positions.len())?;
                LayerGeometry::Surface {
                    positions,
                    triangles,
                    values,
                }
            }
            LayerKind::Lines => {
                let positions = att.vec3s("positions").map_err(wrap)?;
                let counts = att.u32s("counts").map_err(wrap)?;
                let total: u64 = counts.iter().map(|c| *c as u64).sum();
                if total != positions.len() as u64 {
                    return Err(bad(words::polylines_count_total_points_count_given(
                        positions.len(),
                        total,
                    )
                    .to_string()));
                }
                let values = values(positions.len())?;
                LayerGeometry::Lines {
                    positions,
                    counts,
                    values,
                }
            }
            LayerKind::Box => match (layer.min, layer.max) {
                (Some(min), Some(max)) => LayerGeometry::Box { min, max },
                _ => return Err(bad(words::A_BOX_NEEDS_MIN_AND_MAX.text().into())),
            },
            LayerKind::Arrow => match (layer.from, layer.to) {
                (Some(from), Some(to)) => LayerGeometry::Arrow { from, to },
                _ => return Err(bad(words::AN_ARROW_NEEDS_FROM_AND_TO.text().into())),
            },
            LayerKind::Motion => match &layer.motion {
                Some(meta) => LayerGeometry::Motion(Box::new(
                    crate::motion::MotionTrack::decode((**meta).clone(), metas, buffers)
                        .map_err(|e| LayerError::Motion(id(), e))?,
                )),
                None => return Err(bad(words::A_MOTION_LAYER_NEEDS_ITS_MOTION.text().into())),
            },
            LayerKind::None => LayerGeometry::None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::Outgoing;
    use cad_core::ids::{ElementKind, ElementName, ObjectName};
    use cad_protocol::methods::shape::{FaceRange, TessellateResult};

    fn metas(out: &[Outgoing<'_>]) -> (Vec<AttachmentMeta>, Vec<Vec<u8>>) {
        (
            out.iter()
                .map(|o| AttachmentMeta {
                    name: o.name.into(),
                    dtype: o.dtype,
                    shape: o.shape.clone(),
                    len: o.bytes.len() as u64,
                })
                .collect(),
            out.iter().map(|o| o.bytes.to_vec()).collect(),
        )
    }

    #[test]
    fn surfaces_and_lines_decode_and_are_checked() {
        let positions = [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let triangles = [0u32, 1, 2];
        let values = [0.5f32, 1.0, -1.0];
        let layer = LayerData {
            id: "pressure".into(),
            kind: LayerKind::Surface,
            min: None,
            max: None,
            from: None,
            to: None,
            motion: None,
        };
        let (m, b) = metas(&[
            Outgoing::f32s("positions", &positions, 3),
            Outgoing::u32s("triangles", &triangles, 3),
            Outgoing::f32s("values", &values, 1),
        ]);
        let LayerGeometry::Surface { values: v, .. } =
            LayerGeometry::decode(&layer, &m, &b).unwrap()
        else {
            panic!()
        };
        assert_eq!(v.unwrap(), values);
        // an index past the points is refused
        let (m, b) = metas(&[
            Outgoing::f32s("positions", &positions, 3),
            Outgoing::u32s("triangles", &[0, 1, 3], 3),
        ]);
        assert!(LayerGeometry::decode(&layer, &m, &b).is_err());
        // polylines must account for every point
        let lines = LayerData {
            kind: LayerKind::Lines,
            ..layer.clone()
        };
        let (m, b) = metas(&[
            Outgoing::f32s("positions", &positions, 3),
            Outgoing::u32s("counts", &[2, 1], 1),
        ]);
        assert!(matches!(
            LayerGeometry::decode(&lines, &m, &b).unwrap(),
            LayerGeometry::Lines { values: None, .. }
        ));
        let (m, b) = metas(&[
            Outgoing::f32s("positions", &positions, 3),
            Outgoing::u32s("counts", &[2], 1),
        ]);
        assert!(LayerGeometry::decode(&lines, &m, &b).is_err());
    }

    #[test]
    fn the_part_mesh_keeps_the_chosen_bodies_and_compacts_them() {
        let face = |n: u32, start: u32, body: &str| FaceRange {
            element: ElementName::new(ElementKind::Face, n),
            start,
            count: 3,
            made_by: None,
            opens: None,
            body: Some(ObjectName::from(body)),
            kind: None,
        };
        let shape = TessellatedShape {
            positions: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [5.0, 5.0, 5.0],
                [6.0, 5.0, 5.0],
                [5.0, 6.0, 5.0],
            ]
            .into(),
            normals: vec![[0.0, 0.0, 1.0]; 6].into(),
            indices: vec![0, 1, 2, 3, 4, 5],
            edge_positions: vec![],
            vertex_positions: vec![],
            result: TessellateResult {
                faces: vec![face(1, 0, "Wing"), face(2, 3, "Pod")],
                edges: vec![],
                vertex_count: 0,
                bbox: [[0.0; 3], [6.0; 3]],
                shape_hash: None,
                bodies: vec![],
                attachments: vec![],
                pieces: vec![],
            },
        };
        let mut all = PartMesh::default();
        all.add(&shape, "Part", &|_| true);
        assert_eq!(all.bodies, ["Wing", "Pod"]);
        assert_eq!((all.triangle_count(), all.counts()), (2, vec![1, 1]));
        let mut pod = PartMesh::default();
        pod.add(&shape, "Part", &|b| b == "Pod");
        assert_eq!(pod.bodies, ["Pod"]);
        assert_eq!(pod.triangles, [0, 1, 2]);
        assert_eq!(&pod.positions[..3], &[5.0, 5.0, 5.0]);
    }

    /// A screen tessellation repeats a point per corner: welded, a square
    /// of two triangles has four points, not six.
    #[test]
    fn corners_at_one_place_become_one_point() {
        let corners = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        let shape = TessellatedShape {
            positions: corners.to_vec().into(),
            normals: vec![[0.0, 0.0, 1.0]; 6].into(),
            indices: (0..6).collect(),
            edge_positions: vec![],
            vertex_positions: vec![],
            result: TessellateResult {
                faces: vec![FaceRange {
                    element: ElementName::new(ElementKind::Face, 1),
                    start: 0,
                    count: 6,
                    made_by: None,
                    opens: None,
                    body: Some(ObjectName::from("Plate")),
                    kind: None,
                }],
                ..Default::default()
            },
        };
        let mut m = PartMesh::default();
        m.add(&shape, "Part", &|_| true);
        assert_eq!(m.positions.len(), 4 * 3);
        assert_eq!(m.triangles, [0, 1, 2, 0, 2, 3]);
    }
}
