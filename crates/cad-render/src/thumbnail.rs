//! A picture of a scene off screen: the PDM's thumbnails, committed with a
//! version and made as a release's
//! output. The scene from the isometric view, fitted, on a transparent
//! background, as PNG, in one look whatever the user's theme
//! (`cad_theme::builtin::thumbnail`): a thumbnail kept in the store
//! shows in every theme, on whatever it sits on, and a part's versions
//! look alike. Headless: a wgpu device of its own, so it runs
//! with no window (the outputs helper) as well as beside the app's
//! viewport.

use crate::camera::{Camera, StandardView};
use crate::renderer::{Renderer, RendererConfig};
use crate::scene::Scene;
use cad_theme::Theme;
use cad_words::render::thumbnail as words;
use glam::DVec3;
use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Why there is no picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThumbnailError {
    /// Nothing in the scene to draw.
    Empty,
    /// No GPU to draw with (a server without one).
    NoGpu(String),
    Encode(String),
}

impl std::fmt::Display for ThumbnailError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ThumbnailError::Empty => write!(f, "{}", words::THERE_IS_NOTHING_TO_DRAW),
            ThumbnailError::NoGpu(e) => write!(f, "{}", words::no_graphics_card_to_draw_with(e)),
            ThumbnailError::Encode(e) => {
                write!(f, "{}", words::the_picture_could_not_be_written(e))
            }
        }
    }
}

impl ThumbnailError {
    /// What the user reads, kept as the catalogue's words so it follows
    /// the language when shown later (its Display is the same words now).
    pub fn text(&self) -> cad_words::Text {
        match self {
            ThumbnailError::Empty => words::THERE_IS_NOTHING_TO_DRAW.into(),
            ThumbnailError::NoGpu(e) => words::no_graphics_card_to_draw_with(e),
            ThumbnailError::Encode(e) => words::the_picture_could_not_be_written(e),
        }
    }
}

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

/// The camera a thumbnail takes: isometric, the scene's bounds fitted.
pub fn camera_for(scene: &Scene) -> Option<Camera> {
    camera_to(scene, StandardView::Isometric)
}

/// A camera at a standard view, the scene's bounds fitted.
pub fn camera_to(scene: &Scene, view: StandardView) -> Option<Camera> {
    let [min, max] = scene.drawn_bounds()?;
    let mut c = Camera::default();
    c.set_view(view);
    let v = |p: [f32; 3]| DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
    c.fit(v(min), v(max));
    Some(c)
}

/// `scene` as `camera` sees it, drawn `size` pixels square as PNG on the
/// theme's background: what a script is given to look at.
pub fn view_png(
    scene: &Scene,
    camera: &Camera,
    size: u32,
    theme: &Theme,
) -> Result<Vec<u8>, ThumbnailError> {
    if scene.drawn_bounds().is_none() {
        return Err(ThumbnailError::Empty);
    }
    let (device, queue, mut renderer) = headless()?;
    let size = size.max(64);
    let pixels = draw(&device, &queue, &mut renderer, scene, camera, theme, size)?;
    png_of(pixels, size)
}

fn png_of(pixels: Vec<u8>, size: u32) -> Result<Vec<u8>, ThumbnailError> {
    let img = image::RgbaImage::from_raw(size, size, pixels)
        .ok_or_else(|| ThumbnailError::Encode(words::THE_PIXELS_DID_NOT_FIT.text().into()))?;
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png)
        .map_err(|e| ThumbnailError::Encode(e.to_string()))?;
    Ok(png.into_inner())
}

/// A device of its own, with no window, taking buffers as big as the GPU
/// takes: wgpu's own limits stop at 256 MiB, and a body meshed past that
/// was left out of the picture (the renderer leaves out what its device
/// cannot hold), where the window drew it.
pub(crate) fn device() -> Result<(wgpu::Device, wgpu::Queue), ThumbnailError> {
    let instance = wgpu::Instance::default();
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .map_err(|e| ThumbnailError::NoGpu(e.to_string()))?;
    let most = adapter.limits();
    let required_limits = wgpu::Limits {
        max_buffer_size: most.max_buffer_size,
        ..wgpu::Limits::default()
    };
    block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits,
        ..wgpu::DeviceDescriptor::default()
    }))
    .map_err(|e| ThumbnailError::NoGpu(e.to_string()))
}

/// A device and a renderer of its own, with no window.
fn headless() -> Result<(wgpu::Device, wgpu::Queue, Renderer), ThumbnailError> {
    let (device, queue) = device()?;
    let renderer = Renderer::new(
        device.clone(),
        queue.clone(),
        RendererConfig {
            color_format: FORMAT,
        },
    );
    Ok((device, queue, renderer))
}

/// `scene` drawn `size` pixels square (a multiple of 64) as PNG, its
/// background transparent, in the thumbnails' look.
pub fn thumbnail_png(scene: &Scene, size: u32) -> Result<Vec<u8>, ThumbnailError> {
    pictures_png(scene, &[size]).map(|mut v| v.remove(0))
}

/// `scene` drawn at each of `sizes` (a thumbnail and the large picture, 256
/// and 1024 px) as [`thumbnail_png`] draws it, on one device: making one is
/// most of the cost of a small picture.
pub fn pictures_png(scene: &Scene, sizes: &[u32]) -> Result<Vec<Vec<u8>>, ThumbnailError> {
    let theme = cad_theme::builtin::thumbnail();
    let camera = camera_for(scene).ok_or(ThumbnailError::Empty)?;
    let (device, queue, mut renderer) = headless()?;
    // drawn on black and on white: where they differ is how much of the
    // background shows through, which gives each pixel its alpha (the
    // edges' smoothing included) and its colour unblended
    let on = |bg: f32| {
        let mut t = theme.clone();
        t.cad.viewport_bg_top = cad_theme::Rgba::rgb(bg, bg, bg);
        t.cad.viewport_bg_bottom = t.cad.viewport_bg_top;
        t
    };
    let (black_theme, white_theme) = (on(0.0), on(1.0));
    let mut out = Vec::with_capacity(sizes.len());
    for &size in sizes {
        let size = size.max(64).div_ceil(64) * 64;
        let black = draw(
            &device,
            &queue,
            &mut renderer,
            scene,
            &camera,
            &black_theme,
            size,
        )?;
        let white = draw(
            &device,
            &queue,
            &mut renderer,
            scene,
            &camera,
            &white_theme,
            size,
        )?;
        out.push(png_of(unmatte(&black, &white), size)?);
    }
    Ok(out)
}

/// Each pixel's colour and alpha from the same picture on black and on
/// white: alpha is one less what the background added, the colour the
/// black one's over alpha.
fn unmatte(black: &[u8], white: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(black.len());
    for (b, w) in black.chunks_exact(4).zip(white.chunks_exact(4)) {
        let through = (0..3).map(|i| w[i] as f32 - b[i] as f32).sum::<f32>() / 3.0;
        let a = (1.0 - through / 255.0).clamp(0.0, 1.0);
        if a <= 0.0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        for &v in &b[..3] {
            out.push((v as f32 / a).round().clamp(0.0, 255.0) as u8);
        }
        out.push((a * 255.0).round() as u8);
    }
    out
}

/// `scene` drawn once into a texture of its own, read back as RGBA.
fn draw(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &mut Renderer,
    scene: &Scene,
    camera: &Camera,
    theme: &Theme,
    size: u32,
) -> Result<Vec<u8>, ThumbnailError> {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("thumbnail-target"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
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
    renderer.render(&view, size, size, 1.0, scene, camera, theme);
    // a row is read back in whole 256 bytes, so one that is not a multiple of
    // them comes with some to drop
    let row = size * 4;
    let read = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("thumbnail-readback"),
        size: u64::from(read) * u64::from(size),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(read),
                rows_per_image: Some(size),
            },
        },
        wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    buffer.map_async(wgpu::MapMode::Read, .., move |r| {
        let _ = tx.send(r);
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| ThumbnailError::NoGpu(e.to_string()))?;
    rx.recv()
        .map_err(|e| ThumbnailError::NoGpu(e.to_string()))?
        .map_err(|e| ThumbnailError::NoGpu(e.to_string()))?;
    let mapped = buffer.get_mapped_range(..);
    Ok(mapped
        .chunks_exact(read as usize)
        .flat_map(|r| &r[..row as usize])
        .copied()
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture's device holds buffers as big as its GPU does, not wgpu's
    /// 256 MiB, so a body meshed past that is drawn.
    #[test]
    fn a_pictures_device_takes_the_gpus_biggest_buffer() {
        let instance = wgpu::Instance::default();
        let Ok(adapter) =
            block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        else {
            eprintln!("no GPU here: nothing to hold");
            return;
        };
        let (device, _) = device().expect("a device");
        assert_eq!(
            device.limits().max_buffer_size,
            adapter.limits().max_buffer_size
        );
    }

    /// Background is clear, a solid pixel opaque, an edge's half-covered
    /// pixel half there in its own colour.
    #[test]
    fn the_background_comes_out_clear() {
        let black = [0, 0, 0, 255, 200, 100, 50, 255, 60, 40, 20, 255];
        let white = [255, 255, 255, 255, 200, 100, 50, 255, 188, 168, 148, 255];
        let out = unmatte(&black, &white);
        assert_eq!(&out[0..4], &[0, 0, 0, 0]);
        assert_eq!(&out[4..8], &[200, 100, 50, 255]);
        assert_eq!(out[11], 127);
        assert_eq!(&out[8..11], &[120, 80, 40]);
    }
}
