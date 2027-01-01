//! The scene's pipelines, made off the thread that draws.
//!
//! A pipeline's shaders are compiled as it is made: a few hundredths of a
//! second each where the graphics API takes them as source (Direct3D 12, and
//! any the first time a build of the app runs), and there are some thirty. Made
//! before the first frame, all of them, they held the window for half a second
//! and more as the app started. So each is made by whoever comes to it first:
//! one of the threads started with them, which go through them all, or the
//! frame that draws with it, which waits for no other.

use crate::effects;
use crate::renderer::{
    DEPTH_FORMAT, DataVertex, FillVertex, ID_FORMAT, LineInstance, MeshVertex, SOLID_COUNT_FORMAT,
};
use crate::renderer::{IMAGE_SHADER, RendererConfig, SHADER};
use std::borrow::Cow;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};

/// Something made by whoever asks for it first; the rest wait for it. A panic
/// in making it goes on in each that asks.
pub(crate) type Later<T> = Arc<LazyLock<T, Box<dyn FnOnce() -> T + Send>>>;

/// How many pipelines there are.
const PIPES: usize = 35;

/// `make` left for later.
pub(crate) fn later<T>(make: impl FnOnce() -> T + Send + 'static) -> Later<T> {
    Arc::new(LazyLock::new(Box::new(make)))
}

/// `make` left for a thread of its own, or for the first that needs it.
pub(crate) fn soon<T: Send + Sync + 'static>(
    make: impl FnOnce() -> T + Send + 'static,
) -> Later<T> {
    let made = later(make);
    let there = Arc::downgrade(&made);
    in_background(move || {
        if let Some(made) = there.upgrade() {
            LazyLock::force(&made);
        }
    });
    made
}

/// `work` on a thread, or not at all where none starts: what it would have
/// made is made as a frame needs it.
fn in_background(work: impl FnOnce() + Send + 'static) {
    let started = std::thread::Builder::new()
        .name("cad-pipelines".into())
        .spawn(work);
    if let Err(e) = started {
        log::warn!("no thread to make the view's pipelines ahead: {e}");
    }
}

/// What every pipeline is made from.
pub(crate) struct Kit {
    device: wgpu::Device,
    config: RendererConfig,
    shader: wgpu::ShaderModule,
    pub globals_layout: wgpu::BindGroupLayout,
    pub object_layout: wgpu::BindGroupLayout,
    pub clear_layout: wgpu::BindGroupLayout,
    pub image_layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
}

/// The pipelines of one device, for one format of target.
pub(crate) struct Pipelines {
    pub kit: Arc<Kit>,
    /// In [`Kit::make`]'s order.
    pub pipes: [Later<wgpu::RenderPipeline>; PIPES],
}

impl Pipelines {
    /// The pipelines for `config` on `device`, being made as this answers.
    /// (Another renderer's on the same device could serve, but wgpu does not
    /// say whose a device is: two devices of two instances compare equal, and
    /// a picture drawn on a thread has an instance of its own.)
    pub fn new(device: &wgpu::Device, config: RendererConfig) -> Arc<Pipelines> {
        let kit = Arc::new(Kit::new(device.clone(), config));
        let pipes = std::array::from_fn(|which| {
            let kit = kit.clone();
            later(move || kit.make(which))
        });
        let made = Arc::new(Pipelines { kit, pipes });
        made.make_ahead();
        made
    }

    /// Starts the threads that make them all, one core left to the frame:
    /// they stop once the renderer is gone.
    fn make_ahead(self: &Arc<Self>) {
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let next = Arc::new(AtomicUsize::new(0));
        for _ in 0..cores.saturating_sub(1).clamp(1, PIPES) {
            let (all, next) = (Arc::downgrade(self), next.clone());
            in_background(move || {
                loop {
                    let which = next.fetch_add(1, Ordering::Relaxed);
                    let Some(pipe) = all.upgrade().and_then(|p| p.pipes.get(which).cloned()) else {
                        return;
                    };
                    LazyLock::force(&pipe);
                }
            });
        }
    }
}

impl Kit {
    fn new(device: wgpu::Device, config: RendererConfig) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cad-scene"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(SHADER)),
        });
        let uniform_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cad-globals"),
            entries: &[
                uniform_entry(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                // the id sets (`IdSets`): lines ask in their vertex stage
                // whether they are lit
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // an environment's reflections
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                // the bodies' looks (`LookTable`)
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let object_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cad-object"),
            entries: &[uniform_entry(0)],
        });
        // 0: the nearest clear face's depth
        let depth_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Depth,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        // 1: how many solids the cut is inside, while a section view cuts;
        // 2, 3: AO and its view depths, read texel by texel; 4, 5: the
        // shadow map and its comparing sampler
        let float_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let clear_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cad-clear-depth"),
            entries: &[
                depth_entry(0),
                float_entry(1),
                float_entry(2),
                float_entry(3),
                depth_entry(4),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                depth_entry(6),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cad-pipeline-layout"),
            bind_group_layouts: &[
                Some(&globals_layout),
                Some(&object_layout),
                Some(&clear_layout),
            ],
            immediate_size: 0,
        });

        let image_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cad-image"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                uniform_entry(2),
            ],
        });
        Self {
            device,
            config,
            shader,
            globals_layout,
            object_layout,
            clear_layout,
            image_layout,
            pipeline_layout,
        }
    }

    /// Pipeline `which` made: those an empty view draws with first, then a
    /// part's faces, edges and effects, then the rest
    /// (`Renderer::new` names them in the same order).
    fn make(&self, which: usize) -> wgpu::RenderPipeline {
        let Self {
            device,
            config,
            shader,
            globals_layout,
            image_layout,
            pipeline_layout,
            ..
        } = self;
        let mesh_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<MeshVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![
                0 => Float32x3, 1 => Float32x3, 2 => Uint32, 3 => Uint32
            ],
        };
        let line_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<LineInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![
                0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Uint32, 4 => Float32,
                5 => Uint32, 6 => Float32
            ],
        };
        let fill_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<FillVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4],
        };
        let data_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<DataVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4],
        };
        // `on_top`: drawn over everything (drag handles), never hidden;
        // else in front of what is there (reversed depth,
        // `Camera::projection_matrix`: the nearer is the greater); `Less`:
        // only behind it
        let depth = |write: bool, compare: wgpu::CompareFunction, bias: wgpu::DepthBiasState| {
            Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(write),
                depth_compare: Some(compare),
                stencil: wgpu::StencilState::default(),
                bias,
            })
        };
        let in_front = |on_top: bool| {
            if on_top {
                wgpu::CompareFunction::Always
            } else {
                wgpu::CompareFunction::GreaterEqual
            }
        };
        let color_target = Some(wgpu::ColorTargetState {
            format: config.color_format,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        });
        let id_target = Some(wgpu::ColorTargetState {
            format: ID_FORMAT,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        });

        let make_with = |label: &str,
                         vs: &str,
                         fs: &str,
                         layout: Option<wgpu::VertexBufferLayout>,
                         topology: wgpu::PrimitiveTopology,
                         target: Option<wgpu::ColorTargetState>,
                         depth_write: bool,
                         compare: wgpu::CompareFunction,
                         bias: wgpu::DepthBiasState,
                         constants: &[(&str, f64)]| {
            let buffers: Vec<wgpu::VertexBufferLayout> = layout.into_iter().collect();
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(pipeline_layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: depth(depth_write, compare, bias),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(fs),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants,
                        ..Default::default()
                    },
                    targets: &[target],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let make = |label: &str,
                    vs: &str,
                    fs: &str,
                    layout: Option<wgpu::VertexBufferLayout>,
                    topology: wgpu::PrimitiveTopology,
                    target: Option<wgpu::ColorTargetState>,
                    depth_write: bool,
                    on_top: bool,
                    bias: wgpu::DepthBiasState| {
            make_with(
                label,
                vs,
                fs,
                layout,
                topology,
                target,
                depth_write,
                in_front(on_top),
                bias,
                &[],
            )
        };
        let triangles = wgpu::PrimitiveTopology::TriangleList;
        // (a line's quad: the shader run for its four corners, not six)
        let strip = wgpu::PrimitiveTopology::TriangleStrip;
        let background_pipeline = || {
            make(
                "cad-background",
                "vs_background",
                "fs_background",
                None,
                triangles,
                color_target.clone(),
                false,
                false,
                wgpu::DepthBiasState::default(),
            )
        };
        // the ground: over the background, under all
        // else, writing no depth
        let ground_pipeline = || {
            make(
                "cad-ground",
                "vs_ground",
                "fs_ground",
                None,
                triangles,
                color_target.clone(),
                false,
                true,
                wgpu::DepthBiasState::default(),
            )
        };
        let mesh_pipeline = || {
            make(
                "cad-mesh",
                "vs_mesh",
                "fs_mesh",
                Some(mesh_layout.clone()),
                triangles,
                color_target.clone(),
                true,
                false,
                wgpu::DepthBiasState::default(),
            )
        };
        let mesh_solid_pipeline = || {
            make(
                "cad-mesh-solid",
                "vs_mesh",
                "fs_mesh_solid",
                Some(mesh_layout.clone()),
                triangles,
                Some(wgpu::ColorTargetState {
                    format: config.color_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                }),
                true,
                false,
                wgpu::DepthBiasState::default(),
            )
        };
        let mesh_cut_pipeline = || {
            make(
                "cad-mesh-cut",
                "vs_mesh",
                "fs_mesh_cut",
                Some(mesh_layout.clone()),
                triangles,
                color_target.clone(),
                true,
                false,
                wgpu::DepthBiasState::default(),
            )
        };
        // the three above for the runs with wood in them
        let wood = |label: &str, fs: &str, blend: Option<wgpu::BlendState>| {
            make_with(
                label,
                "vs_mesh",
                fs,
                Some(mesh_layout.clone()),
                triangles,
                Some(wgpu::ColorTargetState {
                    format: config.color_format,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                }),
                true,
                in_front(false),
                wgpu::DepthBiasState::default(),
                &[("GRAINED", 1.0)],
            )
        };
        let blended = Some(wgpu::BlendState::ALPHA_BLENDING);
        let wood_pipeline = || wood("cad-wood", "fs_mesh", blended);
        let wood_solid_pipeline = || wood("cad-wood-solid", "fs_mesh_solid", None);
        let wood_cut_pipeline = || wood("cad-wood-cut", "fs_mesh_cut", blended);
        // The preview sits exactly on the part it adds to (its bottom on
        // the face it was sketched on): pushed just behind in depth, by a
        // few steps and by its slope, the part's face wins there at any
        // zoom and angle instead of the two fighting.
        let mesh_preview_pipeline = || {
            make(
                "cad-mesh-preview",
                "vs_mesh",
                "fs_mesh_preview",
                Some(mesh_layout.clone()),
                triangles,
                color_target.clone(),
                false,
                false,
                wgpu::DepthBiasState {
                    constant: -8,
                    slope_scale: -2.0,
                    clamp: 0.0,
                },
            )
        };
        // What a cut takes away, seen through the part that hides it (a
        // slot inside it): over everything drawn so far, faint.
        let mesh_xray_pipeline = || {
            make(
                "cad-mesh-xray",
                "vs_mesh",
                "fs_mesh_xray",
                Some(mesh_layout.clone()),
                triangles,
                color_target.clone(),
                false,
                true,
                wgpu::DepthBiasState::default(),
            )
        };
        // pulled a step towards the eye, so the nearest passes its own depth
        let through_pipeline = || {
            make(
                "cad-through",
                "vs_mesh",
                "fs_through",
                Some(mesh_layout.clone()),
                triangles,
                color_target.clone(),
                false,
                false,
                wgpu::DepthBiasState {
                    constant: 4,
                    slope_scale: 0.5,
                    clamp: 0.0,
                },
            )
        };
        let mesh_wire_pipeline = || {
            make(
                "cad-mesh-wire",
                "vs_mesh",
                "fs_mesh_wire",
                Some(mesh_layout.clone()),
                triangles,
                color_target.clone(),
                true,
                false,
                wgpu::DepthBiasState::default(),
            )
        };
        let clear_target = Some(wgpu::ColorTargetState {
            format: config.color_format,
            blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        });
        // A clear body's back faces where it is seated on another body (a
        // pane on the floor of its pocket, a lens on the step of its barrel)
        // lie on that body's faces, each meshed its own way: pushed just
        // behind in depth, as the preview is, the face it sits on wins there
        // at any zoom and angle, seen clean through the clear body, instead of
        // the two fighting in a jagged pattern. Its front
        // faces are never on another body's: where two bodies touch, each
        // faces away from the eye on the other's side.
        let clear_body = |label: &str, fs: &str, bias: wgpu::DepthBiasState| {
            make(
                label,
                "vs_mesh",
                fs,
                Some(mesh_layout.clone()),
                triangles,
                clear_target.clone(),
                false,
                false,
                bias,
            )
        };
        let mesh_clear_back_pipeline = || {
            clear_body(
                "cad-mesh-clear-back",
                "fs_mesh_clear_back",
                wgpu::DepthBiasState {
                    constant: -8,
                    slope_scale: -2.0,
                    clamp: 0.0,
                },
            )
        };
        let mesh_clear_front_pipeline = || {
            clear_body(
                "cad-mesh-clear-front",
                "fs_mesh_clear_front",
                wgpu::DepthBiasState::default(),
            )
        };
        let mesh_id_pipeline = || {
            make(
                "cad-mesh-id",
                "vs_mesh",
                "fs_mesh_id",
                Some(mesh_layout.clone()),
                triangles,
                id_target.clone(),
                true,
                false,
                wgpu::DepthBiasState::default(),
            )
        };
        // Fills lie on faces: a sketch region hovered or picked on the face
        // it was sketched on. Pulled just in front in depth, by a few steps
        // and by their slope, they win there at any zoom and angle instead
        // of the two fighting; the opposite of the preview's bias.
        let fill_pipeline = || {
            make(
                "cad-fill",
                "vs_fill",
                "fs_fill",
                Some(fill_layout.clone()),
                triangles,
                color_target.clone(),
                false,
                false,
                wgpu::DepthBiasState {
                    constant: 8,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            )
        };
        let fill_top_pipeline = || {
            make(
                "cad-fill-top",
                "vs_fill",
                "fs_fill",
                Some(fill_layout.clone()),
                triangles,
                color_target.clone(),
                false,
                true,
                wgpu::DepthBiasState::default(),
            )
        };
        // A value shown on a part's surface lies on the part's own faces:
        // pulled just in front, as fills are, it wins where both are drawn.
        let data_pipeline = || {
            make(
                "cad-data",
                "vs_data",
                "fs_data",
                Some(data_layout.clone()),
                triangles,
                color_target.clone(),
                true,
                false,
                wgpu::DepthBiasState {
                    constant: 4,
                    slope_scale: 1.0,
                    clamp: 0.0,
                },
            )
        };
        let lines = |label: &str, fs: &str| {
            make(
                label,
                "vs_line",
                fs,
                Some(line_layout.clone()),
                strip,
                color_target.clone(),
                false,
                false,
                wgpu::DepthBiasState::default(),
            )
        };
        let line_pipeline = || lines("cad-line", "fs_line_over");
        let line_under_pipeline = || lines("cad-line-under", "fs_line_under");
        // tested against the faces in the shader, every pixel of it, so as
        // to draw where the depth test would leave it out
        let line_hidden_pipeline = || {
            make(
                "cad-line-hidden",
                "vs_line",
                "fs_line_hidden",
                Some(line_layout.clone()),
                strip,
                color_target.clone(),
                false,
                true,
                wgpu::DepthBiasState::default(),
            )
        };
        let line_through_pipeline = || {
            make(
                "cad-line-through",
                "vs_line",
                "fs_line_through",
                Some(line_layout.clone()),
                strip,
                color_target.clone(),
                false,
                true,
                wgpu::DepthBiasState::default(),
            )
        };
        let depth_only = |label: &str, fs: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(pipeline_layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_mesh"),
                    compilation_options: Default::default(),
                    buffers: std::slice::from_ref(&mesh_layout),
                },
                primitive: wgpu::PrimitiveState {
                    topology: triangles,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: depth(true, in_front(false), wgpu::DepthBiasState::default()),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let clear_depth_pipeline = || depth_only("cad-clear-depth", "fs_clear_depth");
        // every face of it, near or far, added up
        let solid_count_pipeline = || {
            let add = wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("cad-solid-count"),
                layout: Some(pipeline_layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_mesh"),
                    compilation_options: Default::default(),
                    buffers: std::slice::from_ref(&mesh_layout),
                },
                primitive: wgpu::PrimitiveState {
                    topology: triangles,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs_solid_count"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: SOLID_COUNT_FORMAT,
                        blend: Some(wgpu::BlendState {
                            color: add,
                            alpha: add,
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let through_depth_pipeline = || depth_only("cad-through-depth", "fs_through_depth");
        // The shadow map: pushed back by its slope, as well as the faces'
        // own push off themselves (`shadow_at`), against acne where the
        // key grazes a face.
        let shadow = |label: &str, vs: &str, fs: Option<&str>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(pipeline_layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: std::slice::from_ref(&mesh_layout),
                },
                primitive: wgpu::PrimitiveState {
                    topology: triangles,
                    cull_mode: None,
                    ..Default::default()
                },
                // the light's own depth, not reversed (`draw_shadow_map`
                // clears it to 1, the sampler keeps the lesser)
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState {
                        constant: 2,
                        slope_scale: 1.5,
                        clamp: 0.0,
                    },
                }),
                multisample: Default::default(),
                fragment: fs.map(|fs| wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let shadow_pipeline = || shadow("cad-shadow", "vs_shadow", Some("fs_shadow"));
        let shadow_solid_pipeline = || shadow("cad-shadow-solid", "vs_shadow_solid", None);
        let prepass = |label: &str, vs: &str, fs: &str, buffers: &[wgpu::VertexBufferLayout]| {
            let target = |format| {
                Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(pipeline_layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology: triangles,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: depth(true, in_front(false), wgpu::DepthBiasState::default()),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[target(effects::NORMAL_FORMAT), target(effects::Z_FORMAT)],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let mesh_buffers = std::slice::from_ref(&mesh_layout);
        let prepass_pipeline = || prepass("cad-prepass", "vs_mesh", "fs_prepass", mesh_buffers);
        let prepass_solid_pipeline = || {
            prepass(
                "cad-prepass-solid",
                "vs_mesh",
                "fs_prepass_solid",
                mesh_buffers,
            )
        };
        let prepass_cut_pipeline =
            || prepass("cad-prepass-cut", "vs_mesh", "fs_prepass_cut", mesh_buffers);
        let ground_prepass_pipeline =
            || prepass("cad-ground-prepass", "vs_ground", "fs_ground_prepass", &[]);
        let line_top_pipeline = || {
            make(
                "cad-line-top",
                "vs_line",
                "fs_line",
                Some(line_layout.clone()),
                strip,
                color_target.clone(),
                false,
                true,
                wgpu::DepthBiasState::default(),
            )
        };
        let line_behind_pipeline = || {
            make_with(
                "cad-line-behind",
                "vs_line",
                "fs_line",
                Some(line_layout.clone()),
                strip,
                color_target.clone(),
                false,
                wgpu::CompareFunction::Less,
                wgpu::DepthBiasState::default(),
                &[],
            )
        };
        let line_id_pipeline = || {
            make(
                "cad-line-id",
                "vs_line",
                "fs_line_id",
                Some(line_layout.clone()),
                strip,
                id_target.clone(),
                false,
                false,
                wgpu::DepthBiasState::default(),
            )
        };
        // A reference image: its own module and layout, the
        // globals' group shared, drawn as a fill is (no depth written, in
        // front of what it lies on), colour only.
        let image_pipeline = || {
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("cad-image"),
                source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(IMAGE_SHADER)),
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("cad-image"),
                bind_group_layouts: &[Some(globals_layout), Some(image_layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("cad-image"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_image"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology: triangles,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: depth(
                    false,
                    in_front(false),
                    wgpu::DepthBiasState {
                        constant: 8,
                        slope_scale: 2.0,
                        clamp: 0.0,
                    },
                ),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_image"),
                    compilation_options: Default::default(),
                    targets: std::slice::from_ref(&color_target),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let all: [&dyn Fn() -> wgpu::RenderPipeline; PIPES] = [
            &background_pipeline,
            &mesh_solid_pipeline,
            &mesh_pipeline,
            &line_pipeline,
            &prepass_solid_pipeline,
            &prepass_pipeline,
            &shadow_solid_pipeline,
            &shadow_pipeline,
            &ground_pipeline,
            &ground_prepass_pipeline,
            &line_top_pipeline,
            &fill_pipeline,
            &fill_top_pipeline,
            &mesh_preview_pipeline,
            &mesh_cut_pipeline,
            &mesh_xray_pipeline,
            &through_pipeline,
            &mesh_wire_pipeline,
            &mesh_clear_back_pipeline,
            &mesh_clear_front_pipeline,
            &mesh_id_pipeline,
            &data_pipeline,
            &line_under_pipeline,
            &line_hidden_pipeline,
            &line_through_pipeline,
            &clear_depth_pipeline,
            &solid_count_pipeline,
            &through_depth_pipeline,
            &prepass_cut_pipeline,
            &line_behind_pipeline,
            &line_id_pipeline,
            &image_pipeline,
            &wood_solid_pipeline,
            &wood_pipeline,
            &wood_cut_pipeline,
        ];
        all[which]()
    }
}
