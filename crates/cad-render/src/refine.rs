//! Refining the view while it is still (a trial for the
//! developer to look at). Faces are drawn one sample a pixel, so their
//! silhouettes and the edges between them step. Once a frame is drawn
//! from just what the last one was, the renderer draws it again a fraction
//! of a pixel aside, one shift a frame up to [`SAMPLES`], and shows the
//! mean of them in linear light (`refine.wgsl`): the steps smooth out
//! within a quarter of a second of the view stopping. Anything that
//! changes the frame (the camera, a hover, a selection, the part) starts
//! again from the frame as drawn plainly; once every sample is in and
//! nothing changes, nothing is drawn at all.
//!
//! What a frame is drawn from is its [`Print`]: a hash of what the
//! renderer uploads for it (each object's uniform and mesh version, the
//! overlays and fills, the selection, the globals before the shift), so
//! no caller says what changed.

use std::hash::Hasher;

/// Frames a still view is refined over: the first as drawn, the rest
/// shifted.
pub const SAMPLES: u32 = 16;

/// The mean's format: linear light, enough bits for sixteen frames.
const SUM_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The `k`th frame's shift, in pixels: none for the first, then the
/// Halton (2, 3) points spread over the pixel round its centre.
pub fn jitter(k: u32) -> [f32; 2] {
    if k == 0 {
        return [0.0; 2];
    }
    [halton(k, 2) - 0.5, halton(k, 3) - 0.5]
}

fn halton(mut i: u32, base: u32) -> f32 {
    let (mut f, mut r) = (1.0, 0.0);
    while i > 0 {
        f /= base as f32;
        r += f * (i % base) as f32;
        i /= base;
    }
    r
}

/// A frame's inputs, hashed as they are uploaded: a word at a time
/// (FxHash's mix), fast enough for the overlays' bytes every frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Print(u64);

impl Print {
    pub fn new() -> Self {
        Print(0xcbf2_9ce4_8422_2325)
    }

    fn word(&mut self, w: u64) {
        self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for Print {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for c in &mut chunks {
            self.word(u64::from_le_bytes(c.try_into().expect("eight bytes")));
        }
        let rest = chunks.remainder();
        let mut last = [0u8; 8];
        last[..rest.len()].copy_from_slice(rest);
        self.word(u64::from_le_bytes(last) ^ (bytes.len() as u64) << 56);
    }

    fn write_u64(&mut self, n: u64) {
        self.word(n);
    }
}

/// What a frame draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Draw {
    /// The `k`th sample, shifted by `jitter(k)`, into the mean.
    Sample(u32),
    /// Every sample is in and nothing changed: the screen holds the mean.
    Done,
}

/// The mean and the frame drawn into it, at the target's size.
struct Targets {
    size: (u32, u32),
    frame: wgpu::TextureView,
    add_group: wgpu::BindGroup,
    sum: wgpu::TextureView,
    show_group: wgpu::BindGroup,
}

pub(crate) struct Refine {
    /// The print the samples are of.
    print: Option<u64>,
    /// Samples in the mean.
    samples: u32,
    add: wgpu::RenderPipeline,
    show: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    color_format: wgpu::TextureFormat,
    targets: Option<Targets>,
}

impl Refine {
    pub fn new(device: &wgpu::Device, color_format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cad-refine"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "shaders/refine.wgsl"
            ))),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cad-refine"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cad-refine"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |label: &str, fs: &str, format, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_full"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        // the mean takes the new frame at the blend constant, 1 / (k + 1)
        let mean = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Constant,
            dst_factor: wgpu::BlendFactor::OneMinusConstant,
            operation: wgpu::BlendOperation::Add,
        };
        let add = pipeline(
            "cad-refine-add",
            "fs_add",
            SUM_FORMAT,
            Some(wgpu::BlendState {
                color: mean,
                alpha: mean,
            }),
        );
        let show = pipeline("cad-refine-show", "fs_show", color_format, None);
        Self {
            print: None,
            samples: 0,
            add,
            show,
            layout,
            color_format,
            targets: None,
        }
    }

    /// What a frame drawn from `print` adds: the next sample, or nothing
    /// once they are all in. Another print starts again.
    pub fn next(&mut self, print: u64) -> Draw {
        if self.print != Some(print) {
            self.print = Some(print);
            self.samples = 0;
        }
        if self.samples >= SAMPLES {
            return Draw::Done;
        }
        self.samples += 1;
        Draw::Sample(self.samples - 1)
    }

    /// Samples are still to come: the caller asks for another frame.
    pub fn refining(&self) -> bool {
        self.print.is_some() && self.samples < SAMPLES
    }

    /// The frames are drawn into this, then added to the mean.
    pub fn frame(&mut self, device: &wgpu::Device, size: (u32, u32)) -> wgpu::TextureView {
        if self.targets.as_ref().is_none_or(|t| t.size != size) {
            self.targets = Some(self.make_targets(device, size));
            // a mean of another size is no mean of this
            self.print = None;
        }
        self.targets
            .as_ref()
            .expect("made just above")
            .frame
            .clone()
    }

    fn make_targets(&self, device: &wgpu::Device, size: (u32, u32)) -> Targets {
        let texture = |label, format| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let group = |label, view: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &self.layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                }],
            })
        };
        let frame = texture("cad-refine-frame", self.color_format);
        let sum = texture("cad-refine-sum", SUM_FORMAT);
        Targets {
            size,
            add_group: group("cad-refine-add", &frame),
            show_group: group("cad-refine-show", &sum),
            frame,
            sum,
        }
    }

    /// The `k`th sample, drawn into the frame, into the mean, and the mean
    /// onto `target`.
    pub fn finish(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, k: u32) {
        let Some(t) = &self.targets else { return };
        let pass = |encoder: &mut wgpu::CommandEncoder,
                    label: &str,
                    view: &wgpu::TextureView,
                    pipeline: &wgpu::RenderPipeline,
                    group: &wgpu::BindGroup,
                    weight: Option<f64>| {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            if let Some(w) = weight {
                pass.set_blend_constant(wgpu::Color {
                    r: w,
                    g: w,
                    b: w,
                    a: w,
                });
            }
            pass.draw(0..3, 0..1);
        };
        let weight = 1.0 / f64::from(k + 1);
        pass(
            encoder,
            "cad-refine-add",
            &t.sum,
            &self.add,
            &t.add_group,
            Some(weight),
        );
        pass(
            encoder,
            "cad-refine-show",
            target,
            &self.show,
            &t.show_group,
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hash::Hash;

    #[test]
    fn the_first_sample_is_unshifted_and_the_rest_cover_the_pixel() {
        assert_eq!(jitter(0), [0.0, 0.0]);
        let shifts: Vec<[f32; 2]> = (1..SAMPLES).map(jitter).collect();
        assert!(shifts.iter().all(|[x, y]| x.abs() < 0.5 && y.abs() < 0.5));
        // every quarter of the pixel has some
        for (sx, sy) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            assert!(shifts.iter().any(|[x, y]| x * sx > 0.0 && y * sy > 0.0));
        }
    }

    #[test]
    fn a_print_tells_frames_apart() {
        let print = |words: &[u64], bytes: &[u8]| {
            let mut p = Print::new();
            words.hash(&mut p);
            p.write(bytes);
            p.finish()
        };
        assert_eq!(print(&[1, 2], b"abc"), print(&[1, 2], b"abc"));
        assert_ne!(print(&[1, 2], b"abc"), print(&[2, 1], b"abc"));
        assert_ne!(print(&[1, 2], b"abc"), print(&[1, 2], b"abd"));
        // a trailing nought is not nothing
        assert_ne!(print(&[], b"ab"), print(&[], b"ab\0"));
    }
}
