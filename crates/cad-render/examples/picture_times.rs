//! `picture_times [folder]`: what a renderer costs until its first frame is
//! encoded, step by step for each graphics API here, then a file's picture as
//! the app draws it after every open and save. With a folder, the pictures are
//! written there, to compare two builds.

use cad_core::ids::{ElementKind, ObjectName};
use cad_render::renderer::{Renderer, RendererConfig};
use cad_render::scene::{MeshData, RenderObject};
use cad_render::thumbnail::pictures_png;
use cad_render::{PickId, Scene};
use std::future::Future;
use std::time::Instant;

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

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(out) = future.as_mut().poll(&mut cx) {
            return out;
        }
        std::thread::yield_now();
    }
}

fn main() {
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1e3;
    for (name, backends) in [
        ("any", wgpu::Backends::all()),
        ("vulkan", wgpu::Backends::VULKAN),
        ("dx12", wgpu::Backends::DX12),
    ] {
        let t = Instant::now();
        let mut d = wgpu::InstanceDescriptor::new_without_display_handle();
        d.backends = backends;
        let instance = wgpu::Instance::new(d);
        let made = ms(t);
        let t = Instant::now();
        let Ok(adapter) =
            block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        else {
            println!("{name:10} no adapter");
            continue;
        };
        let found = ms(t);
        let t = Instant::now();
        let Ok((device, queue)) = block_on(adapter.request_device(&Default::default())) else {
            println!("{name:10} no device");
            continue;
        };
        let opened = ms(t);
        let t = Instant::now();
        let mut renderer = Renderer::new(
            device.clone(),
            queue.clone(),
            RendererConfig {
                color_format: wgpu::TextureFormat::Rgba8Unorm,
            },
        );
        let pipelines = ms(t);
        let (empty, part) = (Scene::new(), cube());
        let theme = cad_theme::builtin::thumbnail();
        let camera = cad_render::thumbnail::camera_for(&part).expect("bounds");
        let target = device
            .create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: 256,
                    height: 256,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let t = Instant::now();
        renderer.render(&target, 256, 256, 1.0, &empty, &camera, &theme);
        let first = ms(t);
        let t = Instant::now();
        renderer.render(&target, 256, 256, 1.0, &part, &camera, &theme);
        let with_part = ms(t);
        let t = Instant::now();
        let second = Renderer::new(
            device.clone(),
            queue.clone(),
            RendererConfig {
                color_format: wgpu::TextureFormat::Rgba8Unorm,
            },
        );
        let again = ms(t);
        drop(second);
        let t = Instant::now();
        drop(renderer);
        drop(device);
        println!(
            "{name:10} {:?}: instance {made:.0} ms, adapter {found:.0}, device {opened:.0}, renderer {pipelines:.0}, an empty view {first:.0}, a part {with_part:.0}, another renderer {again:.0}, dropped {:.0}",
            adapter.get_info().backend,
            ms(t)
        );
    }
    let scene = cube();
    let folder = std::env::args().nth(1);
    for i in 0..6 {
        let t = Instant::now();
        let made = pictures_png(&scene, &[256, 1024]).expect("a picture");
        println!("pictures {i}: {:.0} ms", ms(t));
        if let Some(folder) = &folder {
            for (png, size) in made.iter().zip([256, 1024]) {
                std::fs::write(format!("{folder}/{i}-{size}.png"), png).expect("written");
            }
        }
    }
}
