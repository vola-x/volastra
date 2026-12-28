//! A picture of a drawing's sheet off screen: as the
//! canvas draws it, on a device of its own with no window.

use crate::sheet::{LineWeights, SheetCamera, SheetRenderer, SheetScene};
use crate::thumbnail::ThumbnailError;
use cad_theme::Rgba;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// `scene` as `camera` sees it on `paper`, `size` pixels wide and tall, as
/// RGBA, rows top to bottom; lines as wide as on paper.
pub fn sheet_pixels(
    scene: &SheetScene,
    camera: &SheetCamera,
    size: [u32; 2],
    paper: Rgba,
) -> Result<Vec<u8>, ThumbnailError> {
    let [width, height] = size.map(|n| n.max(1));
    let (device, queue) = crate::thumbnail::device()?;
    let mut renderer = SheetRenderer::new(device.clone(), queue.clone(), FORMAT);
    let extent = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sheet-picture"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    renderer.render(
        &view,
        width,
        height,
        1.0,
        scene,
        camera,
        paper,
        LineWeights::PAPER,
    );
    // a row is read back in whole 256 bytes
    let row = width * 4;
    let read = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sheet-picture-readback"),
        size: u64::from(read) * u64::from(height),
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
                rows_per_image: Some(height),
            },
        },
        extent,
    );
    queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    buffer.map_async(wgpu::MapMode::Read, .., move |r| {
        let _ = tx.send(r);
    });
    let gpu = |e: String| ThumbnailError::NoGpu(e);
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| gpu(e.to_string()))?;
    rx.recv()
        .map_err(|e| gpu(e.to_string()))?
        .map_err(|e| gpu(e.to_string()))?;
    let mapped = buffer.get_mapped_range(..);
    Ok(mapped
        .chunks_exact(read as usize)
        .flat_map(|r| &r[..row as usize])
        .copied()
        .collect())
}
