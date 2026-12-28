//! A body's mesh as the engine keeps and sends it: a face's triangles share
//! their corners. [`BodyMesh`] has every triangle's
//! corners in turn, about three points a triangle where 0.8 say the same.

use cad_features::BodyMesh;
use cad_protocol::attachments::share_corners;

/// [`Self::mesh`] with its `positions` and `normals` a point once a face,
/// and `indices` the triangles' corners in turn as places among them. Its
/// `face_corners` count corners, as before: indices.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SharedMesh {
    pub mesh: BodyMesh,
    pub indices: Vec<u32>,
}

impl SharedMesh {
    pub fn of(mut mesh: BodyMesh) -> Self {
        let (points, facing, indices) = share_corners(
            bytemuck::cast_slice(&mesh.positions),
            bytemuck::cast_slice(&mesh.normals),
            mesh.face_corners.iter().map(|n| *n as usize),
            &mut vec![],
        );
        mesh.positions = points.into_iter().flatten().collect();
        mesh.normals = facing.into_iter().flatten().collect();
        Self { mesh, indices }
    }

    /// About how much memory it holds.
    pub fn bytes(&self) -> usize {
        let m = &self.mesh;
        let floats = m.positions.len() + m.normals.len() + m.edge_positions.len();
        let rest = m.vertex_positions.len() + self.indices.len();
        let elements = m.face_corners.len() + m.edge_points.len();
        4 * (floats + rest) + 32 * elements + size_of::<Self>()
    }

    /// How many points it has.
    pub fn points(&self) -> usize {
        self.mesh.positions.len() / 3
    }

    /// As it was made: every triangle's corners in turn.
    pub fn apart(&self) -> BodyMesh {
        let through = |v: &[f32]| -> Vec<f32> {
            self.indices
                .iter()
                .flat_map(|&i| v[3 * i as usize..3 * i as usize + 3].iter().copied())
                .collect()
        };
        BodyMesh {
            positions: through(&self.mesh.positions),
            normals: through(&self.mesh.normals),
            ..self.mesh.clone()
        }
    }
}
