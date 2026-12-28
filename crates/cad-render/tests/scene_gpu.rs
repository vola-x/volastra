//! The 3D renderer on a real GPU, headless: a square face of a body seen
//! head-on, drawn in each shading, clear
//! and with its edges on and off, pixels
//! read back; the shadow map fitted to what the view shows. Skips (passes, with a note on stderr) where no
//! adapter is available.

use cad_core::ids::{ElementKind, ObjectName};
use cad_core::materials::Look;
use cad_render::effects::{EffectsQuality, LightView, Quality};
use cad_render::looks::LookParams;
use cad_render::scene::{MeshData, RenderObject, Shading};
use cad_render::{Camera, PickId, Projection, Renderer, RendererConfig, Scene};
use glam::DVec3;
use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

const SIZE: u32 = 64;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(out) = future.as_mut().poll(&mut cx) {
            return out;
        }
        std::thread::yield_now();
    }
}

fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::default();
    let adapter = match block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
    {
        Ok(adapter) => adapter,
        Err(e) => {
            eprintln!("scene_gpu: no wgpu adapter ({e}); skipping");
            return None;
        }
    };
    match block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())) {
        Ok(pair) => Some(pair),
        Err(e) => {
            eprintln!("scene_gpu: no wgpu device ({e}); skipping");
            None
        }
    }
}

fn read_back(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) -> Vec<[u8; 4]> {
    let row = SIZE * 4;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("scene-test-readback"),
        size: (row * SIZE) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(SIZE),
            },
        },
        wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    buffer.map_async(wgpu::MapMode::Read, .., |r| r.expect("map readback"));
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll");
    let data = buffer.get_mapped_range(..);
    data.chunks_exact(4)
        .map(|p| [p[0], p[1], p[2], p[3]])
        .collect()
}

/// A square face facing the camera, filling most of the view, one body;
/// one edge across its middle row.
fn scene(camera: &Camera) -> Scene {
    let (right, up, back) = camera.basis();
    let s = 400.0;
    let p = |a: f64, b: f64| -> [f32; 3] { (right * a * s + up * b * s).as_vec3().to_array() };
    let n = back.as_vec3().to_array();
    let face = PickId::element(0, ElementKind::Face, 1).encode();
    let edge = PickId::element(0, ElementKind::Edge, 1).encode();
    let mut edges = cad_render::LineSet::new(3.0);
    edges.segments.push([p(-1.0, 0.0), p(1.0, 0.0)]);
    edges.pick_ids.push(edge);
    let mesh = MeshData {
        positions: vec![p(-1.0, -1.0), p(1.0, -1.0), p(1.0, 1.0), p(-1.0, 1.0)].into(),
        normals: vec![n; 4].into(),
        pick_ids: vec![face; 4].into(),
        indices: vec![0, 1, 2, 0, 2, 3],
        edges,
        vertices: vec![],
        bbox: [[-s as f32; 3], [s as f32; 3]],
        groups: vec![0; 4].into(),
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
        group_solid: vec![false],
        uncut: false,
        transform: glam::Mat4::IDENTITY.to_cols_array_2d(),
        shared: None,
        mesh: mesh.into(),
        mesh_version: 1,
    });
    scene
}

#[test]
fn shading_modes_and_edges() {
    let Some((device, queue)) = device() else {
        return;
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scene-test-target"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = Renderer::new(
        device.clone(),
        queue.clone(),
        RendererConfig {
            color_format: FORMAT,
        },
    );
    let theme = cad_theme::builtin::themes().unwrap().remove(0).1;
    let camera = Camera::default();
    let mut scene = scene(&camera);
    let draw = |scene: &Scene, renderer: &mut Renderer| {
        renderer.render(&view, SIZE, SIZE, 1.0, scene, &camera, &theme);
        read_back(&device, &queue, &texture)
    };
    let at = |px: &[[u8; 4]], x: u32, y: u32| px[(y * SIZE + x) as usize];

    // plain: the theme's face colour, lit; the edge across the middle
    let plain = draw(&scene, &mut renderer);
    let face = at(&plain, 32, 16);
    let edge = at(&plain, 32, 32);
    assert_ne!(face, edge, "the edge shows over the face");

    // edges off: the middle row is face again
    scene.hide_edges = true;
    let bare = draw(&scene, &mut renderer);
    assert_eq!(
        at(&bare, 32, 32),
        at(&bare, 32, 33),
        "no edge: {:?}",
        at(&bare, 32, 32)
    );
    scene.hide_edges = false;

    // materials: a red paint reads red
    scene.shading = Shading::Materials;
    scene.objects[0].group_looks = vec![Some(LookParams::from_look(&Look::new(
        [0xb5, 0x1d, 0x1a],
        0.0,
        0.4,
    )))];
    let red = draw(&scene, &mut renderer);
    let [r, g, b, _] = at(&red, 32, 16);
    assert!(
        r as u32 > 2 * g.max(b) as u32 && r > 60,
        "red paint: {:?}",
        [r, g, b]
    );

    // clear: what is behind shows through, the edge still
    // sharp over it; opaque again as a modelling look
    scene.objects[0].visible = false;
    let behind = at(&draw(&scene, &mut renderer), 32, 16);
    scene.objects[0].visible = true;
    let glass = Look::new([0xc9, 0xe2, 0xdc], 0.0, 0.03).clear(0.9);
    scene.objects[0].group_looks = vec![Some(LookParams::from_look(&glass))];
    let clear = draw(&scene, &mut renderer);
    let through = at(&clear, 32, 16);
    let near = |a: [u8; 4], b: [u8; 4], d: u8| (0..3).all(|i| a[i].abs_diff(b[i]) <= d);
    assert!(
        near(through, behind, 40),
        "see-through: {through:?} over {behind:?}"
    );
    let white = Look::new([0xc9, 0xe2, 0xdc], 0.0, 0.03);
    scene.objects[0].group_looks = vec![Some(LookParams::from_look(&white))];
    let solid = at(&draw(&scene, &mut renderer), 32, 16);
    assert!(!near(solid, behind, 40), "opaque hides it: {solid:?}");
    assert_ne!(at(&clear, 32, 32), through, "the edge over it");
    // a white line behind it: through glass it shows, dimmed; through a
    // nearly opaque clear look, hardly; opaque, not at all (lines behind
    // stayed at full strength)
    let (right, up, back) = camera.basis();
    let behind_pt = |a: f64, b: f64| -> [f32; 3] {
        (right * a * 400.0 + up * b * 400.0 - back * 50.0)
            .as_vec3()
            .to_array()
    };
    let mut line = cad_render::LineSet::new(4.0);
    line.segments
        .push([behind_pt(-0.1, -1.0), behind_pt(-0.1, 1.0)]);
    line.colors.push(cad_theme::Rgba::new(1.0, 1.0, 1.0, 1.0));
    scene.overlays = vec![line];
    let (lx, _) = camera
        .project(right * -0.1 * 400.0 - back * 50.0, SIZE as f64, SIZE as f64)
        .expect("on screen");
    let (lx, ly) = (lx.round() as u32, 16);
    let lum = |p: [u8; 4]| p[0] as u32 + p[1] as u32 + p[2] as u32;
    let look = |clear: f32, scene: &mut Scene, renderer: &mut Renderer| {
        let l = Look::new([0xc9, 0xe2, 0xdc], 0.0, 0.03).clear(clear);
        scene.objects[0].group_looks = vec![Some(LookParams::from_look(&l))];
        let px = draw(scene, renderer);
        lum(at(&px, lx, ly)) as i64 - lum(at(&px, lx + 6, ly)) as i64
    };
    let through_glass = look(0.9, &mut scene, &mut renderer);
    let through_fog = look(0.15, &mut scene, &mut renderer);
    let through_solid = look(0.0, &mut scene, &mut renderer);
    assert!(through_glass > 150, "seen through glass: {through_glass}");
    assert!(
        through_fog < through_glass / 3,
        "hardly through a nearly opaque one: {through_fog}"
    );
    assert!(
        through_solid.abs() < 10,
        "not through an opaque one: {through_solid}"
    );
    scene.overlays.clear();
    scene.objects[0].group_looks = vec![Some(LookParams::from_look(&glass))];
    scene.shading = Shading::Plain;
    assert_eq!(
        at(&draw(&scene, &mut renderer), 32, 16),
        face,
        "a modelling look is opaque"
    );
    scene.shading = Shading::Materials;

    // no look of its own: the face colour, rendered
    scene.objects[0].group_looks = vec![None];
    let default = draw(&scene, &mut renderer);
    let [r, g, b, _] = at(&default, 32, 16);
    assert!(
        r.abs_diff(g) < 40 && g.abs_diff(b) < 40,
        "grey: {:?}",
        [r, g, b]
    );

    // a matcap: a plain green image paints the face green
    scene.shading = Shading::Matcap;
    let green: Vec<u8> = (0..16 * 16).flat_map(|_| [0u8, 200, 0, 255]).collect();
    renderer.set_matcap(1, &green, 16);
    let matcap = draw(&scene, &mut renderer);
    let [r, g, b, _] = at(&matcap, 32, 16);
    assert!(g > 180 && r < 20 && b < 20, "matcap green: {:?}", [r, g, b]);
}

/// A section view: the face beyond the plane is gone, the
/// rest drawn as before; a solid's inside seen through the cut (a face
/// turned away) is filled in the cut colour, a surface's back is not.
#[test]
fn a_section_cuts_and_fills_what_it_cuts() {
    let Some((device, queue)) = device() else {
        return;
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("section-test-target"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = Renderer::new(
        device.clone(),
        queue.clone(),
        RendererConfig {
            color_format: FORMAT,
        },
    );
    let theme = cad_theme::builtin::themes().unwrap().remove(0).1;
    let camera = Camera::default();
    let mut scene = scene(&camera);
    let draw = |scene: &Scene, renderer: &mut Renderer| {
        renderer.render(&view, SIZE, SIZE, 1.0, scene, &camera, &theme);
        read_back(&device, &queue, &texture)
    };
    let at = |px: &[[u8; 4]], x: u32, y: u32| px[(y * SIZE + x) as usize];
    let near = |a: [u8; 4], b: [u8; 4], d: u8| (0..3).all(|i| a[i].abs_diff(b[i]) <= d);
    let whole = draw(&scene, &mut renderer);
    let (face_top, face_low) = (at(&whole, 32, 12), at(&whole, 32, 52));
    scene.objects[0].visible = false;
    let ground = at(&draw(&scene, &mut renderer), 32, 12);
    scene.objects[0].visible = true;
    // cut along the view's up: the upper half goes, its edge too
    let (_, up, _) = camera.basis();
    scene.section = Some(cad_render::scene::SectionPlane {
        origin: [0.0; 3],
        normal: up.to_array(),
    });
    let cut = draw(&scene, &mut renderer);
    assert!(
        near(at(&cut, 32, 12), ground, 8),
        "cut away: {:?} over {ground:?}",
        at(&cut, 32, 12)
    );
    assert_eq!(at(&cut, 32, 52), face_low, "kept as it was");
    assert!(!near(face_top, ground, 8));
    // seen from inside: turned away, a solid's is the cut face
    let mesh = std::sync::Arc::make_mut(&mut scene.objects[0].mesh);
    mesh.indices = vec![0, 2, 1, 0, 3, 2];
    scene.objects[0].mesh_version += 1;
    let surface = at(&draw(&scene, &mut renderer), 32, 52);
    scene.objects[0].group_solid = vec![true];
    let capped = at(&draw(&scene, &mut renderer), 32, 52);
    let cap = theme
        .cad
        .section_cap
        .to_array()
        .map(|v| (v * 255.0).round() as u8);
    assert!(
        near(capped, [cap[0], cap[1], cap[2], 255], 3),
        "filled: {capped:?}, the cut colour {cap:?}"
    );
    assert!(!near(surface, capped, 8), "a surface's back is not filled");
    // a face turned to the eye in front of a solid's inside hides it,
    // though the line of sight crosses the plane before it (in air): the
    // inside fills only what is seen through the cut
    let (right, up, back) = camera.basis();
    scene.section = Some(cad_render::scene::SectionPlane {
        origin: [0.0; 3],
        normal: (up + back).to_array(),
    });
    let s = 0.4 * camera.ortho_half_height();
    let q = |a: f64, b: f64, depth: f64| -> [f32; 3] {
        (right * a * s + up * b * s + back * depth)
            .as_vec3()
            .to_array()
    };
    let mesh = std::sync::Arc::make_mut(&mut scene.objects[0].mesh);
    mesh.positions = vec![
        // turned to the eye, in front
        q(-1.0, -1.0, 0.0),
        q(1.0, -1.0, 0.0),
        q(1.0, 1.0, 0.0),
        q(-1.0, 1.0, 0.0),
        // turned away, behind
        q(-1.0, -1.0, -5.0),
        q(1.0, -1.0, -5.0),
        q(1.0, 1.0, -5.0),
        q(-1.0, 1.0, -5.0),
    ]
    .into();
    mesh.normals = vec![back.as_vec3().to_array(); 8].into();
    mesh.pick_ids = vec![mesh.pick_ids[0]; 8].into();
    mesh.groups = vec![0; 8].into();
    mesh.indices = vec![0, 1, 2, 0, 2, 3, 4, 6, 5, 4, 7, 6];
    scene.objects[0].mesh_version += 1;
    let both = at(&draw(&scene, &mut renderer), 32, 52);
    assert!(
        !near(both, [cap[0], cap[1], cap[2], 255], 3),
        "the face in front shows, not the cut: {both:?}"
    );
    // no section: all of it again
    scene.section = None;
    assert!(!near(at(&draw(&scene, &mut renderer), 32, 24), ground, 8));
}

/// Instances of one part: two objects drawing one shared mesh,
/// each where its transform puts it; selecting the second's face lights
/// only the second (its pick ids take its own slot).
#[test]
fn instances_share_a_mesh_and_keep_their_slots() {
    let Some((device, queue)) = device() else {
        return;
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scene-test-target"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = Renderer::new(
        device.clone(),
        queue.clone(),
        RendererConfig {
            color_format: FORMAT,
        },
    );
    let theme = cad_theme::builtin::themes().unwrap().remove(0).1;
    let camera = Camera::default();
    let mut scene = scene(&camera);
    let (right, _, _) = camera.basis();
    // the square, a quarter of the view wide, at the left; its twin at
    // the right, the same mesh moved
    let shrink = glam::Mat4::from_scale(glam::Vec3::splat(0.25));
    let left = glam::Mat4::from_translation((right * -200.0).as_vec3()) * shrink;
    let right_m = glam::Mat4::from_translation((right * 200.0).as_vec3()) * shrink;
    scene.objects[0].transform = left.to_cols_array_2d();
    scene.objects[0].shared = Some(("part".into(), 1));
    scene.hide_edges = true;
    let mut twin = scene.objects[0].clone();
    twin.name = "Part<2>".into();
    twin.slot = scene.slot_for(&ObjectName::from("Part<2>"));
    twin.transform = right_m.to_cols_array_2d();
    scene.objects.push(twin.clone());
    let at = |px: &[[u8; 4]], x: u32, y: u32| px[(y * SIZE + x) as usize];
    let draw = |scene: &Scene, renderer: &mut Renderer| {
        renderer.render(&view, SIZE, SIZE, 1.0, scene, &camera, &theme);
        read_back(&device, &queue, &texture)
    };
    let both = draw(&scene, &mut renderer);
    let empty = at(&both, 32, 32);
    let (l, r) = (at(&both, 4, 32), at(&both, 60, 32));
    assert_ne!(l, empty, "the first instance draws");
    assert_eq!(l, r, "the second draws the same mesh, moved");
    scene.selected = vec![PickId::element(twin.slot, ElementKind::Face, 1).encode()];
    let lit = draw(&scene, &mut renderer);
    assert_eq!(at(&lit, 4, 32), l, "the first is not lit");
    assert_ne!(at(&lit, 60, 32), r, "the second is lit");
}

/// Two documents' scenes: each has an object `Part` at mesh
/// version 1, one a square filling the view and one a square a quarter
/// as wide at the left. Drawn one after the other, each draws its own
/// mesh, not the GPU copy of the other's that has the same name and
/// version (a tab showed the other tab's part).
#[test]
fn another_scene_draws_its_own_meshes() {
    let Some((device, queue)) = device() else {
        return;
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scene-test-target"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = Renderer::new(
        device.clone(),
        queue.clone(),
        RendererConfig {
            color_format: FORMAT,
        },
    );
    let theme = cad_theme::builtin::themes().unwrap().remove(0).1;
    let camera = Camera::default();
    let mut whole = scene(&camera);
    whole.hide_edges = true;
    let mut small = scene(&camera);
    small.hide_edges = true;
    let (right, _, _) = camera.basis();
    let left = glam::Mat4::from_translation((right * -200.0).as_vec3())
        * glam::Mat4::from_scale(glam::Vec3::splat(0.25));
    // the mesh itself moved and shrunk: the same name, the same version
    for p in &mut std::sync::Arc::make_mut(&mut small.objects[0].mesh).positions {
        *p = left.transform_point3(glam::Vec3::from_array(*p)).to_array();
    }
    assert_eq!(whole.objects[0].name, small.objects[0].name);
    assert_eq!(whole.objects[0].mesh_version, small.objects[0].mesh_version);
    let at = |px: &[[u8; 4]], x: u32, y: u32| px[(y * SIZE + x) as usize];
    let mut draw = |scene: &Scene| {
        renderer.render(&view, SIZE, SIZE, 1.0, scene, &camera, &theme);
        read_back(&device, &queue, &texture)
    };
    let first = draw(&whole);
    let face = at(&first, 60, 32);
    let second = draw(&small);
    assert_eq!(
        at(&second, 4, 32),
        face,
        "the small square draws at the left"
    );
    assert_ne!(
        at(&second, 60, 32),
        face,
        "and nothing at the right: the other scene's square is not drawn"
    );
    let again = draw(&whole);
    assert_eq!(
        at(&again, 60, 32),
        face,
        "back to the first: its own square"
    );
    // each kept while the other is drawn, what changed meanwhile alone made
    // again, and nothing kept of a scene that is gone
    let mut made = |scene: &Scene| {
        let before = renderer.meshes_made();
        renderer.render(&view, SIZE, SIZE, 1.0, scene, &camera, &theme);
        renderer.meshes_made() - before
    };
    assert_eq!(made(&small), 0, "kept while the other was drawn");
    whole.objects[0].mesh_version += 1;
    assert_eq!(made(&whole), 1, "changed while the other was drawn");
    assert_eq!(made(&small), 0);
    let new = {
        let mut s = scene(&camera);
        s.hide_edges = true;
        s
    };
    drop(whole);
    assert_eq!(made(&new), 1, "a new scene is its own");
}

/// A data surface (an extension's layer) draws its own colours
/// over the body it lies on, left half one colour and right half another,
/// and goes when the scene drops it.
#[test]
fn data_surfaces_draw_their_colours() {
    let Some((device, queue)) = device() else {
        return;
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scene-test-target"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = Renderer::new(
        device.clone(),
        queue.clone(),
        RendererConfig {
            color_format: FORMAT,
        },
    );
    let theme = cad_theme::builtin::themes().unwrap().remove(0).1;
    let camera = Camera::default();
    let mut scene = scene(&camera);
    scene.hide_edges = true;
    let (right, up, back) = camera.basis();
    let s = 400.0;
    let p = |a: f64, b: f64| -> [f32; 3] { (right * a * s + up * b * s).as_vec3().to_array() };
    let red = cad_theme::Rgba::rgb(1.0, 0.0, 0.0);
    let blue = cad_theme::Rgba::rgb(0.0, 0.0, 1.0);
    // two quads on the body's face: red at the left, blue at the right
    scene.data.push(cad_render::DataSurface {
        key: "pressure".into(),
        version: 1,
        positions: vec![
            p(-1.0, -1.0),
            p(0.0, -1.0),
            p(0.0, 1.0),
            p(-1.0, 1.0),
            p(0.0, -1.0),
            p(1.0, -1.0),
            p(1.0, 1.0),
            p(0.0, 1.0),
        ],
        normals: vec![back.as_vec3().to_array(); 8],
        colors: vec![red, red, red, red, blue, blue, blue, blue],
        indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7],
    });
    let draw = |scene: &Scene, renderer: &mut Renderer| {
        renderer.render(&view, SIZE, SIZE, 1.0, scene, &camera, &theme);
        read_back(&device, &queue, &texture)
    };
    let at = |px: &[[u8; 4]], x: u32, y: u32| px[(y * SIZE + x) as usize];
    let shown = draw(&scene, &mut renderer);
    let [r, g, b, _] = at(&shown, 16, 32);
    assert!(r > 150 && g < 30 && b < 30, "left is red: {:?}", [r, g, b]);
    let [r, g, b, _] = at(&shown, 48, 32);
    assert!(
        b > 150 && r < 30 && g < 30,
        "right is blue: {:?}",
        [r, g, b]
    );
    scene.data.clear();
    let gone = draw(&scene, &mut renderer);
    let [r, g, b, _] = at(&gone, 16, 32);
    assert!(
        (r as i32 - b as i32).abs() < 40,
        "the body's own face again: {:?}",
        [r, g, b]
    );
}

/// A part sent as pieces (a body each) draws in runs,
/// each a GPU copy of its own. Of 300 bodies, four are squares in the
/// view's quarters, the rest out of sight. Each square's pixels pick as
/// its face numbered across the part; a body before them gaining a face
/// moves their numbers, and the frame after makes one run again, not 300
/// bodies' worth.
#[test]
fn a_part_in_runs_picks_and_uploads_one_run_a_change() {
    use cad_core::ids::ElementName;
    use cad_protocol::attachments::TessellatedShape;
    use cad_protocol::methods::shape::{BodyElements, EdgeRange, FaceRange, MeshPiece};
    let Some((device, queue)) = device() else {
        return;
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scene-test-target"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = Renderer::new(
        device.clone(),
        queue.clone(),
        RendererConfig {
            color_format: FORMAT,
        },
    );
    // the ID pass is drawn only when asked: here, to read the pick ids
    renderer.set_draw_ids(true);
    let theme = cad_theme::builtin::themes().unwrap().remove(0).1;
    let camera = Camera::default();
    let (right, up, back) = camera.basis();
    let n = back.as_vec3().to_array();
    // where each shown body's square is: a quarter of the view each
    let shown = [
        (40usize, -1.0, 1.0),
        (150, 1.0, 1.0),
        (151, -1.0, -1.0),
        (250, 1.0, -1.0),
    ];
    // body i's mesh: `faces` squares (two triangles each) where it shows,
    // or far out of sight
    let part = |extra: usize| {
        let mut shape = TessellatedShape::default();
        for i in 0..300 {
            let at = shown.iter().find(|s| s.0 == i);
            let faces = if i == 30 { 1 + extra } else { 1 };
            for _ in 0..faces {
                let (f, e) = (
                    shape.result.faces.len() as u32,
                    shape.result.edges.len() as u32,
                );
                let c = match at {
                    Some((_, x, y)) => right * *x * 200.0 + up * *y * 200.0,
                    None => right * 1e5,
                };
                let p = |a: f64, b: f64| {
                    (c + right * a * 150.0 + up * b * 150.0)
                        .as_vec3()
                        .to_array()
                };
                let corners = [
                    p(-1., -1.),
                    p(1., -1.),
                    p(1., 1.),
                    p(-1., -1.),
                    p(1., 1.),
                    p(-1., 1.),
                ];
                shape.positions.extend(corners);
                shape.normals.extend([n; 6]);
                shape.result.faces.push(FaceRange {
                    element: ElementName(format!("Face{}", f + 1)),
                    start: f * 6,
                    count: 6,
                    made_by: None,
                    opens: None,
                    body: Some(format!("B{i}").as_str().into()),
                    kind: None,
                });
                shape.edge_positions.extend([corners[0], corners[1]]);
                shape.result.edges.push(EdgeRange {
                    element: ElementName(format!("Edge{}", e + 1)),
                    start: e * 2,
                    count: 2,
                    made_by: None,
                    kind: None,
                });
                shape.vertex_positions.push(corners[0]);
            }
            let k = faces as u32;
            shape.result.bodies.push(BodyElements {
                body: Some(format!("B{i}").as_str().into()),
                faces: k,
                edges: k,
                vertices: k,
            });
            shape.result.pieces.push(MeshPiece {
                key: format!("B{i}#{}", if i == 30 { extra } else { 0 }),
                counts: [k, k, k],
                ..Default::default()
            });
        }
        shape.indices = (0..shape.positions.len() as u32).collect();
        shape.result.vertex_count = shape.vertex_positions.len() as u32;
        shape
    };
    let mut scene = Scene::new();
    scene.hide_edges = true;
    let name = ObjectName::from("Part");
    let slot = scene.upsert(&name, &part(0)).slot;
    let runs = scene.objects[0].mesh.batches.len();
    assert!(runs > 4, "{runs} runs");
    let id_at = |renderer: &Renderer, x: u32, y: u32| {
        let px = read_back(&device, &queue, renderer.id_texture().unwrap());
        u32::from_le_bytes(px[(y * SIZE + x) as usize])
    };
    // each shown body's one face, as the part numbers them: body i's is
    // Face(i + 1), past body 30's extra faces
    let face = |i: usize, extra: usize| {
        let index = i as u32 + 1 + if i > 30 { extra as u32 } else { 0 };
        PickId::element(slot, ElementKind::Face, index).encode()
    };
    let quarters = [(16, 16), (48, 16), (16, 48), (48, 48)];
    for extra in [0, 3] {
        if extra > 0 {
            scene.upsert(&name, &part(extra));
        }
        let made = renderer.meshes_made();
        renderer.render(&view, SIZE, SIZE, 1.0, &scene, &camera, &theme);
        let new = renderer.meshes_made() - made;
        if extra == 0 {
            assert_eq!(new as usize, runs, "the first frame makes every run");
        } else {
            assert_eq!(new, 1, "body 30's run alone is made again");
        }
        for ((i, _, _), (x, y)) in shown.iter().zip(quarters) {
            assert_eq!(
                id_at(&renderer, x, y),
                face(*i, extra),
                "body {i}, {extra} faces added before it"
            );
        }
    }
}

/// A part of 24 x 24 faces filling the view, every
/// face selected (576, past the 256 the shader held), lights all over;
/// some of them lit as made by a tool, the rest selected; and a fill kept
/// on the GPU is drawn with the frame's own.
#[test]
fn a_selection_of_hundreds_of_faces_lights_whole() {
    let Some((device, queue)) = device() else {
        return;
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scene-test-target"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = Renderer::new(
        device.clone(),
        queue.clone(),
        RendererConfig {
            color_format: FORMAT,
        },
    );
    let theme = cad_theme::builtin::themes().unwrap().remove(0).1;
    let camera = Camera::default();
    let mut scene = scene(&camera);
    scene.hide_edges = true;
    // the square cut into 24 x 24 faces, each its own pick id
    const N: u32 = 24;
    let (right, up, back) = camera.basis();
    let s = 400.0;
    let p = |a: f64, b: f64| -> [f32; 3] { (right * a * s + up * b * s).as_vec3().to_array() };
    let n = back.as_vec3().to_array();
    let mesh = std::sync::Arc::make_mut(&mut scene.objects[0].mesh);
    mesh.positions.clear();
    mesh.indices.clear();
    mesh.pick_ids.clear();
    mesh.edges = Default::default();
    let mut ids = vec![];
    for i in 0..N {
        for j in 0..N {
            let (a, b) = (
                -1.0 + 2.0 * i as f64 / N as f64,
                -1.0 + 2.0 * j as f64 / N as f64,
            );
            let d = 2.0 / N as f64;
            let first = mesh.positions.len() as u32;
            mesh.positions
                .extend([p(a, b), p(a + d, b), p(a + d, b + d), p(a, b + d)]);
            let id = PickId::element(0, ElementKind::Face, i * N + j + 1).encode();
            ids.push(id);
            mesh.pick_ids.extend([id; 4]);
            mesh.indices
                .extend([first, first + 1, first + 2, first, first + 2, first + 3]);
        }
    }
    mesh.normals = vec![n; mesh.positions.len()].into();
    mesh.groups = vec![0; mesh.positions.len()].into();
    scene.objects[0].mesh_version += 1;
    let at = |px: &[[u8; 4]], x: u32, y: u32| px[(y * SIZE + x) as usize];
    let near = |a: [u8; 4], b: [u8; 4], d: u8| (0..3).all(|i| a[i].abs_diff(b[i]) <= d);
    let draw = |scene: &Scene, renderer: &mut Renderer| {
        renderer.render(&view, SIZE, SIZE, 1.0, scene, &camera, &theme);
        read_back(&device, &queue, &texture)
    };
    // spots across the view, inside faces, first numbered to last
    let spots = [(6, 6), (32, 20), (20, 44), (58, 58), (58, 6), (6, 58)];
    let plain = draw(&scene, &mut renderer);
    let face = at(&plain, 32, 32);
    // every face selected, given out of order and twice over
    scene.selected = ids.iter().rev().chain(&ids).copied().collect();
    let lit = draw(&scene, &mut renderer);
    let selected = at(&lit, 32, 32);
    assert_ne!(selected, face, "lit");
    for (x, y) in spots {
        let (was, is) = (at(&plain, x, y), at(&lit, x, y));
        assert!(near(is, selected, 4), "lit at {x}, {y}: {is:?}");
        assert!(!near(is, was, 8), "lit at {x}, {y}: {is:?}, was {was:?}");
    }
    // the first 300 made by a tool, nothing selected: those tinted, the
    // rest as they are
    scene.selected.clear();
    scene.created = ids[..300].to_vec();
    let made = draw(&scene, &mut renderer);
    assert!(
        !near(at(&made, 2, 2), at(&plain, 2, 2), 8),
        "tinted as made"
    );
    assert_eq!(at(&made, 61, 61), at(&plain, 61, 61), "the last not made");
    // a kept fill over the right half: drawn, and again the next frame
    // from what the GPU kept
    scene.created.clear();
    let half = [p(0.0, -1.0), p(1.0, -1.0), p(1.0, 1.0)];
    let half2 = [p(0.0, -1.0), p(1.0, 1.0), p(0.0, 1.0)];
    scene.kept_fills = vec![cad_render::KeptFill {
        key: 1,
        fill: std::sync::Arc::new(cad_render::FillSet {
            triangles: vec![half, half2],
            color: theme.cad.face_selected,
            on_top: false,
        }),
        at: 0,
    }];
    for _ in 0..2 {
        let filled = draw(&scene, &mut renderer);
        let (x, y) = (56, 32);
        assert!(
            !near(at(&filled, x, y), at(&plain, x, y), 8),
            "the kept fill over the right"
        );
        assert_eq!(at(&filled, 8, 32), at(&plain, 8, 32), "the left as it was");
    }
}

/// Each body draws in its own material however many the part has, and so
/// does an object after it (the bodies past the 64th drew
/// in the 64th's).
#[test]
fn every_body_of_hundreds_draws_its_own_material() {
    let Some((device, queue)) = device() else {
        return;
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scene-test-target"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = Renderer::new(
        device.clone(),
        queue.clone(),
        RendererConfig {
            color_format: FORMAT,
        },
    );
    let theme = cad_theme::builtin::themes().unwrap().remove(0).1;
    let camera = Camera::default();
    let mut scene = scene(&camera);
    scene.hide_edges = true;
    scene.shading = Shading::Materials;
    // the square cut into 24 x 24 bodies, more than a row of the table
    // holds, half of them an object of their own
    const N: u32 = 24;
    let (right, up, back) = camera.basis();
    let reach = camera.ortho_half_height() * 0.95;
    let at = |a: f64, b: f64| camera.target + (right * a + up * b) * reach;
    let p = |a: f64, b: f64| -> [f32; 3] { at(a, b).as_vec3().to_array() };
    let n = back.as_vec3().to_array();
    let look = |rgb: [u8; 3]| LookParams::from_look(&Look::new(rgb, 0.0, 0.6));
    let (red, green) = (look([220, 20, 20]), look([20, 180, 20]));
    // in stripes of bodies eight wide, so a body between two of another
    // material is told from them
    let is_red = |i: u32, j: u32| (i / 4 + j / 4).is_multiple_of(2);
    let template = scene.objects[0].clone();
    scene.objects.clear();
    for (slot, half) in [(0, 0..N / 2), (1, N / 2..N)] {
        let name = ObjectName::from(if slot == 0 { "A" } else { "B" });
        let mut o = template.clone();
        o.slot = scene.slot_for(&name);
        o.name = name;
        let mesh = std::sync::Arc::make_mut(&mut o.mesh);
        mesh.positions.clear();
        mesh.indices.clear();
        mesh.pick_ids.clear();
        mesh.groups.clear();
        mesh.group_bodies.clear();
        mesh.edges = Default::default();
        mesh.batches.clear();
        o.group_looks.clear();
        for i in half {
            for j in 0..N {
                let d = 2.0 / N as f64;
                let (a, b) = (-1.0 + d * i as f64, -1.0 + d * j as f64);
                let first = mesh.positions.len() as u32;
                let group = mesh.group_bodies.len() as u32;
                mesh.positions
                    .extend([p(a, b), p(a + d, b), p(a + d, b + d), p(a, b + d)]);
                mesh.groups.extend([group; 4]);
                let id = PickId::element(o.slot, ElementKind::Face, group + 1).encode();
                mesh.pick_ids.extend([id; 4]);
                mesh.indices
                    .extend([first, first + 1, first + 2, first, first + 2, first + 3]);
                mesh.group_bodies
                    .push(Some(ObjectName::from(format!("{i}-{j}").as_str())));
                o.group_looks
                    .push(Some(if is_red(i, j) { red } else { green }));
            }
        }
        mesh.normals = vec![n; mesh.positions.len()].into();
        o.group_solid = vec![true; o.group_looks.len()];
        o.mesh_version += 1;
        scene.objects.push(o);
    }
    renderer.render(&view, SIZE, SIZE, 1.0, &scene, &camera, &theme);
    let px = read_back(&device, &queue, &texture);
    // the middle of each body's square
    let mut counted = [0; 2];
    for i in 0..N {
        for j in 0..N {
            let mid = |k: u32| -1.0 + 2.0 * (k as f64 + 0.5) / N as f64;
            let (x, y) = camera
                .project(at(mid(i), mid(j)), SIZE as f64, SIZE as f64)
                .expect("in the view");
            let (x, y) = (x as u32, y as u32);
            let [r, g, _, _] = px[(y * SIZE + x) as usize];
            let seen_red = r > g;
            assert_eq!(
                seen_red,
                is_red(i, j),
                "body {i}-{j} at {x}, {y} draws ({r}, {g})"
            );
            counted[usize::from(seen_red)] += 1;
        }
    }
    assert!(counted.iter().all(|c| *c > 100), "{counted:?}");
}

/// A box from `lo` to `hi` in `slot`, its six faces flat, one solid body.
fn box_part(lo: DVec3, hi: DVec3, slot: u16) -> RenderObject {
    let corner = |k: usize| {
        [
            if k & 1 == 0 { lo.x } else { hi.x },
            if k & 2 == 0 { lo.y } else { hi.y },
            if k & 4 == 0 { lo.z } else { hi.z },
        ]
        .map(|v| v as f32)
    };
    // each face's outward normal and its corners, anticlockwise from out
    let faces: [([f32; 3], [usize; 4]); 6] = [
        ([-1.0, 0.0, 0.0], [0, 4, 6, 2]),
        ([1.0, 0.0, 0.0], [1, 3, 7, 5]),
        ([0.0, -1.0, 0.0], [0, 1, 5, 4]),
        ([0.0, 1.0, 0.0], [2, 6, 7, 3]),
        ([0.0, 0.0, -1.0], [0, 2, 3, 1]),
        ([0.0, 0.0, 1.0], [4, 5, 7, 6]),
    ];
    let mut mesh = MeshData {
        positions: vec![].into(),
        normals: vec![].into(),
        pick_ids: vec![].into(),
        indices: vec![],
        edges: Default::default(),
        vertices: vec![],
        bbox: [corner(0), corner(7)],
        groups: vec![].into(),
        group_bodies: vec![Some("Body".into())],
        ray_index: Default::default(),
        face_boxes: Default::default(),
        grain: Default::default(),
        batches: Vec::new(),
    };
    for (f, (normal, corners)) in faces.into_iter().enumerate() {
        let first = mesh.positions.len() as u32;
        let id = PickId::element(slot, ElementKind::Face, f as u32 + 1).encode();
        for k in corners {
            mesh.positions.push(corner(k));
            mesh.normals.push(normal);
            mesh.pick_ids.push(id);
            mesh.groups.push(0);
        }
        mesh.indices
            .extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }
    RenderObject {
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
    }
}

/// A point the camera sees: where it is, how deep in the view, and how
/// squarely the line of sight meets its face (1 head-on, 0 edge-on).
struct Seen {
    at: DVec3,
    depth: f64,
    facing: f64,
}

/// What `camera` sees of the box from `lo` to `hi` at `aspect`: where rays
/// through its view, a grid of them out to its edges, first meet it.
fn seen_of_box(camera: &Camera, aspect: f64, lo: DVec3, hi: DVec3) -> Vec<Seen> {
    let (w, h) = (900.0 * aspect, 900.0);
    let n = 240;
    let view = camera.view_matrix();
    let mut out = Vec::new();
    for i in 0..=n {
        for j in 0..=n {
            let (px, py) = (w * i as f64 / n as f64, h * j as f64 / n as f64);
            let (o, d) = camera.ray(px, py, w, h);
            let (mut near, mut far, mut facing) = (0.0f64, f64::MAX, 1.0);
            for k in 0..3 {
                if d[k].abs() < 1e-12 {
                    if o[k] < lo[k] || o[k] > hi[k] {
                        far = -1.0;
                    }
                    continue;
                }
                let (a, b) = ((lo[k] - o[k]) / d[k], (hi[k] - o[k]) / d[k]);
                if a.min(b) > near {
                    (near, facing) = (a.min(b), d[k].abs());
                }
                far = far.min(a.max(b));
            }
            if near <= far {
                let at = o + d * near;
                out.push(Seen {
                    at,
                    depth: -view.transform_point3(at).z,
                    facing,
                });
            }
        }
    }
    out
}

/// Zoomed in to a box, the GPU fits the shadow map to the
/// faces in view, in the frame that draws the map. The window it found
/// holds what the view shows of the box (rays through the view against
/// it) and little more, its texels finer than the whole view's; its map
/// is the CPU's for that window (`LightView::frame`, the formulas' one
/// source), to a tenth of a texel; panned, the next frame is fitted to
/// its own view, not the last; with AO's prepass, at all of the
/// view's pixels, the same; seeing nothing, it is fitted to what of the
/// box is in view.
#[test]
fn the_shadow_map_is_fitted_to_what_the_view_shows() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (w, h) = (320u32, 180u32);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shadow-fit-test-target"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = Renderer::new(
        device.clone(),
        queue.clone(),
        RendererConfig {
            color_format: FORMAT,
        },
    );
    let theme = cad_theme::builtin::themes().unwrap().remove(0).1;
    let (lo, hi) = (DVec3::new(-50.0, -20.0, 0.0), DVec3::new(50.0, 20.0, 30.0));
    let mut scene = Scene::new();
    let slot = scene.slot_for(&ObjectName::from("Part"));
    scene.objects.push(box_part(lo, hi, slot));
    scene.hide_edges = true;
    scene.shadows = true;
    let aspect = w as f64 / h as f64;
    let side = Quality::Medium.shadow_size();
    // the CPU's view of the box from the studio's key, as the renderer
    // turns it with the camera
    let light = |camera: &Camera| {
        let towards = DVec3::from(cad_render::looks::KEY.map(f64::from));
        let key = camera
            .view_matrix()
            .inverse()
            .transform_vector3(towards)
            .normalize();
        LightView::new([lo, hi], key).unwrap()
    };
    // draws a frame and checks the GPU's fit for it; the prepass is
    // `prepass_h` texels high
    let fit = |renderer: &mut Renderer, scene: &Scene, camera: &Camera, prepass_h: f64| {
        renderer.render(&view, w, h, 1.0, scene, camera, &theme);
        let gpu = renderer.shadow_fit().expect("fitted on the GPU");
        assert!(gpu.seen, "the box is in view");
        let light = light(camera);
        let seen = seen_of_box(camera, aspect, lo, hi);
        // a prepass texel at `depth`, world units
        let texel = |depth: f64| {
            2.0 * match camera.projection {
                Projection::Orthographic => camera.ortho_half_height(),
                Projection::Perspective { fov_deg } => depth * (fov_deg.to_radians() * 0.5).tan(),
            } / prepass_h
        };
        let g = gpu.window;
        let what = format!("{:?} at {}: {g:?}", camera.projection, camera.distance);
        // every point seen is in the window, to half a texel there, but
        // on a face met within some 75 degrees of edge-on: one seen
        // nearly edge-on can be a sliver no texel's middle falls on, and
        // one at 75 to 85 degrees runs on past its last texel to the
        // screen's edge deeper than the texel's square reaches (at most
        // a texel's strip there takes no shadow)
        for s in seen.iter().filter(|s| s.facing > 0.25) {
            let l = light.view.transform_point3(s.at).truncate();
            let give = 0.5 * texel(s.depth);
            assert!(
                l.x > g.lo.x - give
                    && l.x < g.hi.x + give
                    && l.y > g.lo.y - give
                    && l.y < g.hi.y + give,
                "{what}: {} seen at {l}, out of it",
                s.at
            );
        }
        // and the window is no more than a texel's square past them
        let all = light.window_of(seen.iter().map(|s| s.at)).unwrap();
        let most = 3.0 * texel(seen.iter().map(|s| s.depth).fold(0.0, f64::max));
        assert!(
            g.lo.x > all.lo.x - most
                && g.lo.y > all.lo.y - most
                && g.hi.x < all.hi.x + most
                && g.hi.y < all.hi.y + most,
            "{what}: past what is seen, {all:?}, by more than {most}"
        );
        let cpu = light.frame(gpu.window, side);
        assert!(
            (cpu.texel - gpu.texel as f64).abs() < cpu.texel * 1e-4,
            "a texel {} on the GPU, {} on the CPU",
            gpu.texel,
            cpu.texel
        );
        let [lo, hi] = [lo, hi].map(|v| v.as_vec3());
        for k in 0..8 {
            let p = glam::Vec3::new(
                if k & 1 == 0 { lo.x } else { hi.x },
                if k & 2 == 0 { lo.y } else { hi.y },
                if k & 4 == 0 { lo.z } else { hi.z },
            );
            let (a, b) = (
                gpu.view_proj.project_point3(p),
                cpu.view_proj.project_point3(p),
            );
            assert!(
                (a - b).abs().max_element() < 1e-4,
                "{p}: {a} on the GPU, {b} on the CPU"
            );
        }
        gpu
    };
    let mut fitted = Camera::default();
    fitted.fit(lo, hi);
    for projection in [
        Projection::Orthographic,
        Projection::Perspective { fov_deg: 40.0 },
    ] {
        let mut whole = fitted;
        whole.projection = projection;
        let all = fit(&mut renderer, &scene, &whole, 90.0);
        let mut camera = whole;
        camera.distance *= 0.2;
        let near = fit(&mut renderer, &scene, &camera, 90.0);
        assert!(
            near.texel < all.texel * 0.75,
            "{projection:?}: zoomed in, {} against {}",
            near.texel,
            all.texel
        );
        // panned by a third of the view: this frame's own window, not
        // the last's
        let (right, _, _) = camera.basis();
        camera.target += right * camera.ortho_half_height() * aspect * 0.66;
        assert!(
            (camera.eye() - (lo + hi) * 0.5)
                .abs()
                .cmpgt(DVec3::new(50.0, 20.0, 15.0))
                .any(),
            "{projection:?}: the eye outside the box"
        );
        let panned = fit(&mut renderer, &scene, &camera, 90.0);
        assert_ne!(panned.window, near.window, "{projection:?}");
    }
    // AO's prepass, at all of the view's pixels (High)
    scene.occlusion = true;
    renderer.set_quality(EffectsQuality {
        shadows: Quality::Medium,
        occlusion: Quality::High,
    });
    let mut camera = fitted;
    camera.distance *= 0.2;
    fit(&mut renderer, &scene, &camera, 180.0);
    // nothing in view: the fallback, what of the box the view takes in
    let (right, _, _) = camera.basis();
    camera.target += right * 1000.0;
    renderer.render(&view, w, h, 1.0, &scene, &camera, &theme);
    let gpu = renderer.shadow_fit().unwrap();
    assert!(!gpu.seen, "nothing in view");
    let light = light(&camera);
    let fallback = light.in_view(&camera, aspect).unwrap();
    assert!(
        (gpu.window.lo - fallback.lo).abs().max_element() < 1e-3
            && (gpu.window.hi - fallback.hi).abs().max_element() < 1e-3,
        "{:?} against {fallback:?}",
        gpu.window
    );
    assert!(
        (light.frame(gpu.window, side).texel - gpu.texel as f64).abs() < gpu.texel as f64 * 1e-4
    );
}

/// A frame that changes nothing the shadow map is made
/// from draws neither the prepass, nor the fit, nor the map again: a
/// hover, nor the frames of a still view refined, each shifted a
/// fraction of a pixel, so they all take one map and its fit; the camera
/// moved, all three are drawn again, in that frame.
#[test]
fn a_hover_or_a_refined_frame_draws_no_shadow_map_again() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (w, h) = (320u32, 180u32);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shadow-still-test-target"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = Renderer::new(
        device.clone(),
        queue.clone(),
        RendererConfig {
            color_format: FORMAT,
        },
    );
    let theme = cad_theme::builtin::themes().unwrap().remove(0).1;
    let (lo, hi) = (DVec3::new(-50.0, -20.0, 0.0), DVec3::new(50.0, 20.0, 30.0));
    let mut scene = Scene::new();
    let slot = scene.slot_for(&ObjectName::from("Part"));
    scene.objects.push(box_part(lo, hi, slot));
    scene.hide_edges = true;
    scene.shadows = true;
    scene.occlusion = true;
    let mut camera = Camera::default();
    camera.fit(lo, hi);
    camera.distance *= 0.2;
    let draw = |renderer: &mut Renderer, scene: &Scene, camera: &Camera| {
        renderer.render(&view, w, h, 1.0, scene, camera, &theme);
    };
    draw(&mut renderer, &scene, &camera);
    let drawn = renderer.effects_drawn();
    assert!(drawn.prepasses > 0 && drawn.fits > 0 && drawn.shadow_maps > 0);
    let fit = renderer.shadow_fit();
    // a face hovered
    scene.preselected = Some(PickId::element(slot, ElementKind::Face, 6).encode());
    draw(&mut renderer, &scene, &camera);
    assert_eq!(renderer.effects_drawn(), drawn, "a hover");
    // a still view refined: the frames shifted, one map
    renderer.set_refine(true);
    for k in 0..6 {
        draw(&mut renderer, &scene, &camera);
        assert_eq!(renderer.effects_drawn(), drawn, "refined frame {k}");
    }
    assert!(renderer.refining(), "samples still to come");
    assert_eq!(renderer.shadow_fit(), fit);
    // moved: all of them again, at once
    let (right, _, _) = camera.basis();
    camera.target += right * 2.0;
    draw(&mut renderer, &scene, &camera);
    let moved = renderer.effects_drawn();
    assert_eq!(moved.prepasses, drawn.prepasses + 1);
    assert_eq!(moved.fits, drawn.fits + 1);
    assert_eq!(moved.shadow_maps, drawn.shadow_maps + 1);
    assert_ne!(renderer.shadow_fit(), fit);
}

/// A block standing on a plate, in the studio: its shadow
/// falls on the plate as deep whatever the plate is made of. A shadow takes
/// only the key's light, none of a metal's reflections of the room, and the
/// tone curve flattens what it does take from a pale or a saturated colour,
/// so on these it hardly showed. It only ever darkens.
#[test]
fn a_cast_shadow_shows_on_every_material() {
    let Some((device, queue)) = device() else {
        return;
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("material-shadow-test-target"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = Renderer::new(
        device.clone(),
        queue.clone(),
        RendererConfig {
            color_format: FORMAT,
        },
    );
    let theme = cad_theme::builtin::themes().unwrap().remove(0).1;
    let plate = (
        DVec3::new(-100.0, -100.0, -10.0),
        DVec3::new(100.0, 100.0, 0.0),
    );
    let block = (DVec3::new(-15.0, -15.0, 0.0), DVec3::new(15.0, 15.0, 60.0));
    let mut camera = Camera::default();
    camera.fit(plate.0, plate.1);
    for (material, look) in [
        ("satin grey", Look::new([0x80, 0x80, 0x80], 0.0, 0.55)),
        ("pale matte", Look::new([0xf0, 0xee, 0xe8], 0.0, 0.8)),
        ("gloss red paint", Look::new([0xb5, 0x1d, 0x1a], 0.0, 0.12)),
        ("steel", Look::new([0xb4, 0xb6, 0xb9], 1.0, 0.38)),
        ("chrome", Look::new([0xd8, 0xda, 0xdd], 1.0, 0.05)),
    ] {
        let mut scene = Scene::new();
        for (name, (lo, hi)) in [("Plate", plate), ("Block", block)] {
            let slot = scene.slot_for(&ObjectName::from(name));
            let mut part = box_part(lo, hi, slot);
            part.name = name.into();
            part.group_looks = vec![Some(LookParams::from_look(&look))];
            scene.objects.push(part);
        }
        scene.shading = Shading::Materials;
        scene.hide_edges = true;
        renderer.render(&view, SIZE, SIZE, 1.0, &scene, &camera, &theme);
        let lit = read_back(&device, &queue, &texture);
        scene.shadows = true;
        renderer.render(&view, SIZE, SIZE, 1.0, &scene, &camera, &theme);
        let shaded = read_back(&device, &queue, &texture);
        let brightest = |p: &[u8; 4]| p[0].max(p[1]).max(p[2]) as f32;
        let mut deep = 0;
        let mut lighter = 0;
        for (a, b) in lit.iter().zip(&shaded) {
            deep += usize::from(brightest(b) < 0.8 * brightest(a));
            lighter += usize::from(brightest(b) > brightest(a) + 2.0);
        }
        assert!(deep > 20, "{material}: {deep} pixels in a deep shadow");
        assert_eq!(lighter, 0, "{material}: a shadow lit {lighter} pixels");
    }
}

/// What is picked in a list shows through what is in front of it: a block inside a bigger one, picked, lights the middle of
/// the view, and the frame is drawn at all. Direct3D 12 refused every such
/// frame, its depth texture not one a shader may read, and lost the device.
#[test]
fn what_is_picked_shows_through_what_hides_it() {
    let Some((device, queue)) = device() else {
        return;
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scene-test-target"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = Renderer::new(
        device.clone(),
        queue.clone(),
        RendererConfig {
            color_format: FORMAT,
        },
    );
    let theme = cad_theme::builtin::themes().unwrap().remove(0).1;
    let (outer, inner) = (DVec3::splat(50.0), DVec3::splat(15.0));
    let mut camera = Camera::default();
    camera.fit(-outer, outer);
    let mut scene = Scene::new();
    for (name, half) in [("Outer", outer), ("Inner", inner)] {
        let slot = scene.slot_for(&ObjectName::from(name));
        let mut part = box_part(-half, half, slot);
        part.name = name.into();
        scene.objects.push(part);
    }
    scene.hide_edges = true;
    let mut ids = scene.objects[1].mesh.pick_ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    scene.selected = ids;
    let mut draw = |scene: &Scene| {
        renderer.render(&view, SIZE, SIZE, 1.0, scene, &camera, &theme);
        read_back(&device, &queue, &texture)
    };
    let hidden = draw(&scene);
    scene.through.selected = true;
    let through = draw(&scene);
    let at = |px: &[[u8; 4]], x: u32, y: u32| px[(y * SIZE + x) as usize];
    let middle = SIZE / 2;
    assert_ne!(
        at(&hidden, middle, middle),
        at(&through, middle, middle),
        "the block inside is lit through the one round it"
    );
    assert_eq!(
        at(&hidden, 1, 1),
        at(&through, 1, 1),
        "the background is as it was"
    );
}
