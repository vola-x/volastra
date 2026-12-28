//! A thumbnail drawn off screen on a real GPU: a box's faces in it, on the
//! clear background, as a PNG of the size asked. Skips (passes, with a note on
//! stderr) where no adapter is available.

use cad_core::ids::{ElementKind, ObjectName};
use cad_render::scene::{MeshData, RenderObject};
use cad_render::thumbnail::{ThumbnailError, thumbnail_png};
use cad_render::{PickId, Scene};

/// A cube of side 40 from the origin, its six faces.
fn cube() -> Scene {
    let s = 40.0f32;
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut indices = Vec::new();
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        (
            [0., 0., -1.],
            [[0., 0., 0.], [s, 0., 0.], [s, s, 0.], [0., s, 0.]],
        ),
        (
            [0., 0., 1.],
            [[0., 0., s], [s, 0., s], [s, s, s], [0., s, s]],
        ),
        (
            [0., -1., 0.],
            [[0., 0., 0.], [s, 0., 0.], [s, 0., s], [0., 0., s]],
        ),
        (
            [0., 1., 0.],
            [[0., s, 0.], [s, s, 0.], [s, s, s], [0., s, s]],
        ),
        (
            [-1., 0., 0.],
            [[0., 0., 0.], [0., s, 0.], [0., s, s], [0., 0., s]],
        ),
        (
            [1., 0., 0.],
            [[s, 0., 0.], [s, s, 0.], [s, s, s], [s, 0., s]],
        ),
    ];
    let face = PickId::element(0, ElementKind::Face, 1).encode();
    for (n, quad) in faces {
        let base = positions.len() as u32;
        for p in quad {
            positions.push(p);
            normals.push(n);
        }
        indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    let count = positions.len();
    let mesh = MeshData {
        positions: positions.into(),
        normals: normals.into(),
        pick_ids: vec![face; count].into(),
        indices,
        edges: cad_render::LineSet::new(1.5),
        vertices: vec![],
        bbox: [[0.0; 3], [s; 3]],
        groups: vec![0; count].into(),
        group_bodies: vec![Some("Body".into())],
        ray_index: Default::default(),
        face_boxes: Default::default(),
        grain: Default::default(),
        batches: Vec::new(),
    };
    let mut scene = Scene::new();
    let slot = scene.slot_for(&ObjectName::from("Part"));
    scene.objects.push(RenderObject {
        name: "Part".into(),
        slot,
        visible: true,
        pick_only: false,
        see_through: false,
        faint_edges: false,
        lit_as_body: false,
        painted: false,
        highlight: Default::default(),
        color: None,
        group_looks: vec![None],
        face_looks: Vec::new(),
        group_solid: vec![true],
        uncut: false,
        transform: glam::Mat4::IDENTITY.to_cols_array_2d(),
        shared: None,
        mesh: mesh.into(),
        mesh_version: 1,
    });
    scene
}

#[test]
fn a_thumbnail_shows_the_part_fitted() {
    assert_eq!(
        thumbnail_png(&Scene::new(), 128).unwrap_err(),
        ThumbnailError::Empty
    );
    let png = match thumbnail_png(&cube(), 128) {
        Ok(png) => png,
        Err(ThumbnailError::NoGpu(e)) => {
            eprintln!("thumbnail_gpu: no GPU ({e}); skipping");
            return;
        }
        Err(e) => panic!("{e}"),
    };
    if let Ok(dir) = std::env::var("THUMBNAIL_OUT") {
        std::fs::write(std::path::Path::new(&dir).join("thumbnail.png"), &png).unwrap();
    }
    let img = image::load_from_memory(&png).unwrap().to_rgba8();
    assert_eq!((img.width(), img.height()), (128, 128));
    let corner = *img.get_pixel(2, 2);
    let centre = *img.get_pixel(64, 64);
    assert_ne!(
        corner, centre,
        "the part is drawn where the background is not"
    );
    // the background is clear, so it shows in any theme; the part opaque
    assert_eq!(corner[3], 0, "the background is transparent");
    assert_eq!(centre[3], 255, "the part is opaque");
    // fitted: the part reaches near the middle but not out of the frame
    let differs = |x: u32, y: u32| img.get_pixel(x, y)[3] > 12;
    assert!(differs(64, 40) && differs(64, 88));
    assert!(!differs(1, 64) && !differs(126, 64));
}
