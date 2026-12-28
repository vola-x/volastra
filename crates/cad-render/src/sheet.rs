//! The 2D drawing canvas: sheets drawn with wgpu (the screen half of "one
//! display list for screen and files").
//!
//! The canvas world is paper millimetres, x right, y **down** (sheet 1's
//! top-left at the origin), the way SVG and PDF lay a page out, so the
//! display list needs no flip on its way to either.
//!
//! - [`SheetCamera`]: pan and zoom over the paper, and the pixel <-> mm
//!   mapping the view needs for pointer input (f64 on the CPU).
//! - [`SheetScene`]: ordered [`SheetLayer`]s of filled triangles and wide
//!   lines. Layers are the unit of upload: the big static one (the sheet's
//!   geometry) goes to the GPU once and stays, small ones (hover, selection,
//!   tool previews) can change every frame for the cost of their own size.
//! - [`SheetRenderer`]: two pipelines (triangles, instanced line quads),
//!   4x MSAA resolved into the caller's target. Like [`crate::Renderer`] it
//!   borrows GPUI's device and queue and never creates them.
//!
//! Colours come in from the caller (theme tokens converted with
//! `Rgba::to_array`), straight alpha, written as-is into the target the way
//! the 3D renderer does: GPUI's targets are `Bgra8Unorm`, so values are
//! sRGB-encoded and blending happens in that space.

use cad_theme::Rgba;
use std::borrow::Cow;

const SHADER: &str = include_str!("shaders/sheet.wgsl");
/// MSAA sample count when the target format allows it.
const MSAA_SAMPLES: u32 = 4;

// ------------------------------------------------------------------ camera

/// Where the canvas looks: the paper point at the view centre and the zoom.
/// Sizes and pointer positions are logical pixels from the view's top-left,
/// y down (GPUI's), so the mapping has no flip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetCamera {
    /// Paper mm at the centre of the view.
    pub center: [f64; 2],
    /// Logical pixels per paper mm.
    pub px_per_mm: f64,
}

impl Default for SheetCamera {
    fn default() -> Self {
        Self {
            center: [0.0, 0.0],
            px_per_mm: 1.0,
        }
    }
}

impl SheetCamera {
    /// Furthest out: a whole run of A0 sheets still fits a window.
    pub const MIN_PX_PER_MM: f64 = 0.01;
    /// Furthest in: a 0.01 mm detail is ten pixels across. f32 vertex
    /// positions run out of precision not far beyond this.
    pub const MAX_PX_PER_MM: f64 = 1000.0;
    /// 100% zoom: paper at its own size on a 96 dpi screen (the zoom the
    /// status bar calls 100%).
    pub const ACTUAL_SIZE_PX_PER_MM: f64 = 96.0 / 25.4;

    pub fn new(center: [f64; 2], px_per_mm: f64) -> Self {
        Self {
            center,
            px_per_mm: px_per_mm.clamp(Self::MIN_PX_PER_MM, Self::MAX_PX_PER_MM),
        }
    }

    /// Paper mm to logical pixels in a view `width` x `height`.
    pub fn world_to_px(&self, p: [f64; 2], width: f64, height: f64) -> [f64; 2] {
        [
            (p[0] - self.center[0]) * self.px_per_mm + 0.5 * width,
            (p[1] - self.center[1]) * self.px_per_mm + 0.5 * height,
        ]
    }

    /// Logical pixels in a view `width` x `height` to paper mm.
    pub fn px_to_world(&self, px: [f64; 2], width: f64, height: f64) -> [f64; 2] {
        [
            (px[0] - 0.5 * width) / self.px_per_mm + self.center[0],
            (px[1] - 0.5 * height) / self.px_per_mm + self.center[1],
        ]
    }

    /// Zooms by `factor` (> 1 zooms in) about the pixel (`px`, `py`), which
    /// keeps the paper point under it there: the wheel zooms where the
    /// pointer is. The zoom is clamped to [`Self::MIN_PX_PER_MM`] ..
    /// [`Self::MAX_PX_PER_MM`]; the point still stays put at the limits.
    pub fn zoom_at(&mut self, factor: f64, px: f64, py: f64, width: f64, height: f64) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let anchor = self.px_to_world([px, py], width, height);
        self.px_per_mm = (self.px_per_mm * factor).clamp(Self::MIN_PX_PER_MM, Self::MAX_PX_PER_MM);
        self.center = [
            anchor[0] - (px - 0.5 * width) / self.px_per_mm,
            anchor[1] - (py - 0.5 * height) / self.px_per_mm,
        ];
    }

    /// Moves the view so the paper follows a pointer drag of (`dx`, `dy`)
    /// logical pixels.
    pub fn pan_by_pixels(&mut self, dx: f64, dy: f64) {
        self.center[0] -= dx / self.px_per_mm;
        self.center[1] -= dy / self.px_per_mm;
    }

    /// Centres `bounds_mm` (`[min, max]`) and zooms so it fills the view
    /// with `margin_px` logical pixels to spare on every side. A degenerate
    /// box (a point) only centres; a view too small for the margin fits
    /// without it.
    pub fn fit(&mut self, bounds_mm: [[f64; 2]; 2], width: f64, height: f64, margin_px: f64) {
        let [min, max] = bounds_mm;
        self.center = [0.5 * (min[0] + max[0]), 0.5 * (min[1] + max[1])];
        let size = [(max[0] - min[0]).abs(), (max[1] - min[1]).abs()];
        let avail = |extent: f64| {
            let inner = extent - 2.0 * margin_px;
            if inner > 0.0 { inner } else { extent.max(1.0) }
        };
        let fits = [(avail(width), size[0]), (avail(height), size[1])]
            .into_iter()
            .filter(|&(_, s)| s > 0.0)
            .map(|(a, s)| a / s)
            .fold(f64::INFINITY, f64::min);
        if fits.is_finite() {
            self.px_per_mm = fits.clamp(Self::MIN_PX_PER_MM, Self::MAX_PX_PER_MM);
        }
    }

    /// The paper rectangle (`[min, max]`, mm) a view `width` x `height`
    /// shows, for culling and for drawing only the grid that is on screen.
    pub fn visible_bounds(&self, width: f64, height: f64) -> [[f64; 2]; 2] {
        [
            self.px_to_world([0.0, 0.0], width, height),
            self.px_to_world([width, height], width, height),
        ]
    }
}

// ------------------------------------------------------------------- scene

/// A corner of a filled triangle. Laid out as the GPU reads it, so a layer
/// uploads without being converted.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SheetVertex {
    /// Paper mm.
    pub pos: [f32; 2],
    /// Straight-alpha colour, as `Rgba::to_array` gives it.
    pub color: [f32; 4],
}

/// One stroke segment. Laid out as the GPU reads it (one instance each).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SheetLine {
    /// Paper mm.
    pub a: [f32; 2],
    /// Paper mm.
    pub b: [f32; 2],
    /// Paper mm, or logical pixels with [`SheetLine::PIXEL_WIDTH`]. How wide
    /// a line in mm is on screen is the frame's [`LineWeights`].
    pub width: f32,
    /// Straight-alpha colour, as `Rgba::to_array` gives it.
    pub color: [f32; 4],
    /// [`SheetLine::PIXEL_WIDTH`], [`SheetLine::ROUND_CAPS`],
    /// [`SheetLine::BUTT_CAPS`]; neither cap flag means square caps.
    pub flags: u32,
}

impl SheetLine {
    /// `width` is logical pixels, not mm: UI furniture (hover outlines,
    /// guides) that stays the same on screen at any zoom.
    pub const PIXEL_WIDTH: u32 = 1;
    /// Round ends. Joined segments of a curve meet without a notch at any
    /// angle; overlapping ends only show with see-through colours.
    pub const ROUND_CAPS: u32 = 2;
    /// Ends cut square at the end points, for dashes that must stop exactly.
    /// Without either cap flag the ends project by half the width (square
    /// caps), so the corners of a rectangle close.
    pub const BUTT_CAPS: u32 = 4;

    pub fn new(a: [f32; 2], b: [f32; 2], width: f32, color: [f32; 4], flags: u32) -> Self {
        Self {
            a,
            b,
            width,
            color,
            flags,
        }
    }

    /// The width this line is drawn at, in logical pixels, with the same
    /// rule as the shader: hit tests use it so the pick tolerance matches
    /// what is on screen.
    pub fn width_px(&self, camera: &SheetCamera, weights: LineWeights) -> f32 {
        if self.flags & Self::PIXEL_WIDTH != 0 {
            self.width
        } else {
            (self.width * weights.px_per_mm(camera)).max(weights.min_px)
        }
    }
}

/// How wide a line whose width is paper mm is drawn on screen: one rule for
/// the whole frame, passed to [`SheetRenderer::render`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineWeights {
    /// Logical pixels per mm of a line's width, whatever the camera's zoom;
    /// `None` takes the camera's, so a line is as wide as on paper and grows
    /// as the view zooms in.
    pub fixed_px_per_mm: Option<f32>,
    /// The thinnest a line in mm is drawn, logical pixels: a hairline
    /// stays visible however far out the view is.
    pub min_px: f32,
}

impl LineWeights {
    /// Lines as wide on screen as at 100% zoom (paper at 96 dpi), at every
    /// zoom: zoomed in on fine detail they stay as thin, so the detail
    /// still shows, thick and thin lines keeping their ratio (line
    /// weights on screen). The drawing canvas's; the exports keep
    /// paper's widths.
    pub const SCREEN: Self = Self {
        fixed_px_per_mm: Some(SheetCamera::ACTUAL_SIZE_PX_PER_MM as f32),
        min_px: 1.0,
    };
    /// Lines as wide as on paper at the camera's zoom, never thinner than a
    /// logical pixel.
    pub const PAPER: Self = Self {
        fixed_px_per_mm: None,
        min_px: 1.0,
    };

    /// Logical pixels per mm of a line's width under `camera`.
    pub fn px_per_mm(&self, camera: &SheetCamera) -> f32 {
        self.fixed_px_per_mm.unwrap_or(camera.px_per_mm as f32)
    }
}

/// One batch of the scene, uploaded as a unit. Within a layer all triangles
/// draw first, then all lines.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SheetLayer {
    /// Bump it whenever the contents change: the renderer re-uploads a
    /// layer only when its version or one of its lengths differs from what
    /// it uploaded last. A counter shared by all layers is simplest.
    pub version: u64,
    /// A triangle list, three vertices per triangle; a trailing partial
    /// triangle is ignored.
    pub triangles: Vec<SheetVertex>,
    pub lines: Vec<SheetLine>,
}

impl SheetLayer {
    pub fn new(version: u64) -> Self {
        Self {
            version,
            ..Self::default()
        }
    }

    /// Empties the layer for rebuilding, keeping its allocations.
    pub fn clear(&mut self, version: u64) {
        self.version = version;
        self.triangles.clear();
        self.lines.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.triangles.len() < 3 && self.lines.is_empty()
    }

    pub fn push_triangle(&mut self, a: [f32; 2], b: [f32; 2], c: [f32; 2], color: [f32; 4]) {
        self.triangles
            .extend([a, b, c].into_iter().map(|pos| SheetVertex { pos, color }));
    }

    /// An axis-aligned filled rectangle between two corners (paper, a view's
    /// background, a selection box).
    pub fn push_rect(&mut self, min: [f32; 2], max: [f32; 2], color: [f32; 4]) {
        let (x0, y0, x1, y1) = (min[0], min[1], max[0], max[1]);
        self.push_triangle([x0, y0], [x1, y0], [x1, y1], color);
        self.push_triangle([x0, y0], [x1, y1], [x0, y1], color);
    }

    /// A convex polygon, filled as a fan from its first point.
    pub fn push_convex(&mut self, points: &[[f32; 2]], color: [f32; 4]) {
        let Some((&first, rest)) = points.split_first() else {
            return;
        };
        for pair in rest.windows(2) {
            self.push_triangle(first, pair[0], pair[1], color);
        }
    }

    pub fn push_line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, color: [f32; 4], flags: u32) {
        self.lines.push(SheetLine::new(a, b, width, color, flags));
    }

    /// A stroke through `points`, one segment per pair, back to the start
    /// when `closed`. Use [`SheetLine::ROUND_CAPS`] for curves so the joins
    /// close at any angle.
    pub fn push_polyline(
        &mut self,
        points: &[[f32; 2]],
        closed: bool,
        width: f32,
        color: [f32; 4],
        flags: u32,
    ) {
        let segments = points.windows(2).map(|w| (w[0], w[1]));
        let closing = (closed && points.len() > 2).then(|| (points[points.len() - 1], points[0]));
        self.lines.extend(
            segments
                .chain(closing)
                .map(|(a, b)| SheetLine::new(a, b, width, color, flags)),
        );
    }
}

/// What the canvas draws, back to front.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SheetScene {
    pub layers: Vec<SheetLayer>,
}

/// What a layer's GPU buffers hold: compared with the scene's layer to
/// decide whether to upload it again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LayerStamp {
    version: u64,
    triangles: usize,
    lines: usize,
}

impl LayerStamp {
    fn of(layer: &SheetLayer) -> Self {
        Self {
            version: layer.version,
            triangles: layer.triangles.len(),
            lines: layer.lines.len(),
        }
    }
}

// ---------------------------------------------------------------- renderer

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    center: [f32; 2],
    viewport: [f32; 2],
    px_per_mm: f32,
    dpr: f32,
    min_line: f32,
    line_px_per_mm: f32,
}

impl Globals {
    /// The frame's uniforms: everything zoom and pan change, so moving the
    /// view never touches the layers' buffers.
    fn new(camera: &SheetCamera, size: (u32, u32), scale: f32, weights: LineWeights) -> Self {
        Self {
            center: [camera.center[0] as f32, camera.center[1] as f32],
            viewport: [size.0 as f32, size.1 as f32],
            px_per_mm: (camera.px_per_mm * scale as f64) as f32,
            dpr: scale,
            min_line: weights.min_px.max(0.0) * scale,
            line_px_per_mm: weights.px_per_mm(camera) * scale,
        }
    }
}

/// A vertex buffer that grows and is rewritten in place, so a dynamic
/// layer changing every frame does not allocate on the GPU every frame.
#[derive(Default)]
struct GrowBuffer {
    buffer: Option<wgpu::Buffer>,
    /// Elements in the buffer that draw.
    count: u32,
}

impl GrowBuffer {
    fn upload<T: bytemuck::Pod>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        data: &[T],
    ) {
        let stride = std::mem::size_of::<T>() as u64;
        let max = device.limits().max_buffer_size;
        let mut len = data.len() as u64;
        if len * stride > max {
            log::warn!(
                "sheet renderer: {label} has {len} elements, more than one buffer holds; drawing {}",
                max / stride
            );
            len = max / stride;
        }
        let data = &data[..len as usize];
        self.count = u32::try_from(len).unwrap_or(u32::MAX);
        if data.is_empty() {
            return;
        }
        let bytes: &[u8] = bytemuck::cast_slice(data);
        let needed = bytes.len() as u64;
        if self.buffer.as_ref().is_none_or(|b| b.size() < needed) {
            // Half again as much, so a layer growing a little each frame
            // (a tool preview) does not reallocate every frame.
            let capacity = (needed + needed / 2).next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT);
            self.buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: capacity.min(max),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        // Just made or big enough.
        let buffer = self.buffer.as_ref().unwrap();
        queue.write_buffer(buffer, 0, bytes);
    }
}

#[derive(Default)]
struct GpuLayer {
    stamp: Option<LayerStamp>,
    triangles: GrowBuffer,
    lines: GrowBuffer,
}

struct Target {
    size: (u32, u32),
    /// The multisampled colour target, resolved into the caller's view;
    /// `None` when the format cannot be multisampled.
    msaa_view: Option<wgpu::TextureView>,
}

/// Draws a [`SheetScene`] through a [`SheetCamera`] into a texture the UI
/// owns. Keeps the layers' GPU buffers between frames.
pub struct SheetRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    color_format: wgpu::TextureFormat,
    sample_count: u32,
    triangle_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    globals_buffer: wgpu::Buffer,
    globals_bind_group: wgpu::BindGroup,
    layers: Vec<GpuLayer>,
    target: Option<Target>,
    uploads: u64,
}

impl SheetRenderer {
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        color_format: wgpu::TextureFormat,
    ) -> Self {
        let features = color_format.guaranteed_format_features(device.features());
        let msaa = wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4
            | wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE;
        let sample_count = if features.flags.contains(msaa) {
            MSAA_SAMPLES
        } else {
            log::warn!(
                "sheet renderer: {color_format:?} cannot be multisampled; drawing without MSAA"
            );
            1
        };

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cad-sheet"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(SHADER)),
        });
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cad-sheet-globals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cad-sheet-layout"),
            bind_group_layouts: &[Some(&globals_layout)],
            immediate_size: 0,
        });
        let triangle_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SheetVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4],
        };
        let line_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SheetLine>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![
                0 => Float32x2, 1 => Float32x2, 2 => Float32, 3 => Float32x4, 4 => Uint32
            ],
        };
        let make = |label: &str,
                    vs: &str,
                    fs: &str,
                    layout: wgpu::VertexBufferLayout,
                    topology: wgpu::PrimitiveTopology| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[layout],
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState {
                    count: sample_count,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: color_format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let triangle_pipeline = make(
            "cad-sheet-triangles",
            "vs_tri",
            "fs_tri",
            triangle_layout,
            wgpu::PrimitiveTopology::TriangleList,
        );
        // a line's four corners once each: a list of its two triangles runs
        // the vertex shader for six
        let line_pipeline = make(
            "cad-sheet-lines",
            "vs_line",
            "fs_line",
            line_layout,
            wgpu::PrimitiveTopology::TriangleStrip,
        );

        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cad-sheet-globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cad-sheet-globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buffer.as_entire_binding(),
            }],
        });

        Self {
            device,
            queue,
            color_format,
            sample_count,
            triangle_pipeline,
            line_pipeline,
            globals_buffer,
            globals_bind_group,
            layers: Vec::new(),
            target: None,
            uploads: 0,
        }
    }

    pub fn color_format(&self) -> wgpu::TextureFormat {
        self.color_format
    }

    /// 4, or 1 when the colour format cannot be multisampled.
    pub fn sample_count(&self) -> u32 {
        self.sample_count
    }

    /// How many layer uploads this renderer has done, for tests and for
    /// spotting a caller that bumps versions every frame by mistake.
    pub fn upload_count(&self) -> u64 {
        self.uploads
    }

    fn ensure_target(&mut self, width: u32, height: u32) {
        let size = (width.max(1), height.max(1));
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let msaa_view = (self.sample_count > 1).then(|| {
            self.device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("cad-sheet-msaa"),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: self.sample_count,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.color_format,
                    // Only ever resolved, never stored: memoryless on
                    // Apple GPUs, so 4x samples cost no memory there.
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TRANSIENT,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        });
        self.target = Some(Target { size, msaa_view });
    }

    /// Uploads the layers that changed since the last frame and drops the
    /// buffers of layers the scene no longer has.
    fn upload_layers(&mut self, scene: &SheetScene) {
        self.layers.truncate(scene.layers.len());
        self.layers
            .resize_with(scene.layers.len(), GpuLayer::default);
        for (gpu, layer) in self.layers.iter_mut().zip(&scene.layers) {
            let stamp = LayerStamp::of(layer);
            if gpu.stamp == Some(stamp) {
                continue;
            }
            let whole = layer.triangles.len() - layer.triangles.len() % 3;
            gpu.triangles.upload(
                &self.device,
                &self.queue,
                "cad-sheet-triangles",
                &layer.triangles[..whole],
            );
            gpu.lines
                .upload(&self.device, &self.queue, "cad-sheet-lines", &layer.lines);
            gpu.stamp = Some(stamp);
            self.uploads += 1;
        }
    }

    /// Draws `scene` into `target`, a colour view of `width` x `height`
    /// device pixels in the format given to [`SheetRenderer::new`], cleared
    /// to `clear` first. `scale` is device pixels per logical pixel (the
    /// camera and pixel widths are logical); `weights` is how wide lines in
    /// mm are drawn.
    ///
    /// Pan and zoom only rewrite a 32-byte uniform; a layer is re-uploaded
    /// only when its `version` or a length changed.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        scale: f32,
        scene: &SheetScene,
        camera: &SheetCamera,
        clear: Rgba,
        weights: LineWeights,
    ) {
        self.ensure_target(width, height);
        self.upload_layers(scene);
        // ensure_target just made it.
        let t = self.target.as_ref().unwrap();
        let globals = Globals::new(camera, t.size, scale.max(0.5), weights);
        self.queue
            .write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("cad-sheet-frame"),
            });
        {
            let (view, resolve_target, store) = match &t.msaa_view {
                Some(msaa) => (msaa, Some(target), wgpu::StoreOp::Discard),
                None => (target, None, wgpu::StoreOp::Store),
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cad-sheet"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: clear.r as f64,
                            g: clear.g as f64,
                            b: clear.b as f64,
                            a: clear.a as f64,
                        }),
                        store,
                    },
                    depth_slice: None,
                })],
                ..Default::default()
            });
            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            for gpu in &self.layers {
                if let Some(buffer) = &gpu.triangles.buffer
                    && gpu.triangles.count > 0
                {
                    pass.set_pipeline(&self.triangle_pipeline);
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..gpu.triangles.count, 0..1);
                }
                if let Some(buffer) = &gpu.lines.buffer
                    && gpu.lines.count > 0
                {
                    pass.set_pipeline(&self.line_pipeline);
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..4, 0..gpu.lines.count);
                }
            }
        }
        self.queue.submit([encoder.finish()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

    fn close(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
    }

    #[test]
    fn centre_maps_to_the_middle_of_the_view_y_down() {
        let cam = SheetCamera::new([100.0, 50.0], 2.0);
        assert!(close(
            cam.world_to_px([100.0, 50.0], 800.0, 600.0),
            [400.0, 300.0]
        ));
        // further down the paper is further down the screen
        assert!(close(
            cam.world_to_px([110.0, 60.0], 800.0, 600.0),
            [420.0, 320.0]
        ));
    }

    #[test]
    fn pixel_and_world_round_trip() {
        let cam = SheetCamera::new([12.5, -3.0], 3.7);
        for p in [[0.0, 0.0], [297.0, 210.0], [-40.0, 1000.0]] {
            let px = cam.world_to_px(p, 1024.0, 768.0);
            assert!(close(cam.px_to_world(px, 1024.0, 768.0), p));
        }
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor() {
        let mut cam = SheetCamera::new([100.0, 100.0], 1.0);
        let (w, h) = (800.0, 600.0);
        let cursor = [123.0, 456.0];
        let before = cam.px_to_world(cursor, w, h);
        cam.zoom_at(2.5, cursor[0], cursor[1], w, h);
        assert_eq!(cam.px_per_mm, 2.5);
        assert!(close(cam.px_to_world(cursor, w, h), before));
        cam.zoom_at(0.1, cursor[0], cursor[1], w, h);
        assert!(close(cam.px_to_world(cursor, w, h), before));
    }

    #[test]
    fn zoom_clamps_and_still_keeps_the_point() {
        let mut cam = SheetCamera::new([0.0, 0.0], 500.0);
        let before = cam.px_to_world([10.0, 20.0], 100.0, 100.0);
        cam.zoom_at(100.0, 10.0, 20.0, 100.0, 100.0);
        assert_eq!(cam.px_per_mm, SheetCamera::MAX_PX_PER_MM);
        assert!(close(cam.px_to_world([10.0, 20.0], 100.0, 100.0), before));
        cam.zoom_at(1e-9, 10.0, 20.0, 100.0, 100.0);
        assert_eq!(cam.px_per_mm, SheetCamera::MIN_PX_PER_MM);
        let unchanged = cam;
        cam.zoom_at(0.0, 1.0, 1.0, 100.0, 100.0);
        cam.zoom_at(f64::NAN, 1.0, 1.0, 100.0, 100.0);
        assert_eq!(cam, unchanged);
    }

    #[test]
    fn pan_moves_the_paper_with_the_pointer() {
        let mut cam = SheetCamera::new([50.0, 50.0], 4.0);
        let grabbed = cam.px_to_world([200.0, 200.0], 800.0, 600.0);
        cam.pan_by_pixels(40.0, -20.0);
        assert!(close(
            cam.px_to_world([240.0, 180.0], 800.0, 600.0),
            grabbed
        ));
    }

    #[test]
    fn fit_fills_the_view_inside_the_margin() {
        // A3 landscape into 1000 x 600 with 20 px margins: height limits.
        let mut cam = SheetCamera::default();
        cam.fit([[0.0, 0.0], [420.0, 297.0]], 1000.0, 600.0, 20.0);
        assert!(close(cam.center, [210.0, 148.5]));
        assert!((cam.px_per_mm - 560.0 / 297.0).abs() < 1e-12);
        let tl = cam.world_to_px([0.0, 0.0], 1000.0, 600.0);
        let br = cam.world_to_px([420.0, 297.0], 1000.0, 600.0);
        assert!((tl[1] - 20.0).abs() < 1e-9 && (br[1] - 580.0).abs() < 1e-9);
        assert!(tl[0] > 20.0 && br[0] < 980.0);
        // inverted corners fit the same
        let mut other = SheetCamera::default();
        other.fit([[420.0, 297.0], [0.0, 0.0]], 1000.0, 600.0, 20.0);
        assert_eq!(other, cam);
    }

    #[test]
    fn fit_degenerate_bounds() {
        let mut cam = SheetCamera::new([0.0, 0.0], 3.0);
        cam.fit([[5.0, 6.0], [5.0, 6.0]], 800.0, 600.0, 10.0);
        assert!(close(cam.center, [5.0, 6.0]));
        assert_eq!(cam.px_per_mm, 3.0);
        // a horizontal line fits by its width alone
        cam.fit([[0.0, 0.0], [100.0, 0.0]], 800.0, 600.0, 0.0);
        assert_eq!(cam.px_per_mm, 8.0);
        // a view smaller than its margins still fits, without them
        cam.fit([[0.0, 0.0], [10.0, 10.0]], 30.0, 30.0, 20.0);
        assert_eq!(cam.px_per_mm, 3.0);
    }

    #[test]
    fn visible_bounds_cover_the_view() {
        let cam = SheetCamera::new([100.0, 50.0], 2.0);
        let [min, max] = cam.visible_bounds(800.0, 600.0);
        assert!(close(min, [-100.0, -100.0]));
        assert!(close(max, [300.0, 200.0]));
    }

    #[test]
    fn gpu_layouts_match_the_shader() {
        // sheet.wgsl reads these at fixed offsets; a field reordered here
        // would draw garbage rather than fail.
        assert_eq!(std::mem::size_of::<SheetVertex>(), 24);
        assert_eq!(std::mem::size_of::<SheetLine>(), 40);
        assert_eq!(std::mem::offset_of!(SheetLine, width), 16);
        assert_eq!(std::mem::offset_of!(SheetLine, color), 20);
        assert_eq!(std::mem::offset_of!(SheetLine, flags), 36);
        assert_eq!(std::mem::size_of::<Globals>(), 32);
    }

    #[test]
    fn globals_are_in_device_pixels() {
        let cam = SheetCamera::new([10.0, 20.0], 3.0);
        let g = Globals::new(&cam, (1600, 1200), 2.0, LineWeights::PAPER);
        assert_eq!(g.center, [10.0, 20.0]);
        assert_eq!(g.viewport, [1600.0, 1200.0]);
        assert_eq!(g.px_per_mm, 6.0);
        assert_eq!(g.dpr, 2.0);
        assert_eq!(g.min_line, 2.0);
        assert_eq!(g.line_px_per_mm, 6.0);
        let fixed = LineWeights {
            fixed_px_per_mm: Some(4.0),
            min_px: -3.0,
        };
        let g = Globals::new(&cam, (1, 1), 2.0, fixed);
        assert_eq!(g.min_line, 0.0);
        assert_eq!(g.line_px_per_mm, 8.0, "the camera's zoom left out");
    }

    #[test]
    fn line_width_follows_the_shader_rule() {
        let cam = SheetCamera::new([0.0, 0.0], 4.0);
        let near = SheetCamera::new([0.0, 0.0], 100.0);
        let paper = LineWeights::PAPER;
        let mm = SheetLine::new([0.0, 0.0], [1.0, 0.0], 0.5, RED, 0);
        assert_eq!(mm.width_px(&cam, paper), 2.0);
        let hair = SheetLine::new([0.0, 0.0], [1.0, 0.0], 0.05, RED, 0);
        assert_eq!(hair.width_px(&cam, paper), 1.0);
        let px = SheetLine::new([0.0, 0.0], [1.0, 0.0], 3.0, RED, SheetLine::PIXEL_WIDTH);
        assert_eq!(px.width_px(&cam, paper), 3.0);
        assert_eq!(px.width_px(&near, paper), 3.0);
        // on screen, a line in mm is as wide zoomed in as at 100%
        let screen = LineWeights::SCREEN;
        let actual = SheetCamera::new([0.0, 0.0], SheetCamera::ACTUAL_SIZE_PX_PER_MM);
        let thick = SheetLine::new([0.0, 0.0], [1.0, 0.0], 2.0, RED, 0);
        assert_eq!(
            thick.width_px(&near, screen),
            thick.width_px(&actual, screen)
        );
        assert_eq!(
            thick.width_px(&near, screen),
            thick.width_px(&actual, paper)
        );
        assert!(thick.width_px(&near, paper) > 25.0 * thick.width_px(&near, screen));
    }

    #[test]
    fn layer_builders() {
        let mut layer = SheetLayer::new(1);
        assert!(layer.is_empty());
        layer.push_rect([0.0, 0.0], [2.0, 1.0], RED);
        assert_eq!(layer.triangles.len(), 6);
        assert!(layer.triangles.iter().all(|v| v.color == RED));
        // the two triangles cover the rectangle: their areas add up
        let area: f32 = layer
            .triangles
            .chunks(3)
            .map(|t| {
                let (a, b, c) = (t[0].pos, t[1].pos, t[2].pos);
                0.5 * ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs()
            })
            .sum();
        assert_eq!(area, 2.0);

        layer.push_convex(
            &[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [-1.0, 0.5]],
            RED,
        );
        assert_eq!(layer.triangles.len(), 6 + 9);
        layer.push_convex(&[[0.0, 0.0], [1.0, 0.0]], RED);
        assert_eq!(layer.triangles.len(), 15);

        let square = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        layer.push_polyline(&square, false, 0.35, RED, SheetLine::ROUND_CAPS);
        assert_eq!(layer.lines.len(), 3);
        layer.push_polyline(&square, true, 0.35, RED, 0);
        assert_eq!(layer.lines.len(), 3 + 4);
        assert_eq!(layer.lines[6].a, [0.0, 1.0]);
        assert_eq!(layer.lines[6].b, [0.0, 0.0]);
        // two points closed is one segment, not a doubled one
        layer.push_polyline(&square[..2], true, 0.35, RED, 0);
        assert_eq!(layer.lines.len(), 8);
        layer.push_polyline(&square[..1], true, 0.35, RED, 0);
        assert_eq!(layer.lines.len(), 8);

        layer.clear(2);
        assert!(layer.is_empty());
        assert_eq!(layer.version, 2);
    }

    #[test]
    fn layers_reupload_on_version_or_length_change() {
        let mut layer = SheetLayer::new(7);
        layer.push_line([0.0, 0.0], [1.0, 1.0], 0.25, RED, 0);
        let uploaded = LayerStamp::of(&layer);
        assert_eq!(LayerStamp::of(&layer), uploaded);
        // same version, contents edited in place: kept (the caller's job)
        layer.lines[0].width = 1.0;
        assert_eq!(LayerStamp::of(&layer), uploaded);
        layer.push_line([0.0, 0.0], [2.0, 1.0], 0.25, RED, 0);
        assert_ne!(LayerStamp::of(&layer), uploaded);
        let mut bumped = SheetLayer::new(8);
        bumped.push_line([0.0, 0.0], [1.0, 1.0], 0.25, RED, 0);
        assert_ne!(LayerStamp::of(&bumped), uploaded);
    }
}
