//! A box round each face of a mesh, by the face its points pick as: where
//! a selected face is (Zoom to Selection, Move's gizmo) is a lookup, not a
//! pass over the mesh. A pass over every point for each face selected, each
//! point's element named anew to compare, held the window for seconds on
//! users' models. Faces alone: a body is
//! selected as its faces, and Zoom to Selection does not take edges or
//! vertices, so a box is kept for each face of the part, never for each
//! triangle, edge or vertex.

use crate::pick::{ELEMENT_MASK, INDEX_MASK, KIND_SHIFT, PickId};
use crate::scene::MeshData;
use cad_core::ids::{ElementKind, ElementName};
use glam::Vec3;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// A mesh's face boxes, made the first time one is asked for and kept with
/// it (cloned with it, cheaply), as `RayIndex` is; made again when its
/// number of points changes. A mesh is made whole, not moved point by point
/// (`Scene::upsert`), so the count tells when it is another.
///
/// Never made as a mesh arrives or a feature builds: only the zoom or move
/// that needs a face's box pays for them, once a mesh. They take 2 to 5 ms on the boat's Hull (711,000 points) and
/// Structure (521,052), which every rebuild would otherwise carry.
#[derive(Default)]
pub struct FaceBoxes(Mutex<Option<Arc<Boxes>>>);

impl Clone for FaceBoxes {
    fn clone(&self) -> Self {
        Self(Mutex::new(self.0.lock().map(|b| b.clone()).unwrap_or(None)))
    }
}

/// Not part of what a mesh is: meshes equal whatever their boxes hold.
impl PartialEq for FaceBoxes {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for FaceBoxes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FaceBoxes")
    }
}

impl FaceBoxes {
    /// `mesh`'s boxes, made now if they are not, or not for this mesh.
    pub fn of(&self, mesh: &MeshData) -> Arc<Boxes> {
        let points = mesh.positions.len();
        let mut kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(b) = kept.as_ref().filter(|b| b.points == points) {
            return b.clone();
        }
        let made = Arc::new(Boxes::of(mesh));
        *kept = Some(made.clone());
        made
    }
}

/// Each face's box (min, max) in the mesh's own space, `Face{i+1}`'s at
/// `i` (a face's numbers run from one to the part's last, so a list, not a
/// map: 24 bytes a face), and how many points they were made from.
pub struct Boxes {
    points: usize,
    boxes: Vec<[Vec3; 2]>,
}

/// A face the mesh draws none of.
const NONE: [Vec3; 2] = [Vec3::INFINITY, Vec3::NEG_INFINITY];

impl Boxes {
    fn of(mesh: &MeshData) -> Self {
        let face_kind =
            (PickId::element(0, ElementKind::Face, 1).encode() & ELEMENT_MASK) >> KIND_SHIFT;
        let mut boxes: Vec<[Vec3; 2]> = Vec::new();
        let mut grow = |index: u32, b: [Vec3; 2]| {
            let i = index as usize - 1;
            if boxes.len() <= i {
                boxes.resize(i + 1, NONE);
            }
            let o = &mut boxes[i];
            *o = [o[0].min(b[0]), o[1].max(b[1])];
        };
        // a face's points come together: the list is asked once a run, not
        // once a point
        let mut run: Option<(u32, [Vec3; 2])> = None;
        for (p, raw) in mesh.positions.iter().zip(&mesh.pick_ids) {
            let bits = raw & ELEMENT_MASK;
            let index = bits & INDEX_MASK;
            // the whole object, an edge's or vertex's, or nothing
            if bits >> KIND_SHIFT != face_kind || index == 0 {
                continue;
            }
            let p = Vec3::from(*p);
            match &mut run {
                Some((k, b)) if *k == index => *b = [b[0].min(p), b[1].max(p)],
                _ => {
                    if let Some((k, b)) = run.replace((index, [p, p])) {
                        grow(k, b);
                    }
                }
            }
        }
        if let Some((k, b)) = run {
            grow(k, b);
        }
        Self {
            points: mesh.positions.len(),
            boxes,
        }
    }

    /// The box round `face` as the mesh draws it, in the mesh's own space;
    /// none where it draws none of it, or `face` names an edge or a vertex.
    pub fn get(&self, face: &ElementName) -> Option<[Vec3; 2]> {
        match face.parse()? {
            (ElementKind::Face, index) if index > 0 => self
                .boxes
                .get(index as usize - 1)
                .copied()
                .filter(|b| b[0].x <= b[1].x),
            _ => None,
        }
    }
}

/// The boxes round `elements`' edges and vertices, measured now by one pass
/// over the mesh's edge segments and vertices, never kept: Move asks for
/// those it moves on their body, once each, and the lines and points are
/// few beside the triangles' (a twentieth of them on the boat's
/// Structure). Faces are `FaceBoxes`'; a face listed here is left out.
pub fn line_boxes(mesh: &MeshData, elements: &[ElementName]) -> Vec<[Vec3; 2]> {
    let mut wanted: HashMap<u32, [Vec3; 2]> = elements
        .iter()
        .filter_map(ElementName::parse)
        .filter(|(kind, _)| *kind != ElementKind::Face)
        .map(|(kind, index)| {
            (
                PickId::element(0, kind, index).encode() & ELEMENT_MASK,
                NONE,
            )
        })
        .collect();
    if wanted.is_empty() {
        return vec![];
    }
    let mut add = |raw: u32, p: [f32; 3]| {
        if let Some(b) = wanted.get_mut(&(raw & ELEMENT_MASK)) {
            let p = Vec3::from(p);
            *b = [b[0].min(p), b[1].max(p)];
        }
    };
    for (s, id) in mesh.edges.segments.iter().zip(&mesh.edges.pick_ids) {
        add(*id, s[0]);
        add(*id, s[1]);
    }
    for (p, id) in &mesh.vertices {
        add(*id, *p);
    }
    wanted.into_values().filter(|b| b[0].x <= b[1].x).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FACES: u32 = 5;

    /// A mesh in slot 6 whose faces' points are scattered among each
    /// other's, as no tessellation sends them: a run of one face is not all
    /// of it. Face 3 draws nothing; it has edges and vertices too.
    fn scattered() -> MeshData {
        let mut seed = 7u64;
        let mut next = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as u32
        };
        let id = |kind, index| PickId::element(6, kind, index).encode();
        let mut point = || [0, 1, 2].map(|_| (next() % 2000) as f32 / 10.0 - 100.0);
        let mut mesh = MeshData::default();
        for i in 0..120u32 {
            // runs of one to three points of a face, then another's
            let face = (i / (1 + i % 3)) % FACES + 1;
            if face == 3 {
                continue;
            }
            mesh.positions.push(point());
            mesh.pick_ids.push(id(ElementKind::Face, face));
        }
        for i in 0..40u32 {
            mesh.edges.segments.push([point(), point()]);
            mesh.edges.pick_ids.push(id(ElementKind::Edge, i % 3 + 1));
        }
        for i in 0..4 {
            mesh.vertices
                .push((point(), id(ElementKind::Vertex, i + 1)));
        }
        // a point of the whole object, none of its faces'
        mesh.positions.push([1000.0; 3]);
        mesh.pick_ids.push(PickId::object(6).encode());
        mesh
    }

    /// The box round every point that picks as `element`, each looked at:
    /// triangles' points, edge segments' ends and vertices.
    fn every_point(mesh: &MeshData, element: &ElementName) -> Option<[Vec3; 2]> {
        let of =
            |raw: u32| PickId::decode(raw).and_then(|p| p.element_name()).as_ref() == Some(element);
        (mesh.positions.iter().zip(&mesh.pick_ids))
            .filter(|(_, id)| of(**id))
            .map(|(p, _)| *p)
            .chain(
                (mesh.edges.segments.iter().zip(&mesh.edges.pick_ids))
                    .filter(|(_, id)| of(**id))
                    .flat_map(|(s, _)| *s),
            )
            .chain(
                mesh.vertices
                    .iter()
                    .filter(|(_, id)| of(*id))
                    .map(|(p, _)| *p),
            )
            .map(Vec3::from)
            .fold(None, |b, p| {
                Some(b.map_or([p, p], |[lo, hi]: [Vec3; 2]| [lo.min(p), hi.max(p)]))
            })
    }

    #[test]
    fn each_box_is_the_box_round_every_point_of_its_face() {
        let mesh = scattered();
        let boxes = mesh.face_boxes.of(&mesh);
        for index in [1, 2, 4, 5] {
            let face = ElementName::new(ElementKind::Face, index);
            let want = every_point(&mesh, &face);
            assert!(want.is_some(), "{face:?} is in the mesh");
            assert_eq!(boxes.get(&face), want, "{face:?}");
        }
        // what the mesh does not draw, edges and vertices, and what is not
        // an element's name
        for none in [
            ElementName::new(ElementKind::Face, 3),
            ElementName::new(ElementKind::Face, FACES + 1),
            ElementName::new(ElementKind::Edge, 1),
            ElementName::new(ElementKind::Vertex, 1),
            ElementName("Region1".into()),
        ] {
            assert_eq!(boxes.get(&none), None, "{none:?}");
        }
        assert_eq!(boxes.boxes.len(), FACES as usize, "a box a face, no more");
    }

    /// The boxes are kept with the mesh and its copies, and made again for
    /// a mesh of other counts, never a box of the mesh before.
    #[test]
    fn the_boxes_are_made_once_a_mesh() {
        let mut mesh = scattered();
        let first = mesh.face_boxes.of(&mesh);
        assert!(Arc::ptr_eq(&first, &mesh.face_boxes.of(&mesh)), "kept");
        let copy = mesh.clone();
        assert!(Arc::ptr_eq(&first, &copy.face_boxes.of(&copy)), "copied");
        let face = ElementName::new(ElementKind::Face, 1);
        mesh.positions.push([500.0, 0.0, 0.0]);
        mesh.pick_ids
            .push(PickId::element(6, ElementKind::Face, 1).encode());
        let again = mesh.face_boxes.of(&mesh);
        assert!(!Arc::ptr_eq(&first, &again), "made again");
        assert_eq!(again.get(&face).unwrap()[1].x, 500.0);
        assert_eq!(again.get(&face), every_point(&mesh, &face));
    }

    /// An edge's or vertex's box, measured when asked, is the box round
    /// every point of it; a face asked for there is not measured.
    #[test]
    fn edges_and_vertices_are_measured_when_asked() {
        let mesh = scattered();
        for e in [
            ElementName::new(ElementKind::Edge, 2),
            ElementName::new(ElementKind::Vertex, 3),
        ] {
            assert_eq!(
                line_boxes(&mesh, std::slice::from_ref(&e)),
                vec![every_point(&mesh, &e).unwrap()],
                "{e:?}"
            );
        }
        let face = ElementName::new(ElementKind::Face, 1);
        assert!(line_boxes(&mesh, &[face]).is_empty());
        let both = [
            ElementName::new(ElementKind::Edge, 1),
            ElementName::new(ElementKind::Edge, 3),
        ];
        assert_eq!(line_boxes(&mesh, &both).len(), 2);
    }
}
