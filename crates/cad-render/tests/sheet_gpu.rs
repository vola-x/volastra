//! The sheet renderer on a real GPU, headless: draws a small scene into an
//! offscreen texture and reads pixels back. Skips (passes, with a note on
//! stderr) where no adapter is available, such as a CI box without a GPU.

use cad_render::{LineWeights, SheetCamera, SheetLayer, SheetLine, SheetRenderer, SheetScene};
use cad_theme::Rgba;
use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

const SIZE: u32 = 64;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const WHITE: Rgba = Rgba::new(1.0, 1.0, 1.0, 1.0);

/// wgpu's native futures are ready at once or after a device poll; a busy
/// poll with a no-op waker saves a dependency on an executor.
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
            eprintln!("sheet_gpu: no wgpu adapter ({e}); skipping");
            return None;
        }
    };
    match block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())) {
        Ok(pair) => Some(pair),
        Err(e) => {
            eprintln!("sheet_gpu: no wgpu device ({e}); skipping");
            None
        }
    }
}

struct Offscreen {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

fn offscreen(device: &wgpu::Device) -> Offscreen {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sheet-test-target"),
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
    Offscreen { texture, view }
}

/// The target's pixels, RGBA8, row-major from the top-left.
fn read_back(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) -> Vec<[u8; 4]> {
    // 64 px * 4 bytes is already the 256-byte row alignment copies need.
    let row = SIZE * 4;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sheet-test-readback"),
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

fn px(pixels: &[[u8; 4]], x: u32, y: u32) -> [u8; 4] {
    pixels[(y * SIZE + x) as usize]
}

/// 64 x 64 logical pixels at scale 1, 4 px per mm, centred on (8, 8) mm:
/// the view shows paper 0..16 mm both ways, pixel = 4 * mm.
fn camera() -> SheetCamera {
    SheetCamera::new([8.0, 8.0], 4.0)
}

fn scene() -> SheetScene {
    let mut sheet = SheetLayer::new(1);
    // a filled square, 2..6 mm: pixels 8..24
    sheet.push_rect([2.0, 2.0], [6.0, 6.0], RED);
    // a vertical 1 mm line at x = 10 mm, 2..14 mm: pixels 38..42 across,
    // 8..56 down plus 2 px square caps
    sheet.push_line([10.0, 2.0], [10.0, 14.0], 1.0, BLUE, 0);
    // a 0.01 mm hairline at y = 13 mm (52 px), 1..6 mm: drawn at the 1 px
    // minimum; along a pixel centre so it covers whole pixels
    sheet.push_line(
        [1.0, 13.125],
        [6.0, 13.125],
        0.01,
        BLUE,
        SheetLine::BUTT_CAPS,
    );
    let mut hover = SheetLayer::new(1);
    // drawn after the sheet: covers the square's right half
    hover.push_rect([4.0, 2.0], [6.0, 6.0], GREEN);
    SheetScene {
        layers: vec![sheet, hover],
    }
}

#[test]
fn draws_triangles_and_lines_in_paper_mm() {
    let Some((device, queue)) = device() else {
        return;
    };
    let target = offscreen(&device);
    let mut renderer = SheetRenderer::new(device.clone(), queue.clone(), FORMAT);
    assert_eq!(
        renderer.sample_count(),
        4,
        "Rgba8Unorm multisamples everywhere"
    );
    let scene = scene();
    renderer.render(
        &target.view,
        SIZE,
        SIZE,
        1.0,
        &scene,
        &camera(),
        WHITE,
        LineWeights::PAPER,
    );
    let pixels = read_back(&device, &queue, &target.texture);

    assert_eq!(px(&pixels, 12, 12), [255, 0, 0, 255], "square, left half");
    assert_eq!(px(&pixels, 20, 12), [0, 255, 0, 255], "later layer over it");
    assert_eq!(
        px(&pixels, 40, 30),
        [0, 0, 255, 255],
        "inside the 1 mm line"
    );
    assert_eq!(px(&pixels, 39, 7), [0, 0, 255, 255], "in the square cap");
    assert_eq!(px(&pixels, 44, 30), [255, 255, 255, 255], "beside the line");
    assert_eq!(px(&pixels, 40, 60), [255, 255, 255, 255], "past the cap");
    assert_eq!(px(&pixels, 50, 50), [255, 255, 255, 255], "background");
    // the hairline: 0.04 px wide at this zoom, drawn at the 1 px minimum
    let hair = px(&pixels, 12, 52);
    assert!(hair[2] > 200 && hair[0] < 60, "hairline visible: {hair:?}");
    // the square's edge is anti-aliased by MSAA: a pixel the edge crosses
    // is a blend, not red or white
    let mut edge_scene = SheetScene::default();
    let mut layer = SheetLayer::new(1);
    layer.push_triangle([2.0, 2.0], [14.0, 2.0], [2.0, 14.0], RED);
    edge_scene.layers.push(layer);
    renderer.render(
        &target.view,
        SIZE,
        SIZE,
        1.0,
        &edge_scene,
        &camera(),
        WHITE,
        LineWeights::PAPER,
    );
    let pixels = read_back(&device, &queue, &target.texture);
    // the hypotenuse, x + y = 64 px, cuts pixel (32, 31) corner to corner
    let edge = px(&pixels, 32, 31);
    assert!(
        edge[1] > 20 && edge[1] < 235,
        "edge pixel blended: {edge:?}"
    );
}

#[test]
fn layers_upload_only_when_their_version_changes() {
    let Some((device, queue)) = device() else {
        return;
    };
    let target = offscreen(&device);
    let mut renderer = SheetRenderer::new(device.clone(), queue.clone(), FORMAT);
    let mut scene = scene();
    let draw = |r: &mut SheetRenderer, s: &SheetScene, cam: &SheetCamera| {
        r.render(
            &target.view,
            SIZE,
            SIZE,
            1.0,
            s,
            cam,
            WHITE,
            LineWeights::PAPER,
        );
    };
    draw(&mut renderer, &scene, &camera());
    assert_eq!(renderer.upload_count(), 2);
    // panning and zooming touch no layer
    let mut moved = camera();
    moved.zoom_at(2.0, 10.0, 10.0, SIZE as f64, SIZE as f64);
    draw(&mut renderer, &scene, &moved);
    assert_eq!(renderer.upload_count(), 2);

    // edited in place without a new version: the GPU keeps the old green
    scene.layers[1]
        .triangles
        .iter_mut()
        .for_each(|v| v.color = BLUE);
    draw(&mut renderer, &scene, &camera());
    assert_eq!(renderer.upload_count(), 2);
    assert_eq!(
        px(&read_back(&device, &queue, &target.texture), 20, 12),
        [0, 255, 0, 255]
    );
    // a new version uploads that layer only
    scene.layers[1].version = 2;
    draw(&mut renderer, &scene, &camera());
    assert_eq!(renderer.upload_count(), 3);
    assert_eq!(
        px(&read_back(&device, &queue, &target.texture), 20, 12),
        [0, 0, 255, 255]
    );
    // a layer dropped from the scene stops drawing
    scene.layers.truncate(1);
    draw(&mut renderer, &scene, &camera());
    assert_eq!(
        px(&read_back(&device, &queue, &target.texture), 20, 12),
        [255, 0, 0, 255]
    );
}
