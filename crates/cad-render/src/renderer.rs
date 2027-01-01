//! wgpu pipelines. The device and queue are borrowed from the UI framework
//! (GPUI's shared wgpu context); the renderer never creates them.
//!
//! Passes, in order: background gradient, shaded meshes, translucent fills
//! (datum planes), wide anti-aliased lines (instanced quads: edges, axes,
//! grid, sketch geometry). The ID pass draws meshes and lines again into an
//! `R32Uint` target, only when asked (`set_draw_ids`): the app picks on the
//! CPU (`raypick`, `overlays::pick_plane`; there is no
//! readback), and drawn every frame it was a second pass over every
//! triangle that nothing read. Before them, while the view shows them, the
//! prepass (the faces' normals and view depths), ambient occlusion from it,
//! the shadow map's fit to it (a compute pass) and the shadow map
//! (`effects`), each only when what it shows changed.

use crate::camera::Camera;
use crate::effects::{
    self, EffectsQuality, FitUniform, LightFrame, LightView, OcclusionPasses, OcclusionTargets,
    OcclusionUniform, ShadowFit, ShadowMap, Window,
};
use crate::environment::{self, EnvGpu, Prepared};
use crate::pipelines::{Kit, Later, Pipelines, soon};
use crate::refine::{self, Draw, Print, Refine};
use crate::scene::{FillSet, Highlight, LineSet, MeshBatch, MeshData, Scene, Shading};
use cad_core::ids::ObjectName;
use cad_theme::{Rgba, Theme};
use glam::Vec3;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use wgpu::util::DeviceExt;

pub(crate) const SHADER: &str = concat!(
    include_str!("shaders/scene.wgsl"),
    include_str!("shaders/wood.wgsl")
);
/// A part's reference images: pictures laid in the model.
pub(crate) const IMAGE_SHADER: &str = include_str!("shaders/image.wgsl");
pub const ID_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// How many solids a section's cut is inside (`fs_solid_count`): a float, as
/// every GPU adds into one, and one below 0 on the way.
pub(crate) const SOLID_COUNT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;
/// How dark ambient occlusion goes where a point is wholly hidden: some of
/// the room always reaches it. Over 1 a deep corner went
/// to nothing, and a glossy face in it pure black.
const OCCLUSION_STRENGTH: f32 = 0.85;
/// How far off a point's plane AO's blur and the faces' reading of it
/// still take a neighbour, as a share of AO's radius.
const OCCLUSION_PLANE: f32 = 0.25;
/// The ids a row of the id-set texture holds (`IdSets`): the shader
/// finds the `i`th at (i % ID_ROW, i / ID_ROW).
const ID_ROW: u32 = 1024;
/// How many of the look table's texels are in a row, as the shader reads
/// them (`LOOK_ROW`).
const LOOK_ROW: u32 = 1024;

/// Where an overlay's lines are drawn: in front of what is there (the
/// model's depth), over everything (`LineSet::on_top`), or only where the
/// model hides them (`LineSet::behind_model`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Over {
    Depth,
    Top,
    Behind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RendererConfig {
    /// Format of the colour target the UI hands us.
    pub color_format: wgpu::TextureFormat,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    /// World to view space: materials and matcaps are lit there.
    view: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    light_dir: [f32; 4],
    face_color: [f32; 4],
    edge_color: [f32; 4],
    selected_color: [f32; 4],
    preselected_color: [f32; 4],
    /// Lines (edges) light in their own colours, fully: blending the
    /// faces' see-through tints into a light edge barely shows.
    edge_selected_color: [f32; 4],
    edge_preselected_color: [f32; 4],
    created_color: [f32; 4],
    viewport: [f32; 4],
    bg_top: [f32; 4],
    bg_bottom: [f32; 4],
    preselected_id: u32,
    /// How many ids the id-set texture holds selected, then made by the
    /// running tool (`IdSets`).
    selected_count: u32,
    created_count: u32,
    /// A second pick id lit with `preselected_id` (a mate's other entity,
    /// its row hovered in the tree), 0 for none.
    preselected_also: u32,
    /// x: shading (0 plain, 1 materials, 2 matcap, 3 zebra, 4 draft); y:
    /// bodies' edges drawn; z: perspective; w: a section view cuts.
    modes: [u32; 4],
    /// The section's plane: its normal, and minus its offset along it (what
    /// is where `dot(n, p) + w > 0` is cut away); the cut faces' colour.
    section: [f32; 4],
    section_color: [f32; 4],
    /// Shadows and ambient occlusion (`effects`): world to
    /// the shadow map.
    light_view_proj: [[f32; 4]; 4],
    /// The light casting them, towards it (world): the studio's key.
    shadow_light: [f32; 4],
    /// x: shadows; y: ambient occlusion; z: the shadow filter's taps a side.
    effects: [u32; 4],
    /// x: a shadow map texel, world units; y: one over the map's side; z:
    /// the shadow filter's step, texels.
    shadow_params: [f32; 4],
    /// x, y: AO's textures' size; z: how far off a fragment's plane an AO
    /// texel still counts for it (view units).
    occlusion: [f32; 4],
    /// `effects::unproject` of the camera.
    unproject: [f32; 4],
    /// Draft Analysis: the pull (world, unit) and the
    /// sine of the draft angle; the colours of positive draft, of faces
    /// that require draft, and of negative draft.
    draft: [f32; 4],
    draft_positive: [f32; 4],
    draft_requires: [f32; 4],
    draft_negative: [f32; 4],
    /// The ground: its centre (x, y), its height (z)
    /// and half its width (w, 0 with none), world.
    ground: [f32; 4],
    /// An environment lighting the Render look (`environment`): x: on; z: its reflections' last level.
    env: [f32; 4],
    /// Its turn about the up, view to it: cos, sin.
    env_turn: [f32; 4],
    /// Its key: towards it (view space) and its half-size; its radiance
    /// and whether it has one (w).
    env_key: [f32; 4],
    env_key_light: [f32; 4],
    /// Its irradiance less the key, over pi (`environment::irradiance_sh`).
    env_sh: [[f32; 4]; 9],
    /// Wireframe's edges: the theme's edge colour that
    /// stands out most from the view's ground.
    wire_color: [f32; 4],
    /// x: how many ids the id-set texture holds after the selected and the
    /// created, lit as the hover is (`Scene::preselected_set`); y: what is lit through what is in front of it, 1 the
    /// selected, 2 the hovered (`Scene::through`).
    sets: [u32; 4],
}

/// The ids the shader lights as selected and as made by the running
/// tool, each set sorted, one after the other, in a texture it searches: as many as are selected, where a uniform array
/// held 256, so a body of more faces selected from the Outliner lit only
/// partly. Written again only when the sets change.
struct IdSets {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    /// Rows of `ID_ROW` ids it has room for.
    rows: u32,
    /// What it was written from last: the scene's selected, created and
    /// hovered ids as they came, and how many of each it holds.
    from: (Vec<u32>, Vec<u32>, Vec<u32>),
    counts: (u32, u32, u32),
}

impl IdSets {
    fn new(device: &wgpu::Device, rows: u32) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cad-id-sets"),
            size: wgpu::Extent3d {
                width: ID_ROW,
                height: rows,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        IdSets {
            texture,
            view,
            rows,
            from: Default::default(),
            counts: (0, 0, 0),
        }
    }
}

/// Every object's bodies' looks in a texture, object after object, two
/// texels a body (`push_looks`): as many as there are (a
/// uniform array held 64, and the rest drew in the 64th's material).
/// Written again only when they change.
struct LookTable {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    /// Rows of `LOOK_ROW` texels it has room for.
    rows: u32,
    /// What it was written from last.
    from: Vec<[f32; 4]>,
}

impl LookTable {
    fn new(device: &wgpu::Device, rows: u32) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cad-looks"),
            size: wgpu::Extent3d {
                width: LOOK_ROW,
                height: rows,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        LookTable {
            texture,
            view,
            rows,
            from: vec![],
        }
    }
}

/// An object's bodies' looks put on the end of `table`, two texels each:
/// linear colour and whether it has a look (w: 0 none, else 1 plus its
/// coat), then metallic, roughness, clear and whether it is a solid's,
/// filled where a section view cuts it. Where they start in bodies, and
/// how many there are.
///
/// After them, the faces with a look of their own (`face_looks`): each face's number (two texels, the first's x), then
/// each one's look, in the same order; the shader finds a face among them
/// by halving (`look_at`). The count returned holds the bodies in its low
/// 16 bits and the faces in its high ones.
///
/// After those, the grain of each of them that is wood (`grain::Frame::texels`), which its look's w counts: 2 more for the first, 4 for the
/// second. So a look with none, almost every one, costs what it did.
fn push_looks(table: &mut Vec<[f32; 4]>, obj: &crate::scene::RenderObject) -> (u32, u32) {
    let first = table.len() / 2;
    // at most what 16 bits count, each
    let count = obj.group_looks.len().max(obj.group_solid.len()).min(0xFFFF);
    let faces = &obj.face_looks[..obj.face_looks.len().min(0xFFFF)];
    let wood = |l: &crate::looks::LookParams| l.grain.is_some();
    let any = obj.group_looks.iter().flatten().any(wood) || faces.iter().any(|(_, l)| wood(l));
    let frames = any.then(|| obj.mesh.grain.of(&obj.mesh));
    let mut grains: Vec<[f32; 4]> = vec![];
    let mut grained = |l: &crate::looks::LookParams, group: usize| -> f32 {
        let (Some(grain), Some(frames)) = (&l.grain, &frames) else {
            return 0.0;
        };
        let Some(frame) = frames.bodies.get(group) else {
            return 0.0;
        };
        // a body its sub-assembly uses again is drawn from where it was made
        let mesh = &obj.mesh;
        let from = (mesh.batches.iter())
            .filter_map(|b| Some((b.vertices.start as usize, b.copy?.1)))
            .find(|(at, _)| mesh.groups.get(*at).is_some_and(|g| *g as usize == group))
            .map_or(glam::DMat4::IDENTITY, |(_, m)| m);
        grains.extend(frame.texels(grain, from));
        2.0 * (grains.len() / crate::grain::TEXELS) as f32
    };
    for g in 0..count {
        let solid = obj.group_solid.get(g).copied().unwrap_or(false);
        let solid = if solid { 1.0 } else { 0.0 };
        table.extend(match obj.group_looks.get(g).copied().flatten() {
            Some(l) => [
                [
                    l.color[0],
                    l.color[1],
                    l.color[2],
                    1.0 + l.coat + grained(&l, g),
                ],
                [l.metallic, l.roughness, l.clear, solid],
            ],
            None => [[0.0; 4], [0.0, 0.0, 0.0, solid]],
        });
    }
    for (face, _) in faces {
        table.extend([[*face as f32, 0.0, 0.0, 0.0], [0.0; 4]]);
    }
    for (face, l) in faces {
        let of = frames.as_ref().and_then(|f| {
            let of = f.of_face.get((*face as usize).checked_sub(1)?)?;
            Some(*of as usize)
        });
        let wood = of.map_or(0.0, |g| grained(l, g));
        table.extend([
            [l.color[0], l.color[1], l.color[2], 1.0 + l.coat + wood],
            [l.metallic, l.roughness, l.clear, 0.0],
        ]);
    }
    table.extend(grains);
    (first as u32, count as u32 | ((faces.len() as u32) << 16))
}

/// The selected ids sorted without repeats, then the created ones, then
/// those lit as the hover is: what the id-set texture holds; with how many
/// of each.
fn id_sets(selected: &[u32], created: &[u32], hovered: &[u32]) -> (Vec<u32>, (u32, u32, u32)) {
    let sorted = |ids: &[u32]| {
        let mut ids = ids.to_vec();
        ids.sort_unstable();
        ids.dedup();
        ids
    };
    let (a, b, c) = (sorted(selected), sorted(created), sorted(hovered));
    let counts = (a.len() as u32, b.len() as u32, c.len() as u32);
    (a.into_iter().chain(b).chain(c).collect(), counts)
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct ObjectUniform {
    model: [[f32; 4]; 4],
    color: [f32; 4],
    flags: [u32; 4],
    /// A run's (`MeshBatch::bases`): what its faces', edges' and
    /// vertices' indices and its groups count on from.
    bases: [u32; 4],
}

impl ObjectUniform {
    fn plain(model: [[f32; 4]; 4], color: [f32; 4], flags: u32) -> Self {
        ObjectUniform {
            model,
            color,
            flags: [flags, 0, 0, 0],
            bases: [0; 4],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MeshVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub pick_id: u32,
    /// The body group (`MeshData::groups`).
    pub group: u32,
}

/// One wide-line segment (an instance of a four-corner quad).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LineInstance {
    pub a: [f32; 3],
    pub b: [f32; 3],
    pub color: [f32; 4],
    pub pick_id: u32,
    pub width: f32,
    /// Flags: 1, drawn at the far plane, so only where no face is
    /// (`LineSet::under_model`); 2, shaded as a tube (`LineSet::tube`).
    pub background: u32,
    /// How far its body's mesh can stray, world units (`LineSet::pulls`),
    /// for the test at its centre line; negative, none.
    pub pull: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct FillVertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
}

/// A point of a data surface (`Scene::data`).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct DataVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 4],
}

/// A data surface on the GPU, kept while its version stays.
struct GpuData {
    version: u64,
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
}

/// A mesh on the GPU: its own object's, or one several objects share
/// (instances of a part, `RenderObject::shared`).
struct GpuMesh {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
    edge_buffer: Option<wgpu::Buffer>,
    /// Which of `edge_buffer`'s segments its edges are drawn by, as it is
    /// bigger or smaller on screen (`line_levels`).
    edge_levels: Vec<crate::line_levels::Level>,
    /// The box round its points and edges, where the mesh was made; the
    /// lesser corner past the greater where it has none.
    bounds: [glam::Vec3; 2],
}

/// An object's mesh on the GPU, in runs (`MeshData::batches`; one when
/// it has none), each with its own uniform for its `bases`.
struct GpuObject {
    version: u64,
    batches: Vec<GpuBatch>,
}

/// What was uploaded of a scene not drawn now (another tab), kept so showing
/// it again uploads only what changed in it meanwhile.
struct Aside {
    scene: crate::scene::SceneId,
    /// Gone once its tab is closed (`Scene::life`).
    life: std::sync::Weak<()>,
    objects: HashMap<ObjectName, GpuObject>,
    shared: HashMap<String, (u64, std::sync::Arc<GpuMesh>)>,
    copies: HashMap<u64, (std::sync::Weak<GpuMesh>, glam::DMat4)>,
    data: HashMap<String, GpuData>,
    bytes: u64,
}

/// The most kept of the scenes not drawn, all together: the graphics memory
/// the tabs behind the one shown may hold. The one shown longest ago goes
/// first.
const ASIDE_MOST: u64 = 512 << 20;

struct GpuBatch {
    /// `MeshBatch::key`; none for a mesh drawn whole, made again at every
    /// version.
    key: Option<u64>,
    mesh: std::sync::Arc<GpuMesh>,
    bases: [u32; 4],
    /// Where it goes from where `mesh` was made (`MeshBatch::copy`).
    from: glam::DMat4,
    /// Which of the mesh's bodies are in it (`MeshData::groups`).
    groups: std::ops::Range<u32>,
    /// Nothing shows through it as it is drawn now: no body of it clear, no
    /// preview or feature rolled back. Drawn with the pipelines that say so.
    solid: bool,
    /// Whether a body of it is drawn with a wood's grain.
    wood: bool,
    /// Some of it may be in the frame being drawn (`Renderer::mark_seen`):
    /// what is not is left out of every pass but the shadow map's.
    seen: bool,
    /// The segments its edges are drawn by in that frame, of its mesh's
    /// (`line_levels::fitting`).
    lines: std::ops::Range<u32>,
    uniform: wgpu::Buffer,
    /// What `uniform` holds, written again only as it changes; none until its first frame.
    written: Option<ObjectUniform>,
    bind_group: wgpu::BindGroup,
}

/// An environment lighting the Render look (`Renderer::set_environment`).
struct Env {
    key: u64,
    light: EnvLight,
    gpu: EnvGpu,
}

/// What the faces' shader takes of an environment, its key turned into
/// view space with it.
struct EnvLight {
    turn: f32,
    key: Option<environment::Key>,
    sh: [[f32; 4]; 9],
}

impl EnvLight {
    fn of(p: &Prepared) -> Self {
        let (c, s) = (p.turn.cos(), p.turn.sin());
        Self {
            turn: p.turn,
            key: p.key.map(|k| environment::Key {
                dir: Vec3::new(
                    k.dir.x * c - k.dir.z * s,
                    k.dir.y,
                    k.dir.z * c + k.dir.x * s,
                ),
                ..k
            }),
            sh: p.sh.map(|v| [v.x, v.y, v.z, 0.0]),
        }
    }
}

struct Target {
    size: (u32, u32),
    depth_view: wgpu::TextureView,
    /// The nearest clear face's depth (`fs_clear_depth`), and the bind
    /// group the line shaders read it through.
    clear_depth_view: wgpu::TextureView,
    /// How many solids the cut is inside at each pixel, while a section
    /// view cuts (`fs_solid_count`): a solid's inside shows as the cut face
    /// only there.
    solid_count_view: wgpu::TextureView,
    /// Group 2 of the frame's passes: those depths, AO and the shadow map
    /// (`scene_group`); made again when AO's textures or the map are.
    clear_bind_group: wgpu::BindGroup,
    /// The same with the faces' depth (`depth_view`) as well, for the
    /// passes after the faces, which read it and write none
    /// (`hidden_at_centre`).
    lines_bind_group: wgpu::BindGroup,
    /// Group 2 of AO's prepass, which writes AO's view depths: the
    /// depths, the others stand-ins.
    prepass_bind_group: wgpu::BindGroup,
    /// The nearest face lit through what is in front of it (`Scene::through`,
    /// `fs_through_depth`): made by the first frame that lights one.
    through_depth_view: Option<wgpu::TextureView>,
    /// What `clear_bind_group` was made with: AO's size and the map's.
    effects_made: (Option<(u32, u32)>, Option<u32>),
    /// The ID pass's target, while it is drawn (`Renderer::set_draw_ids`).
    ids: Option<(wgpu::Texture, wgpu::TextureView)>,
}

/// Stand-ins bound where shadows or AO are not drawn, and the shadow
/// map's comparing sampler.
struct EffectStandIns {
    /// A depth of 1: nothing in front.
    depth: wgpu::TextureView,
    /// No occlusion (1).
    occlusion: wgpu::TextureView,
    /// A view depth.
    z: wgpu::TextureView,
    shadow_sampler: wgpu::Sampler,
}

impl EffectStandIns {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let one = |label: &str, format: wgpu::TextureFormat, texel: &[u8]| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                // a depth stand-in is never written (nor can be, from a
                // buffer): it reads as wgpu clears it
                usage: if texel.is_empty() {
                    wgpu::TextureUsages::TEXTURE_BINDING
                } else {
                    wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST
                },
                view_formats: &[],
            });
            if !texel.is_empty() {
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    texel,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(texel.len() as u32),
                        rows_per_image: Some(1),
                    },
                    wgpu::Extent3d {
                        width: 1,
                        height: 1,
                        depth_or_array_layers: 1,
                    },
                );
            }
            texture.create_view(&wgpu::TextureViewDescriptor::default())
        };
        EffectStandIns {
            depth: one("cad-depth-none", DEPTH_FORMAT, &[]),
            occlusion: one("cad-occlusion-none", effects::AO_FORMAT, &[255]),
            z: one(
                "cad-occlusion-z-none",
                effects::Z_FORMAT,
                &0f32.to_le_bytes(),
            ),
            shadow_sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("cad-shadow"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                compare: Some(wgpu::CompareFunction::LessEqual),
                ..Default::default()
            }),
        }
    }
}

/// Group 2 (`scene.wgsl`): the clear and front depths, AO and its view
/// depths, the shadow map, the faces' depth the edges are tested against
/// at their centre lines (`hidden_at_centre`; a stand-in wherever the
/// faces' depth is being written), and the shadow map's sampler.
fn scene_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    views: [&wgpu::TextureView; 6],
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    let mut entries: Vec<wgpu::BindGroupEntry> = views
        .iter()
        .enumerate()
        .map(|(i, v)| wgpu::BindGroupEntry {
            // the sampler takes 5
            binding: if i < 5 { i as u32 } else { i as u32 + 1 },
            resource: wgpu::BindingResource::TextureView(v),
        })
        .collect();
    entries.push(wgpu::BindGroupEntry {
        binding: 5,
        resource: wgpu::BindingResource::Sampler(sampler),
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("cad-scene-group"),
        layout,
        entries: &entries,
    })
}

/// This frame's shadows and AO, as `render` works them out: the shadow
/// map's light and view; AO's radius (world).
#[derive(Clone, Copy, Default)]
struct EffectsFrame {
    shadow: Option<ShadowPlan>,
    occlusion: Option<f32>,
    /// The ground catching them (`Renderer::ground`).
    ground: Option<[f32; 4]>,
}

/// This frame's shadow map, before the GPU fits it to the faces in view
/// (`Renderer::fit_shadow_map`).
#[derive(Clone, Copy)]
struct ShadowPlan {
    /// The light's view of what it lights.
    light: LightView,
    /// The window of it the camera's view takes in, faces seen or not,
    /// and the map over it: the map where the GPU does not fit one, and
    /// the GPU's where no face shows.
    in_view: Window,
    frame: LightFrame,
    /// Towards the light (world).
    towards: Vec3,
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: RendererConfig,
    /// The pipelines below, held for the threads that make them, which stop
    /// once it is gone.
    _made: Arc<Pipelines>,
    background_pipeline: Later<wgpu::RenderPipeline>,
    /// The ground, and its face in AO's prepass.
    ground_pipeline: Later<wgpu::RenderPipeline>,
    ground_prepass_pipeline: Later<wgpu::RenderPipeline>,
    mesh_pipeline: Later<wgpu::RenderPipeline>,
    /// `mesh_pipeline` for the runs nothing shows through
    /// (`GpuBatch::solid`).
    mesh_solid_pipeline: Later<wgpu::RenderPipeline>,
    /// `mesh_pipeline` while a section view cuts: what is
    /// beyond the plane goes, and a solid's inside seen through the cut is
    /// drawn flat at the plane, its depth the plane's.
    mesh_cut_pipeline: Later<wgpu::RenderPipeline>,
    /// Those three for the runs with wood in them.
    wood_pipeline: Later<wgpu::RenderPipeline>,
    wood_solid_pipeline: Later<wgpu::RenderPipeline>,
    wood_cut_pipeline: Later<wgpu::RenderPipeline>,
    /// Preview objects (`Highlight::Preview`, `Ghost`, `Aside`, `Removed`),
    /// see-through, after the rest.
    mesh_preview_pipeline: Later<wgpu::RenderPipeline>,
    /// What a cut takes away (`Highlight::Removed`) again, through
    /// whatever is in front of it, fainter.
    mesh_xray_pipeline: Later<wgpu::RenderPipeline>,
    /// Faces lit through what is in front of them (`Scene::through`): where
    /// the nearest is, then its colour there.
    through_depth_pipeline: Later<wgpu::RenderPipeline>,
    through_pipeline: Later<wgpu::RenderPipeline>,
    /// The same of edges.
    line_through_pipeline: Later<wgpu::RenderPipeline>,
    /// Wireframe's faces: their depth, and colour only
    /// where lit.
    mesh_wire_pipeline: Later<wgpu::RenderPipeline>,
    /// Wireframe's edges a face hides, faint, before the rest.
    line_hidden_pipeline: Later<wgpu::RenderPipeline>,
    /// Bodies in a clear look: their far faces, then their
    /// near ones, premultiplied, after the opaque meshes.
    mesh_clear_back_pipeline: Later<wgpu::RenderPipeline>,
    mesh_clear_front_pipeline: Later<wgpu::RenderPipeline>,
    mesh_id_pipeline: Later<wgpu::RenderPipeline>,
    fill_pipeline: Later<wgpu::RenderPipeline>,
    /// Fills drawn over everything (`FillSet::on_top`).
    fill_top_pipeline: Later<wgpu::RenderPipeline>,
    /// Surfaces coloured per point (`Scene::data`), opaque.
    data_pipeline: Later<wgpu::RenderPipeline>,
    /// Lines not behind a clear body (all of them, with none).
    line_pipeline: Later<wgpu::RenderPipeline>,
    /// Lines behind a clear body: drawn before it, so it dims them.
    line_under_pipeline: Later<wgpu::RenderPipeline>,
    /// Where the nearest clear face is, depth only.
    clear_depth_pipeline: Later<wgpu::RenderPipeline>,
    /// How many solids the cut is inside, while a section view cuts.
    solid_count_pipeline: Later<wgpu::RenderPipeline>,
    clear_layout: wgpu::BindGroupLayout,
    /// Bound for the clear-depth pass itself, which cannot read the
    /// texture it writes.
    empty_clear_group: wgpu::BindGroup,
    /// Lines drawn over everything (`LineSet::on_top`).
    line_top_pipeline: Later<wgpu::RenderPipeline>,
    /// Lines drawn only where the model hides them
    /// (`LineSet::behind_model`).
    line_behind_pipeline: Later<wgpu::RenderPipeline>,
    line_id_pipeline: Later<wgpu::RenderPipeline>,
    /// The faces seen from the key, depth only (`effects`).
    shadow_pipeline: Later<wgpu::RenderPipeline>,
    shadow_solid_pipeline: Later<wgpu::RenderPipeline>,
    /// The prepass, for AO and the shadow map's fit: normals and view
    /// depths, and while a section view cuts, its cut faces as the
    /// frame's.
    prepass_pipeline: Later<wgpu::RenderPipeline>,
    prepass_solid_pipeline: Later<wgpu::RenderPipeline>,
    prepass_cut_pipeline: Later<wgpu::RenderPipeline>,
    occlusion_passes: Later<OcclusionPasses>,
    /// Fitting the shadow map to the faces in view on the GPU; none on a device without compute shaders.
    shadow_fit: Later<Option<ShadowFit>>,
    /// Made while shadows show, at their quality's size.
    shadow_map: Option<ShadowMap>,
    /// The prepass's textures and AO's: made while AO shows, at its share
    /// of the target's size, or while shadows show and the GPU fits their
    /// map, at `effects::FIT_DIVISOR`'s.
    occlusion_targets: Option<OcclusionTargets>,
    stand_ins: EffectStandIns,
    quality: EffectsQuality,
    /// The environment lighting the Render look, none for the studio
    /// (`set_environment`), and what group 0 binds without one.
    env: Option<Env>,
    env_none: EnvGpu,
    /// Refining the view while it is still (`refine`):
    /// there while it is on, and this frame's print as it is uploaded.
    refine: Option<Refine>,
    print: Option<Print>,
    /// What the prepass, AO, the shadow map's fit and the map hold were
    /// made from (`effects::scene_key`, the camera, the light): the same
    /// next frame, they are left as they are (a hover redraws none).
    prepass_made: Option<u64>,
    occlusion_made: Option<u64>,
    fitted: Option<u64>,
    shadow_made: Option<u64>,
    /// How many of those it has drawn (`effects_drawn`).
    effects_drawn: effects::EffectsDrawn,
    globals_buffer: wgpu::Buffer,
    globals_layout: wgpu::BindGroupLayout,
    globals_bind_group: wgpu::BindGroup,
    /// The selected and created ids, searched by the shader.
    id_sets: IdSets,
    looks: LookTable,
    /// The matcap faces take in `Shading::Matcap`, and what it is.
    matcap: (wgpu::Texture, wgpu::TextureView, wgpu::Sampler),
    matcap_key: Option<u64>,
    object_layout: wgpu::BindGroupLayout,
    identity_object: (wgpu::Buffer, wgpu::BindGroup),
    /// Overlay line sets: buffer, instance count, drawn on top.
    overlay_buffers: Vec<(wgpu::Buffer, u32, Over)>,
    fill_buffer: Option<(wgpu::Buffer, u32)>,
    fill_top_buffer: Option<(wgpu::Buffer, u32)>,
    /// Where each of the scene's fills ends in `fill_buffer` (0) and
    /// `fill_top_buffer` (1), by its place in `Scene::fills`: where a
    /// kept fill goes between them.
    fill_ends: [Vec<u32>; 2],
    /// The scene's kept fills on the GPU, by their key (`KeptFill`):
    /// made when one comes, dropped when a frame comes without it.
    kept_fills: HashMap<u64, (wgpu::Buffer, u32)>,
    data: HashMap<String, GpuData>,
    objects: HashMap<ObjectName, GpuObject>,
    /// Meshes objects share, by their `shared` key and its generation.
    shared: HashMap<String, (u64, std::sync::Arc<GpuMesh>)>,
    /// The runs drawn in several places (`MeshBatch::copy`, and a shared
    /// mesh's that is drawn in runs), by what they are, while one is drawn:
    /// each with where the one it was made from sits.
    copies: HashMap<u64, (std::sync::Weak<GpuMesh>, glam::DMat4)>,
    /// The edge colour the meshes up were made in (`make_mesh` writes it
    /// into their edges): another theme's makes them again.
    edge_color: Option<Rgba>,
    /// The scene `objects`, `shared` and `data` were uploaded from: another
    /// scene's objects of the same name and version are other meshes.
    scene: Option<(crate::scene::SceneId, std::sync::Weak<()>)>,
    /// The scenes drawn before it, the last one last (`put_aside`).
    aside: Vec<Aside>,
    target: Option<Target>,
    /// How many meshes or runs of one it has put on the GPU (`meshes_made`).
    meshes_made: u64,
    /// The ID pass is drawn (`set_draw_ids`).
    draw_ids: bool,
    /// Pictures laid in the model (`Scene::images`): how they are drawn,
    /// each picture on the GPU by its key and each image by its own, made
    /// when one comes, dropped when a frame comes without it.
    image_draw: ImageDraw,
    pictures: HashMap<u64, (wgpu::Texture, wgpu::TextureView)>,
    images: HashMap<u64, GpuImage>,
}

/// How a reference image is drawn: its pipeline, what each
/// picture binds, and the sampler they share.
struct ImageDraw {
    layout: wgpu::BindGroupLayout,
    pipeline: Later<wgpu::RenderPipeline>,
    sampler: wgpu::Sampler,
}

/// A reference image on the GPU: where it lies and how see-through it is
/// (`ImageUniform`), bound with its picture's texture.
struct GpuImage {
    picture: u64,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

/// A reference image's corners and opacity, as `image.wgsl` reads them.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ImageUniform {
    corners: [[f32; 4]; 4],
    look: [f32; 4],
}

impl ImageUniform {
    fn of(image: &crate::scene::SceneImage) -> Self {
        let c = |p: [f32; 3]| [p[0], p[1], p[2], 1.0];
        Self {
            corners: image.corners.map(c),
            look: [image.opacity.clamp(0.0, 1.0), 0.0, 0.0, 0.0],
        }
    }
}

impl Renderer {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, config: RendererConfig) -> Self {
        let made = Pipelines::new(&device, config);
        let [
            background_pipeline,
            mesh_solid_pipeline,
            mesh_pipeline,
            line_pipeline,
            prepass_solid_pipeline,
            prepass_pipeline,
            shadow_solid_pipeline,
            shadow_pipeline,
            ground_pipeline,
            ground_prepass_pipeline,
            line_top_pipeline,
            fill_pipeline,
            fill_top_pipeline,
            mesh_preview_pipeline,
            mesh_cut_pipeline,
            mesh_xray_pipeline,
            through_pipeline,
            mesh_wire_pipeline,
            mesh_clear_back_pipeline,
            mesh_clear_front_pipeline,
            mesh_id_pipeline,
            data_pipeline,
            line_under_pipeline,
            line_hidden_pipeline,
            line_through_pipeline,
            clear_depth_pipeline,
            solid_count_pipeline,
            through_depth_pipeline,
            prepass_cut_pipeline,
            line_behind_pipeline,
            line_id_pipeline,
            image_pipeline,
            wood_solid_pipeline,
            wood_pipeline,
            wood_cut_pipeline,
        ] = made.pipes.clone();
        let Kit {
            globals_layout,
            object_layout,
            clear_layout,
            image_layout,
            ..
        } = &*made.kit;
        // each renderer's own, as what they are told for a frame is
        let (d1, d2) = (device.clone(), device.clone());
        let occlusion_passes = soon(move || OcclusionPasses::new(&d1));
        let shadow_fit = soon(move || ShadowFit::new(&d2));
        let stand_ins = EffectStandIns::new(&device, &queue);
        let image_draw = ImageDraw {
            layout: image_layout.clone(),
            pipeline: image_pipeline,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("cad-image"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }),
        };

        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cad-globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let empty_clear_group = {
            let s = &stand_ins;
            scene_group(
                &device,
                clear_layout,
                [&s.depth, &s.z, &s.occlusion, &s.z, &s.depth, &s.depth],
                &s.shadow_sampler,
            )
        };
        let matcap = Self::matcap_texture(&device, &queue, &[0x9a, 0x9e, 0xa6, 255], 1);
        let id_sets = IdSets::new(&device, 1);
        let looks = LookTable::new(&device, 1);
        let env_none = environment::stand_in(&device, &queue);
        let globals_bind_group = Self::globals_bind_group(
            &device,
            globals_layout,
            &globals_buffer,
            &matcap,
            &id_sets.view,
            &looks.view,
            &env_none,
        );
        let identity_object = Self::object_uniform(
            &device,
            object_layout,
            &ObjectUniform::plain(glam::Mat4::IDENTITY.to_cols_array_2d(), [0.0; 4], 0),
        );

        Self {
            device,
            queue,
            config,
            _made: made.clone(),
            background_pipeline,
            ground_pipeline,
            ground_prepass_pipeline,
            mesh_pipeline,
            mesh_solid_pipeline,
            mesh_cut_pipeline,
            wood_pipeline,
            wood_solid_pipeline,
            wood_cut_pipeline,
            mesh_preview_pipeline,
            mesh_xray_pipeline,
            through_depth_pipeline,
            through_pipeline,
            line_through_pipeline,
            mesh_wire_pipeline,
            line_hidden_pipeline,
            mesh_clear_back_pipeline,
            mesh_clear_front_pipeline,
            mesh_id_pipeline,
            fill_pipeline,
            fill_top_pipeline,
            data_pipeline,
            line_pipeline,
            line_under_pipeline,
            clear_depth_pipeline,
            solid_count_pipeline,
            clear_layout: clear_layout.clone(),
            empty_clear_group,
            line_top_pipeline,
            line_behind_pipeline,
            line_id_pipeline,
            shadow_pipeline,
            shadow_solid_pipeline,
            prepass_pipeline,
            prepass_solid_pipeline,
            prepass_cut_pipeline,
            occlusion_passes,
            shadow_fit,
            shadow_map: None,
            occlusion_targets: None,
            stand_ins,
            quality: EffectsQuality::default(),
            env: None,
            env_none,
            refine: None,
            print: None,
            prepass_made: None,
            occlusion_made: None,
            fitted: None,
            shadow_made: None,
            effects_drawn: Default::default(),
            globals_buffer,
            globals_layout: globals_layout.clone(),
            globals_bind_group,
            id_sets,
            looks,
            matcap,
            matcap_key: None,
            object_layout: object_layout.clone(),
            identity_object,
            overlay_buffers: Vec::new(),
            fill_buffer: None,
            fill_top_buffer: None,
            fill_ends: Default::default(),
            kept_fills: HashMap::new(),
            data: HashMap::new(),
            objects: HashMap::new(),
            shared: HashMap::new(),
            copies: HashMap::new(),
            edge_color: None,
            scene: None,
            aside: Vec::new(),
            target: None,
            meshes_made: 0,
            draw_ids: false,
            image_draw,
            pictures: HashMap::new(),
            images: HashMap::new(),
        }
    }

    /// The scene's reference images on the GPU: a picture
    /// uploaded when its key comes, an image bound to it, where each lies
    /// written every frame, what a frame comes without let go.
    fn upload_images(&mut self, scene: &Scene) {
        self.pictures
            .retain(|key, _| scene.images.iter().any(|i| i.picture == *key));
        self.images.retain(|key, gpu| {
            scene
                .images
                .iter()
                .any(|i| i.key == *key && i.picture == gpu.picture)
        });
        for image in &scene.images {
            if !self.pictures.contains_key(&image.picture)
                && let Some(made) = self.picture_texture(&image.pixels)
            {
                self.pictures.insert(image.picture, made);
            }
            let Some((_, view)) = self.pictures.get(&image.picture) else {
                continue;
            };
            let uniform = ImageUniform::of(image);
            if let Some(gpu) = self.images.get(&image.key) {
                self.queue
                    .write_buffer(&gpu.uniform, 0, bytemuck::bytes_of(&uniform));
                continue;
            }
            let buffer = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("cad-image"),
                    contents: bytemuck::bytes_of(&uniform),
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                });
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("cad-image"),
                layout: &self.image_draw.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.image_draw.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: buffer.as_entire_binding(),
                    },
                ],
            });
            self.images.insert(
                image.key,
                GpuImage {
                    picture: image.picture,
                    uniform: buffer,
                    bind_group,
                },
            );
        }
    }

    /// A picture's texture, each of its levels uploaded; none for a
    /// picture with no pixels.
    fn picture_texture(
        &self,
        p: &crate::scene::ImagePixels,
    ) -> Option<(wgpu::Texture, wgpu::TextureView)> {
        if p.levels.is_empty() || p.width == 0 || p.height == 0 {
            return None;
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cad-image"),
            size: wgpu::Extent3d {
                width: p.width,
                height: p.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: p.levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            // sRGB as the screen shows it, the target being no sRGB one,
            // as a matcap is
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let (mut w, mut h) = (p.width, p.height);
        for (level, bytes) in p.levels.iter().enumerate() {
            if bytes.len() == (w * h * 4) as usize {
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: level as u32,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    bytes,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(4 * w),
                        rows_per_image: Some(h),
                    },
                    wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                );
            }
            (w, h) = ((w / 2).max(1), (h / 2).max(1));
        }
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Some((texture, view))
    }

    /// The scene's reference images, each where it lies.
    fn draw_images(&self, pass: &mut wgpu::RenderPass<'_>, scene: &Scene) {
        let drawn: Vec<&GpuImage> = scene
            .images
            .iter()
            .filter_map(|i| self.images.get(&i.key))
            .collect();
        if drawn.is_empty() {
            return;
        }
        pass.set_pipeline(&self.image_draw.pipeline);
        pass.set_bind_group(0, &self.globals_bind_group, &[]);
        for gpu in drawn {
            pass.set_bind_group(1, &gpu.bind_group, &[]);
            pass.draw(0..6, 0..1);
        }
    }

    /// Draws the ID pass too, each pixel's pick id into `id_texture`: off
    /// unless asked. Nothing in the app reads it (picking is on the CPU,
    /// `raypick`); a test reads it to see the pick ids the shader works
    /// out, which its highlighting goes by.
    pub fn set_draw_ids(&mut self, on: bool) {
        self.draw_ids = on;
    }

    /// Refines the view while it is still (a trial; off
    /// unless asked): see `refine`.
    pub fn set_refine(&mut self, on: bool) {
        if on != self.refine.is_some() {
            self.refine = on.then(|| Refine::new(&self.device, self.config.color_format));
        }
    }

    /// Samples of a still view are still to come: the caller draws
    /// another frame (`render` again with the same scene) soon.
    pub fn refining(&self) -> bool {
        self.refine.as_ref().is_some_and(Refine::refining)
    }

    /// How many meshes, or runs of one (`MeshData::batches`), it has put
    /// on the GPU so far: a change to one body of a part makes one.
    pub fn meshes_made(&self) -> u64 {
        self.meshes_made
    }

    /// How many times it has drawn the prepass, fitted the shadow map and
    /// drawn the map so far: a frame that changes nothing
    /// they are made from (a hover, a refining frame) draws none again.
    pub fn effects_drawn(&self) -> effects::EffectsDrawn {
        self.effects_drawn
    }

    /// What there is to draw of `scene`, what is shown of it: its runs (a
    /// draw call each, in each pass), their triangles and the edge segments
    /// the last frame drew them by.
    pub fn load_of(&self, scene: &Scene) -> [u64; 3] {
        let runs = scene
            .objects
            .iter()
            .filter(|o| o.visible)
            .filter_map(|o| self.objects.get(&o.name))
            .flat_map(|o| &o.batches);
        runs.fold([0; 3], |[n, t, s], b| {
            let triangles = b.mesh.index_count / 3;
            [n + 1, t + u64::from(triangles), s + b.lines.len() as u64]
        })
    }

    /// Waits until the GPU has drawn all it was given, to time it.
    pub fn wait(&self) {
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
    }

    pub fn config(&self) -> RendererConfig {
        self.config
    }

    fn matcap_texture(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        rgba: &[u8],
        size: u32,
    ) -> (wgpu::Texture, wgpu::TextureView, wgpu::Sampler) {
        let extent = wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        };
        // the image is sRGB: sampled, it comes back as the screen shows it
        // (the target is not sRGB)
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cad-matcap"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * size),
                rows_per_image: Some(size),
            },
            extent,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("cad-matcap"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        (texture, view, sampler)
    }

    fn globals_bind_group(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        buffer: &wgpu::Buffer,
        matcap: &(wgpu::Texture, wgpu::TextureView, wgpu::Sampler),
        ids: &wgpu::TextureView,
        looks: &wgpu::TextureView,
        env: &EnvGpu,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cad-globals"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&matcap.1),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&matcap.2),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(ids),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&env.view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&env.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(looks),
                },
            ],
        })
    }

    /// Group 0 again, after one of its textures changed.
    fn rebind_globals(&mut self) {
        self.globals_bind_group = Self::globals_bind_group(
            &self.device,
            &self.globals_layout,
            &self.globals_buffer,
            &self.matcap,
            &self.id_sets.view,
            &self.looks.view,
            self.env.as_ref().map_or(&self.env_none, |e| &e.gpu),
        );
    }

    /// Lights the Render look from an environment:
    /// `key` names it, and `prepare` makes it (`environment::prepare`),
    /// asked only when the key is not the one lighting already; `None`,
    /// or nothing prepared, the studio again. The theme's background
    /// stays behind the part.
    pub fn set_environment(
        &mut self,
        key: Option<u64>,
        prepare: impl FnOnce() -> Option<Prepared>,
    ) {
        if self.env.as_ref().map(|e| e.key) != key {
            self.env = key.and_then(|k| Some((k, prepare()?))).map(|(key, p)| Env {
                key,
                light: EnvLight::of(&p),
                gpu: environment::upload(&self.device, &self.queue, &p),
            });
            self.rebind_globals();
        }
    }

    /// Writes the scene's selected and created ids into the id-set
    /// texture when they changed, a bigger texture when they outgrew it.
    fn upload_id_sets(&mut self, scene: &Scene) {
        let sets = &self.id_sets;
        if sets.from.0 == scene.selected
            && sets.from.1 == scene.created
            && sets.from.2 == scene.preselected_set
        {
            return;
        }
        let (mut ids, counts) = id_sets(&scene.selected, &scene.created, &scene.preselected_set);
        let rows = (ids.len() as u32).div_ceil(ID_ROW);
        if rows > self.id_sets.rows {
            self.id_sets = IdSets::new(&self.device, rows.next_power_of_two());
            self.rebind_globals();
        }
        if rows > 0 {
            ids.resize((rows * ID_ROW) as usize, 0);
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.id_sets.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(&ids),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * ID_ROW),
                    rows_per_image: Some(rows),
                },
                wgpu::Extent3d {
                    width: ID_ROW,
                    height: rows,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.id_sets.from = (
            scene.selected.clone(),
            scene.created.clone(),
            scene.preselected_set.clone(),
        );
        self.id_sets.counts = counts;
    }

    /// The matcap `Shading::Matcap` draws with: a square RGBA8 image of a
    /// lit sphere, edge to edge (`looks::Matcap::image`). `key` says which,
    /// so the same one is not uploaded again.
    pub fn set_matcap(&mut self, key: u64, rgba: &[u8], size: u32) {
        if self.matcap_key == Some(key) || rgba.len() != (size * size * 4) as usize {
            return;
        }
        self.matcap = Self::matcap_texture(&self.device, &self.queue, rgba, size);
        self.rebind_globals();
        self.matcap_key = Some(key);
    }

    fn object_uniform(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        value: &ObjectUniform,
    ) -> (wgpu::Buffer, wgpu::BindGroup) {
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("cad-object"),
            contents: bytemuck::bytes_of(value),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cad-object"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        (buffer, bind_group)
    }

    fn ensure_target(&mut self, width: u32, height: u32) {
        let size = (width.max(1), height.max(1));
        if self
            .target
            .as_ref()
            .is_some_and(|t| t.size == size && t.ids.is_some() == self.draw_ids)
        {
            return;
        }
        let extent = wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        };
        let depth = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cad-depth"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            // read by the edges after the faces (`hidden_at_centre`)
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
        let clear_depth = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cad-clear-depth"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let clear_depth_view = clear_depth.create_view(&wgpu::TextureViewDescriptor::default());
        let solid_count = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cad-solid-count"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SOLID_COUNT_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let solid_count_view = solid_count.create_view(&wgpu::TextureViewDescriptor::default());
        let s = &self.stand_ins;
        let stand_in_group = |faces: &wgpu::TextureView| {
            scene_group(
                &self.device,
                &self.clear_layout,
                [
                    &clear_depth_view,
                    &solid_count_view,
                    &s.occlusion,
                    &s.z,
                    &s.depth,
                    faces,
                ],
                &s.shadow_sampler,
            )
        };
        let (clear_bind_group, lines_bind_group, prepass_bind_group) = (
            stand_in_group(&s.depth),
            stand_in_group(&depth_view),
            stand_in_group(&s.depth),
        );
        let ids = self.draw_ids.then(|| {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("cad-id"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: ID_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            (texture, view)
        });
        self.target = Some(Target {
            size,
            depth_view,
            clear_depth_view,
            solid_count_view,
            clear_bind_group,
            lines_bind_group,
            prepass_bind_group,
            through_depth_view: None,
            effects_made: (None, None),
            ids,
        });
    }

    /// The depth of what is lit through what is in front of it, as large as
    /// the target: most frames light nothing so, and a view that never does
    /// never makes it.
    fn ensure_through_depth(&mut self) {
        let Some(t) = self
            .target
            .as_mut()
            .filter(|t| t.through_depth_view.is_none())
        else {
            return;
        };
        let depth = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cad-through-depth"),
            size: wgpu::Extent3d {
                width: t.size.0,
                height: t.size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            // no shader reads it, but the pass that draws against it reads it
            // as an attachment, which Direct3D 12 takes only of a texture a
            // shader may read: without this every frame with something lit so
            // was refused and the device lost
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        t.through_depth_view = Some(depth.create_view(&wgpu::TextureViewDescriptor::default()));
    }

    /// Shadows' and AO's qualities (Settings › Appearance): a change makes
    /// their textures again on the next frame that shows them.
    pub fn set_quality(&mut self, quality: EffectsQuality) {
        self.quality = quality;
    }

    /// The shadow map and the prepass's and AO's textures as the frame
    /// needs them (`shadows`, `occlusion`): made at their qualities' and
    /// the target's sizes, let go when not shown; the target's group 2
    /// made again when any is. The prepass is drawn for AO, and for
    /// shadows where the GPU fits their map to it.
    fn ensure_effects(&mut self, shadows: bool, occlusion: bool) {
        let size = self.quality.shadows.shadow_size();
        if !shadows {
            self.shadow_map = None;
        } else if self.shadow_map.as_ref().is_none_or(|m| m.size != size) {
            self.shadow_map = Some(ShadowMap::new(&self.device, size));
            self.shadow_made = None;
        }
        // ensure_target made it
        let view_size = self.target.as_ref().map(|t| t.size).unwrap();
        let prepass = occlusion || (shadows && self.shadow_fit.is_some());
        let divisor = if occlusion {
            self.quality.occlusion.occlusion_divisor()
        } else {
            effects::FIT_DIVISOR
        };
        if !prepass {
            self.occlusion_targets = None;
        } else if self
            .occlusion_targets
            .as_ref()
            .is_none_or(|o| o.view_size != view_size || o.divisor != divisor)
        {
            self.occlusion_targets = Some(self.occlusion_passes.targets(
                &self.device,
                view_size,
                divisor,
                (**self.shadow_fit).as_ref(),
            ));
            self.prepass_made = None;
            self.occlusion_made = None;
            self.fitted = None;
        }
        // AO's textures bound only while it shows: drawn for shadows
        // alone, they hold no occlusion
        let occlusion_targets = self.occlusion_targets.as_ref().filter(|_| occlusion);
        let made = (
            occlusion_targets.map(|o| o.size),
            self.shadow_map.as_ref().map(|m| m.size),
        );
        let Some(t) = self.target.as_mut() else {
            return;
        };
        if t.effects_made == made {
            return;
        }
        let s = &self.stand_ins;
        let (occ, z) = match occlusion_targets {
            Some(o) => (&o.blurred, &o.z),
            None => (&s.occlusion, &s.z),
        };
        let map = self.shadow_map.as_ref().map_or(&s.depth, |m| &m.view);
        t.clear_bind_group = scene_group(
            &self.device,
            &self.clear_layout,
            [
                &t.clear_depth_view,
                &t.solid_count_view,
                occ,
                z,
                map,
                &s.depth,
            ],
            &s.shadow_sampler,
        );
        t.lines_bind_group = scene_group(
            &self.device,
            &self.clear_layout,
            [
                &t.clear_depth_view,
                &t.solid_count_view,
                occ,
                z,
                map,
                &t.depth_view,
            ],
            &s.shadow_sampler,
        );
        // the prepass writes AO's view depths: they cannot be bound too
        t.prepass_bind_group = scene_group(
            &self.device,
            &self.clear_layout,
            [
                &t.clear_depth_view,
                &t.solid_count_view,
                &s.occlusion,
                &s.z,
                &s.depth,
                &s.depth,
            ],
            &s.shadow_sampler,
        );
        t.effects_made = made;
    }

    /// An environment lights this frame: the Render look, not Draft
    /// Analysis.
    fn env_lights(&self, scene: &Scene) -> bool {
        self.env.is_some() && scene.shading == Shading::Materials && scene.draft.is_none()
    }

    /// What of shadows and AO this frame draws, and from where: the
    /// scene's switches, in a look they go with (not Zebra or Draft
    /// Analysis, checks of the surface), with something to draw.
    fn plan_effects(&self, scene: &Scene, camera: &Camera, aspect: f64) -> EffectsFrame {
        if scene.shading == Shading::Zebra
            || scene.draft.is_some()
            || scene.wireframe
            || !(scene.shadows || scene.occlusion)
        {
            return EffectsFrame::default();
        }
        let Some([lo, hi]) = scene.bounds() else {
            return EffectsFrame::default();
        };
        let bounds = [
            glam::DVec3::from(lo.map(f64::from)),
            glam::DVec3::from(hi.map(f64::from)),
        ];
        // the ground's shadows are taken too: the map covers it
        let ground = scene
            .ground
            .then(|| effects::ground(bounds, camera))
            .flatten();
        let lit = match ground {
            Some([x, y, z, half]) => {
                let (x, y, z, half) = (x as f64, y as f64, z as f64, half as f64);
                [
                    bounds[0].min(glam::DVec3::new(x - half, y - half, z)),
                    bounds[1].max(glam::DVec3::new(x + half, y + half, z)),
                ]
            }
            None => bounds,
        };
        // the key, fixed to the camera as the studio is (an environment's
        // its own, turned with it): to the world
        let towards = self
            .env
            .as_ref()
            .filter(|_| self.env_lights(scene))
            .and_then(|e| e.light.key)
            .map_or(crate::looks::KEY, |k| k.dir.to_array());
        let key = camera
            .view_matrix()
            .inverse()
            .transform_vector3(glam::DVec3::from(towards.map(f64::from)))
            .normalize();
        // the map as wide as what of the box the view takes in, until the
        // GPU fits it to the faces in view (`fit_shadow_map`)
        let shadow = scene
            .shadows
            .then(|| {
                let light = LightView::new(lit, key)?;
                let in_view = light.in_view(camera, aspect)?;
                Some(ShadowPlan {
                    light,
                    in_view,
                    frame: light.frame(in_view, self.quality.shadows.shadow_size()),
                    towards: key.as_vec3(),
                })
            })
            .flatten();
        let occlusion = scene
            .occlusion
            .then(|| effects::occlusion_radius(bounds) as f32);
        EffectsFrame {
            shadow,
            occlusion,
            ground,
        }
    }

    /// Puts what was uploaded of the scene drawn last aside, and takes back
    /// what was kept of `scene`, if it still is: its objects' versions say
    /// what of it changed since.
    fn put_aside(&mut self, scene: &Scene) {
        let objects = std::mem::take(&mut self.objects);
        let shared = std::mem::take(&mut self.shared);
        let copies = std::mem::take(&mut self.copies);
        let data = std::mem::take(&mut self.data);
        let last = self.scene.replace((scene.id(), scene.life()));
        if let Some((id, life)) = last.filter(|(_, life)| life.strong_count() > 0) {
            // a mesh several objects share is one mesh
            let mut seen = std::collections::HashSet::new();
            let bytes = (objects.values().flat_map(|o| &o.batches))
                .map(|b| &b.mesh)
                .chain(shared.values().map(|(_, m)| m))
                .filter(|m| seen.insert(std::sync::Arc::as_ptr(m)))
                .map(|m| {
                    m.vertex_buffer.size()
                        + m.index_buffer.size()
                        + m.edge_buffer.as_ref().map_or(0, |b| b.size())
                })
                .sum::<u64>()
                + (data.values())
                    .map(|d| d.vertex_buffer.size() + d.index_buffer.size())
                    .sum::<u64>();
            self.aside.push(Aside {
                scene: id,
                life,
                objects,
                shared,
                copies,
                data,
                bytes,
            });
        }
        if let Some(i) = self.aside.iter().position(|a| a.scene == scene.id()) {
            let a = self.aside.remove(i);
            self.objects = a.objects;
            self.shared = a.shared;
            self.copies = a.copies;
            self.data = a.data;
        }
        while self.aside.iter().map(|a| a.bytes).sum::<u64>() > ASIDE_MOST {
            self.aside.remove(0);
        }
    }

    fn upload_objects(&mut self, scene: &Scene, theme: &Theme) {
        // another document's or tab's scene: names and versions repeat
        // across scenes, so nothing uploaded for the last one is drawn for it
        // (a tab showed the other tab's part)
        self.aside.retain(|a| a.life.strong_count() > 0);
        if self.scene.as_ref().map(|s| s.0) != Some(scene.id()) {
            self.put_aside(scene);
        }
        // another theme: the edges were made in the last one's colour, and
        // kept it until the part changed (an edit cancelled showed the new
        // one)
        if self.edge_color != Some(theme.cad.edge) {
            self.edge_color = Some(theme.cad.edge);
            self.aside.clear();
            self.objects.clear();
            self.shared.clear();
            self.copies.clear();
        }
        let names: HashSet<&ObjectName> = scene.objects.iter().map(|o| &o.name).collect();
        self.objects.retain(|name, _| names.contains(name));
        let keys: HashSet<&str> = scene
            .objects
            .iter()
            .filter_map(|o| o.shared.as_ref().map(|(k, _)| k.as_str()))
            .collect();
        self.shared.retain(|k, _| keys.contains(k.as_str()));
        self.copies.retain(|_, (m, _)| m.strong_count() > 0);
        let mut looks: Vec<[f32; 4]> = Vec::with_capacity(self.looks.from.len());
        for obj in &scene.objects {
            let flags = {
                let mut f = 0u32;
                if obj.color.is_some() {
                    f |= 1;
                }
                // a body's mesh: lit as its material or the matcap, unless it
                // is painted, its
                // edges hidden with the Edges switch
                if (!obj.mesh.group_bodies.is_empty() && !obj.painted) || obj.lit_as_body {
                    f |= 16;
                }
                if !obj.mesh.indices.is_empty() {
                    f |= 32;
                }
                if obj.highlight == Highlight::RolledBack {
                    f |= 2;
                }
                if obj.highlight == Highlight::Error {
                    f |= 4;
                }
                if obj.highlight == Highlight::Preview {
                    f |= 8;
                }
                if obj.highlight == Highlight::Ghost {
                    f |= 8 | 128;
                }
                if obj.highlight == Highlight::Aside {
                    f |= 8 | 128 | 512;
                }
                if obj.highlight == Highlight::Removed {
                    f |= 8;
                }
                // see-through: a ghost, its edges faint too
                if obj.see_through {
                    f |= 8 | 128 | 512;
                }
                if obj.faint_edges {
                    f |= 512;
                }
                // lit whole as hovered (an assembly's component, its row
                // pointed at in the tree)
                if obj.highlight == Highlight::Preselected {
                    f |= 256;
                }
                // a section's own cut faces: never cut away
                if obj.uncut {
                    f |= 2048;
                }
                f
            };
            let mut uniform = ObjectUniform::plain(
                obj.transform,
                obj.color.unwrap_or(theme.cad.face).to_array(),
                flags,
            );
            // the slot its pick ids say, whatever mesh it draws
            uniform.flags[1] = obj.slot as u32 + 1;
            if obj.group_looks.iter().flatten().any(|l| l.is_clear())
                || obj.face_looks.iter().any(|(_, l)| l.is_clear())
            {
                uniform.flags[0] |= 64;
            }
            // An extension's surfaces write depth over the faces they lie on,
            // pulled in front, meshed apart from them: its edges keep the
            // depth test alone there (`hidden_at_centre`).
            if !scene.data.is_empty() {
                uniform.flags[0] |= 1024;
            }
            let (first, count) = push_looks(&mut looks, obj);
            uniform.flags[2] = first;
            uniform.flags[3] = count;
            if self
                .objects
                .get(&obj.name)
                .is_none_or(|gpu| gpu.version != obj.mesh_version)
            {
                let old = self.objects.remove(&obj.name);
                let batches = self.make_batches(obj, old, theme, &uniform);
                self.objects.insert(
                    obj.name.clone(),
                    GpuObject {
                        version: obj.mesh_version,
                        batches,
                    },
                );
            }
            if let Some(p) = &mut self.print {
                obj.name.hash(p);
                p.write_u64(obj.mesh_version);
                p.write_u8(u8::from(obj.visible));
                p.write(bytemuck::bytes_of(&uniform));
            }
            // (as `fs_mesh` says it: see-through, a preview, left faint)
            let opaque = uniform.flags[0] & (2 | 8) == 0 && uniform.color[3] >= 1.0;
            let clear_faces = scene.shading == Shading::Materials
                && obj.face_looks.iter().any(|(_, l)| l.is_clear());
            let clear = |groups: &std::ops::Range<u32>| {
                scene.shading == Shading::Materials
                    && groups.clone().any(|g| {
                        let look = obj.group_looks.get(g as usize);
                        look.copied().flatten().is_some_and(|l| l.is_clear())
                    })
            };
            let materials = scene.shading == Shading::Materials;
            let grained_faces = obj.face_looks.iter().any(|(_, l)| l.grain.is_some());
            let grained = |groups: &std::ops::Range<u32>| {
                groups.clone().any(|g| {
                    let look = obj.group_looks.get(g as usize);
                    look.copied().flatten().is_some_and(|l| l.grain.is_some())
                })
            };
            if let Some(gpu) = self.objects.get_mut(&obj.name) {
                for b in &mut gpu.batches {
                    b.solid = opaque && !clear_faces && !clear(&b.groups);
                    b.wood = materials && (grained_faces || grained(&b.groups));
                    uniform.bases = b.bases;
                    uniform.model = if b.from == glam::DMat4::IDENTITY {
                        obj.transform
                    } else {
                        (glam::Mat4::from_cols_array_2d(&obj.transform) * b.from.as_mat4())
                            .to_cols_array_2d()
                    };
                    // as it is on the GPU already: a turn of the camera moves
                    // nothing of the model's
                    if b.written != Some(uniform) {
                        self.queue
                            .write_buffer(&b.uniform, 0, bytemuck::bytes_of(&uniform));
                        b.written = Some(uniform);
                    }
                }
            }
        }
        if let Some(p) = &mut self.print {
            p.write(bytemuck::cast_slice(&looks));
        }
        self.upload_looks(looks);
    }

    /// Writes the bodies' looks (`push_looks`) into their texture when they
    /// changed, a bigger one when they outgrew it.
    fn upload_looks(&mut self, mut looks: Vec<[f32; 4]>) {
        if self.looks.from == looks {
            return;
        }
        let rows = (looks.len() as u32).div_ceil(LOOK_ROW);
        if rows > self.looks.rows {
            self.looks = LookTable::new(&self.device, rows.next_power_of_two());
            self.rebind_globals();
        }
        let held = looks.len();
        if rows > 0 {
            looks.resize((rows * LOOK_ROW) as usize, [0.0; 4]);
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.looks.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(&looks),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(16 * LOOK_ROW),
                    rows_per_image: Some(rows),
                },
                wgpu::Extent3d {
                    width: LOOK_ROW,
                    height: rows,
                    depth_or_array_layers: 1,
                },
            );
        }
        looks.truncate(held);
        self.looks.from = looks;
    }

    /// An object's runs on the GPU: those of `old` whose key it has
    /// again kept, the others made (all of them for a mesh with none). An
    /// instance draws its part's one mesh when that is up; else
    /// it is made here, and kept for the others.
    fn make_batches(
        &mut self,
        obj: &crate::scene::RenderObject,
        old: Option<GpuObject>,
        theme: &Theme,
        uniform: &ObjectUniform,
    ) -> Vec<GpuBatch> {
        // (the points its triangles use: one with bodies left out has theirs)
        let mesh = &obj.mesh;
        let used = if mesh.indices.len() >= mesh.positions.len() {
            0..mesh.positions.len() as u32
        } else {
            let ends = mesh
                .indices
                .iter()
                .fold((u32::MAX, 0), |(lo, hi), &i| (i.min(lo), (i + 1).max(hi)));
            ends.0.min(ends.1)..ends.1
        };
        let whole_fits = used.len() as u64
            <= self.device.limits().max_buffer_size / std::mem::size_of::<MeshVertex>() as u64;
        let whole = |mesh: &MeshData| MeshBatch {
            key: 0,
            vertices: used.clone(),
            indices: 0..mesh.indices.len() as u32,
            segments: 0..mesh.edges.segments.len() as u32,
            bases: [0; 4],
            copy: None,
        };
        // an instance's mesh is one run, but where bodies in it are drawn
        // from one copy or it is more than a buffer holds
        let one =
            obj.shared.is_some() && whole_fits && obj.mesh.batches.iter().all(|b| b.copy.is_none());
        let runs: Vec<(Option<u64>, MeshBatch)> = if one || obj.mesh.batches.is_empty() {
            vec![(None, whole(&obj.mesh))]
        } else {
            obj.mesh
                .batches
                .iter()
                .map(|b| (Some(b.key), b.clone()))
                .collect()
        };
        let mut kept: HashMap<u64, GpuBatch> = old
            .into_iter()
            .flat_map(|o| o.batches)
            .filter_map(|b| b.key.map(|k| (k, b)))
            .collect();
        let mut out = Vec::with_capacity(runs.len());
        for (key, run) in runs {
            let groups = {
                let of = run.vertices.start as usize..run.vertices.end as usize;
                let of = mesh.groups.get(of).unwrap_or(&[]).iter();
                let ends = of.fold((u32::MAX, 0), |(lo, hi), &g| (g.min(lo), (g + 1).max(hi)));
                ends.0.min(ends.1)..ends.1
            };
            if let Some(mut b) = key.and_then(|k| kept.remove(&k)) {
                b.bases = run.bases;
                b.groups = groups;
                out.push(b);
                continue;
            }
            // drawn elsewhere too: by what it is, not by whose it is
            let copy = run
                .copy
                .or_else(|| Some((key.filter(|_| obj.shared.is_some())?, glam::DMat4::IDENTITY)));
            if let Some((what, at)) = copy {
                let made = self
                    .copies
                    .get(&what)
                    .and_then(|(m, from)| Some((m.upgrade()?, *from)));
                let (mesh, first) = made.unwrap_or_else(|| {
                    self.meshes_made += 1;
                    let m = std::sync::Arc::new(self.make_mesh(&obj.mesh, &run, theme));
                    self.copies
                        .insert(what, (std::sync::Arc::downgrade(&m), at));
                    (m, at)
                });
                let (uniform, bind_group) =
                    Self::object_uniform(&self.device, &self.object_layout, uniform);
                out.push(GpuBatch {
                    key,
                    lines: crate::line_levels::fitting(&mesh.edge_levels, f32::INFINITY),
                    mesh,
                    bases: run.bases,
                    from: if first == at {
                        glam::DMat4::IDENTITY
                    } else {
                        at * first.inverse()
                    },
                    uniform,
                    written: None,
                    groups: groups.clone(),
                    solid: false,
                    wood: false,
                    seen: true,
                    bind_group,
                });
                continue;
            }
            let reuse = obj.shared.as_ref().and_then(|(k, generation)| {
                self.shared
                    .get(k)
                    .filter(|(g, _)| g == generation)
                    .map(|(_, m)| m.clone())
            });
            let mesh = match reuse {
                Some(m) => m,
                None => {
                    self.meshes_made += 1;
                    let m = std::sync::Arc::new(self.make_mesh(&obj.mesh, &run, theme));
                    if let Some((k, generation)) = &obj.shared {
                        self.shared.insert(k.clone(), (*generation, m.clone()));
                    }
                    m
                }
            };
            let (uniform, bind_group) =
                Self::object_uniform(&self.device, &self.object_layout, uniform);
            out.push(GpuBatch {
                key,
                lines: crate::line_levels::fitting(&mesh.edge_levels, f32::INFINITY),
                mesh,
                bases: run.bases,
                from: glam::DMat4::IDENTITY,
                uniform,
                written: None,
                groups,
                solid: false,
                wood: false,
                seen: true,
                bind_group,
            });
        }
        out
    }

    /// Finds the runs that can be in the frame `view_proj` makes, `size`
    /// pixels: zoomed in on a corner of a big assembly, the rest of it was
    /// still put through every pass. A run is out when its
    /// box is wholly past one side of the view, or behind the eye. And how
    /// finely each one's edges are drawn: by its size in the frame.
    fn mark_seen(&mut self, view_proj: glam::Mat4, size: (u32, u32), scale: f32) {
        // a line is drawn wider than its box, and a refining view's samples
        // move by part of a pixel: so much more is taken as in the view
        let spare = |pixels: u32| 1.0 + 2.0 * 16.0 * scale.max(1.0) / pixels.max(1) as f32;
        let (wide, high) = (spare(size.0), spare(size.1));
        for b in self.objects.values_mut().flat_map(|o| &mut o.batches) {
            let [lo, hi] = b.mesh.bounds;
            let Some(written) = &b.written else {
                continue;
            };
            let to_clip = view_proj * glam::Mat4::from_cols_array_2d(&written.model);
            let corners: [glam::Vec4; 8] = std::array::from_fn(|k| {
                let at = |axis: usize| {
                    if k >> axis & 1 == 0 {
                        lo[axis]
                    } else {
                        hi[axis]
                    }
                };
                to_clip * glam::Vec4::new(at(0), at(1), at(2), 1.0)
            });
            let past = |out: &dyn Fn(&glam::Vec4) -> bool| corners.iter().all(out);
            b.seen = !(past(&|c| c.x > wide * c.w)
                || past(&|c| -c.x > wide * c.w)
                || past(&|c| c.y > high * c.w)
                || past(&|c| -c.y > high * c.w)
                || past(&|c| c.w <= 0.0));
            // pixels to a unit of the mesh at its nearest, at most: how fast
            // x / w and y / w change where the frame has it (|x / w| <= 1);
            // round the eye, no least w and so the finest
            let nearest = corners.iter().fold(f32::INFINITY, |w, c| w.min(c.w));
            let row = |k: usize| to_clip.row(k).truncate().length();
            let along = |k: usize, pixels: u32| 0.5 * pixels as f32 * (row(k) + row(3));
            let most = along(0, size.0).max(along(1, size.1));
            let scale = if nearest > 0.0 {
                most / nearest
            } else {
                f32::INFINITY
            };
            b.lines = crate::line_levels::fitting(&b.mesh.edge_levels, scale);
        }
    }

    /// Draws an object's triangles in the view with the pipeline set, if it
    /// has any on the GPU.
    fn draw_object(&self, pass: &mut wgpu::RenderPass<'_>, obj: &crate::scene::RenderObject) {
        let Some(gpu) = self.objects.get(&obj.name) else {
            return;
        };
        for b in (gpu.batches.iter()).filter(|b| b.seen && b.mesh.index_count > 0) {
            pass.set_bind_group(1, &b.bind_group, &[]);
            pass.set_vertex_buffer(0, b.mesh.vertex_buffer.slice(..));
            pass.set_index_buffer(b.mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..b.mesh.index_count, 0, 0..1);
        }
    }

    /// [`Self::draw_object`] with a pipeline for each run, in their order: those
    /// `with[0]`, `with[1]` where a run has wood in it, the second of each for the
    /// runs nothing shows through. `set` says which the pass has set, kept by the
    /// caller from object to object. `all`: what is out of the view too, for the
    /// shadows it throws into it.
    fn draw_runs(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        obj: &crate::scene::RenderObject,
        with: [[&Later<wgpu::RenderPipeline>; 2]; 2],
        set: &mut Option<(bool, bool)>,
        all: bool,
    ) {
        let Some(gpu) = self.objects.get(&obj.name) else {
            return;
        };
        for b in (gpu.batches.iter()).filter(|b| (all || b.seen) && b.mesh.index_count > 0) {
            let which = (b.wood, b.solid);
            if *set != Some(which) {
                let of = |(wood, solid): (bool, bool)| with[usize::from(wood)][usize::from(solid)];
                let new = of(which);
                if set.is_none_or(|was| !std::ptr::eq(of(was), new)) {
                    pass.set_pipeline(new);
                }
                *set = Some(which);
            }
            pass.set_bind_group(1, &b.bind_group, &[]);
            pass.set_vertex_buffer(0, b.mesh.vertex_buffer.slice(..));
            pass.set_index_buffer(b.mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..b.mesh.index_count, 0, 0..1);
        }
    }

    /// A run of a mesh on the GPU (`MeshBatch`; the whole mesh with no
    /// bases): its triangles and its edges, their pick ids and groups
    /// less its bases, the shader adding them back.
    fn make_mesh(&self, mesh: &MeshData, run: &MeshBatch, theme: &Theme) -> GpuMesh {
        let local = |id: u32| local_pick_id(id, &run.bases);
        let first = run.vertices.start as usize;
        let span = |r: &std::ops::Range<u32>| r.start as usize..r.end as usize;
        let mut vertices: Vec<MeshVertex> = span(&run.vertices)
            .map(|i| MeshVertex {
                position: mesh.positions[i],
                normal: mesh.normals.get(i).copied().unwrap_or([0.0, 0.0, 1.0]),
                pick_id: local(mesh.pick_ids.get(i).copied().unwrap_or(0)),
                group: mesh
                    .groups
                    .get(i)
                    .copied()
                    .unwrap_or(0)
                    .wrapping_sub(run.bases[3]),
            })
            .collect();
        let mut indices: Vec<u32> = mesh.indices[span(&run.indices)]
            .iter()
            .map(|&i| i - first as u32)
            .collect();
        let mut edge_instances = line_instances(&mesh.edges, span(&run.segments), theme.cad.edge);
        // A buffer past the device's limit is a validation error that
        // panics inside wgpu: a mesh that big (a solver's runaway
        // surface) is left undrawn, never the app ended.
        let max = self.device.limits().max_buffer_size;
        let bytes = |n: usize, each: usize| (n as u64).saturating_mul(each as u64);
        if bytes(vertices.len(), std::mem::size_of::<MeshVertex>()) > max
            || bytes(indices.len(), 4) > max
            || bytes(edge_instances.len(), std::mem::size_of::<LineInstance>()) > max
        {
            log::warn!(
                "a mesh of {} points and {} triangles is too big to draw: left out",
                vertices.len(),
                indices.len() / 3
            );
            vertices.clear();
            indices.clear();
            edge_instances.clear();
        }
        let vertex_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("cad-mesh-vertices"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
        let index_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("cad-mesh-indices"),
                contents: bytemuck::cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX,
            });
        for e in &mut edge_instances {
            e.pick_id = local(e.pick_id);
        }
        let points = vertices.iter().map(|v| v.position);
        let ends = edge_instances.iter().flat_map(|e| [e.a, e.b]);
        let drawn = points
            .chain(ends)
            .map(glam::Vec3::from)
            // (a line not drawn has no place)
            .filter(|p| p.is_finite());
        let bounds = drawn.fold(
            [glam::Vec3::INFINITY, glam::Vec3::NEG_INFINITY],
            |[lo, hi], p| [lo.min(p), hi.max(p)],
        );
        let whole = edge_instances.len();
        let mut edge_levels =
            crate::line_levels::add(&mut edge_instances, (bounds[1] - bounds[0]).length());
        if bytes(edge_instances.len(), std::mem::size_of::<LineInstance>()) > max {
            edge_instances.truncate(whole);
            edge_levels.truncate(1);
        }
        let edge_buffer = (!edge_instances.is_empty()).then(|| {
            self.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("cad-mesh-edges"),
                    contents: bytemuck::cast_slice(&edge_instances),
                    usage: wgpu::BufferUsages::VERTEX,
                })
        });
        GpuMesh {
            vertex_buffer,
            index_buffer,
            index_count: indices.len() as u32,
            edge_buffer,
            edge_levels,
            bounds,
        }
    }

    /// Uploads data surfaces whose version changed; drops the ones gone.
    fn upload_data(&mut self, scene: &Scene) {
        self.data
            .retain(|key, _| scene.data.iter().any(|d| &d.key == key));
        for d in &scene.data {
            if let Some(p) = &mut self.print {
                d.key.hash(p);
                p.write_u64(d.version);
            }
            if self
                .data
                .get(&d.key)
                .is_some_and(|g| g.version == d.version)
            {
                continue;
            }
            let vertices: Vec<DataVertex> = d
                .positions
                .iter()
                .enumerate()
                .map(|(i, p)| DataVertex {
                    position: *p,
                    normal: d.normals.get(i).copied().unwrap_or([0.0, 0.0, 1.0]),
                    color: d.colors.get(i).copied().unwrap_or_default().to_array(),
                })
                .collect();
            // past the device's limit wgpu panics as it maps the buffer: a
            // surface that big is left undrawn
            let max = self.device.limits().max_buffer_size;
            let bytes = |n: usize, each: usize| (n as u64).saturating_mul(each as u64);
            if bytes(vertices.len(), std::mem::size_of::<DataVertex>()) > max
                || bytes(d.indices.len(), 4) > max
            {
                log::warn!(
                    "a data surface of {} points is too big to draw: left out",
                    vertices.len()
                );
                self.data.remove(&d.key);
                continue;
            }
            if vertices.is_empty() || d.indices.is_empty() {
                self.data.remove(&d.key);
                continue;
            }
            let vertex_buffer = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("cad-data-vertices"),
                    contents: bytemuck::cast_slice(&vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                });
            let index_buffer = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("cad-data-indices"),
                    contents: bytemuck::cast_slice(&d.indices),
                    usage: wgpu::BufferUsages::INDEX,
                });
            self.data.insert(
                d.key.clone(),
                GpuData {
                    version: d.version,
                    vertex_buffer,
                    index_buffer,
                    index_count: d.indices.len() as u32,
                },
            );
        }
    }

    fn upload_overlays(&mut self, scene: &Scene, theme: &Theme) {
        self.overlay_buffers.clear();
        for set in &scene.overlays {
            let mut instances = line_instances(
                set,
                0..set.segments.len(),
                theme.cad.sketch_fully_constrained,
            );
            if instances.is_empty() {
                continue;
            }
            // never past what the device takes in one buffer: wgpu aborts
            // the app on it; what fits is drawn
            let most = (self.device.limits().max_buffer_size
                / std::mem::size_of_val(&instances[0]) as u64) as usize;
            if instances.len() > most {
                log::warn!(
                    "overlay of {} segments cut to the {most} one buffer holds",
                    instances.len()
                );
                instances.truncate(most);
            }
            let over = if set.on_top {
                Over::Top
            } else if set.behind_model {
                Over::Behind
            } else {
                Over::Depth
            };
            if let Some(p) = &mut self.print {
                p.write(bytemuck::cast_slice(&instances));
                p.write_u8(over as u8);
            }
            let buffer = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("cad-overlay"),
                    contents: bytemuck::cast_slice(&instances),
                    usage: wgpu::BufferUsages::VERTEX,
                });
            self.overlay_buffers
                .push((buffer, instances.len() as u32, over));
        }
        let buffer = |label: &str, mut fills: Vec<FillVertex>| {
            // never past what the device takes in one buffer, as with the
            // overlays above; whole triangles
            let most = (self.device.limits().max_buffer_size
                / std::mem::size_of::<FillVertex>() as u64) as usize;
            if fills.len() > most {
                log::warn!(
                    "{label}: {} points cut to what one buffer holds",
                    fills.len()
                );
                fills.truncate(most - most % 3);
            }
            (!fills.is_empty()).then(|| {
                let buffer = self
                    .device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some(label),
                        contents: bytemuck::cast_slice(&fills),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                (buffer, fills.len() as u32)
            })
        };
        let (fills, fills_top) = (
            fill_vertices(&scene.fills, false),
            fill_vertices(&scene.fills, true),
        );
        if let Some(p) = &mut self.print {
            p.write(bytemuck::cast_slice(&fills));
            p.write(bytemuck::cast_slice(&fills_top));
            for kept in &scene.kept_fills {
                kept.key.hash(p);
            }
        }
        self.fill_buffer = buffer("cad-fills", fills);
        self.fill_top_buffer = buffer("cad-fills-top", fills_top);
        self.fill_ends = [false, true].map(|on_top| fill_ends(&scene.fills, on_top));
        self.kept_fills
            .retain(|key, _| scene.kept_fills.iter().any(|k| k.key == *key));
        for kept in &scene.kept_fills {
            if self.kept_fills.contains_key(&kept.key) {
                continue;
            }
            let vertices = fill_vertices(std::slice::from_ref(&*kept.fill), kept.fill.on_top);
            if let Some(made) = buffer("cad-kept-fill", vertices) {
                self.kept_fills.insert(kept.key, made);
            }
        }
    }

    /// The scene's fills drawn on top (`on_top`) or the others: their
    /// buffer, the kept ones each where it goes among them.
    fn draw_fills(&self, pass: &mut wgpu::RenderPass<'_>, scene: &Scene, on_top: bool) {
        let buffer = if on_top {
            &self.fill_top_buffer
        } else {
            &self.fill_buffer
        };
        let kept: Vec<(usize, u64)> = scene
            .kept_fills
            .iter()
            .filter(|k| k.fill.on_top == on_top)
            .map(|k| (k.at, k.key))
            .collect();
        if buffer.is_none() && kept.is_empty() {
            return;
        }
        pass.set_pipeline(if on_top {
            &self.fill_top_pipeline
        } else {
            &self.fill_pipeline
        });
        pass.set_bind_group(1, &self.identity_object.1, &[]);
        for run in fill_runs(&self.fill_ends[usize::from(on_top)], &kept) {
            let (buffer, range) = match run {
                FillRun::Fills(range) => match buffer {
                    Some((buffer, _)) => (buffer, range),
                    None => continue,
                },
                FillRun::Kept(key) => match self.kept_fills.get(&key) {
                    Some((buffer, count)) => (buffer, 0..*count),
                    None => continue,
                },
            };
            if range.is_empty() {
                continue;
            }
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(range, 0..1);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn write_globals(
        &mut self,
        scene: &Scene,
        camera: &Camera,
        theme: &Theme,
        size: (u32, u32),
        scale: f32,
        effects: &EffectsFrame,
    ) -> Option<Draw> {
        let aspect = size.0 as f64 / size.1.max(1) as f64;
        let eye = camera.eye();
        let light = Vec3::new(0.4, -0.6, 0.8).normalize();
        let (count, created_count, hovered_count) = self.id_sets.counts;
        let perspective = matches!(
            camera.projection,
            crate::camera::Projection::Perspective { .. }
        );
        let mut globals = Globals {
            view_proj: camera.view_projection(aspect).to_cols_array_2d(),
            view: camera.view_matrix().as_mat4().to_cols_array_2d(),
            camera_pos: [eye.x as f32, eye.y as f32, eye.z as f32, 1.0],
            light_dir: [light.x, light.y, light.z, 0.0],
            face_color: theme.cad.face.to_array(),
            edge_color: theme.cad.edge.to_array(),
            selected_color: theme.cad.face_selected.to_array(),
            preselected_color: theme.cad.face_preselected.to_array(),
            edge_selected_color: theme.cad.edge_selected.to_array(),
            edge_preselected_color: theme.cad.edge_preselected.to_array(),
            created_color: scene
                .created_color
                .unwrap_or(theme.cad.face_created)
                .to_array(),
            // w: world units per device pixel at the target, for the lines'
            // depth pull.
            viewport: [
                size.0 as f32,
                size.1 as f32,
                scale,
                camera.units_per_pixel(size.1 as f64) as f32,
            ],
            bg_top: if scene.flat_background {
                theme.cad.viewport_bg_bottom.to_array()
            } else {
                theme.cad.viewport_bg_top.to_array()
            },
            bg_bottom: theme.cad.viewport_bg_bottom.to_array(),
            preselected_id: scene.preselected.unwrap_or(0),
            selected_count: count,
            created_count,
            preselected_also: scene.preselected_also.unwrap_or(0),
            modes: [
                match scene.shading {
                    _ if scene.draft.is_some() => 4,
                    Shading::Plain => 0,
                    Shading::Materials => 1,
                    Shading::Matcap => 2,
                    Shading::Zebra => 3,
                },
                // wireframe is its edges, in their own colour (2)
                if scene.wireframe {
                    2
                } else {
                    u32::from(!scene.hide_edges)
                },
                u32::from(perspective),
                u32::from(scene.section.is_some()),
            ],
            section: scene.section.map_or([0.0; 4], |s| {
                let n = glam::DVec3::from(s.normal).normalize_or_zero();
                let d = -n.dot(glam::DVec3::from(s.origin));
                [n.x as f32, n.y as f32, n.z as f32, d as f32]
            }),
            section_color: theme.cad.section_cap.to_array(),
            // the map as the CPU has it: where the GPU fits it, its fit is
            // copied over these before they are read (`fit_shadow_map`)
            light_view_proj: effects
                .shadow
                .map_or(glam::Mat4::IDENTITY, |s| s.frame.view_proj)
                .to_cols_array_2d(),
            shadow_light: effects.shadow.map_or([0.0; 4], |s| {
                let l = s.towards;
                [l.x, l.y, l.z, 0.0]
            }),
            effects: [
                u32::from(effects.shadow.is_some()),
                u32::from(effects.occlusion.is_some()),
                self.quality.shadows.shadow_taps(),
                0,
            ],
            shadow_params: {
                let side = self.quality.shadows.shadow_size() as f32;
                let texel = effects.shadow.map_or(0.0, |s| s.frame.texel as f32);
                // the filter's step: wider at low resolutions' fewer taps,
                // so each spans a shadow's edge alike
                let step = match self.quality.shadows {
                    effects::Quality::Low => 1.5,
                    _ => 1.0,
                };
                [texel, 1.0 / side, step, 0.0]
            },
            // the prepass's size whenever it is drawn (its section pass
            // finds the view's pixel by it), shadows' alone too
            occlusion: {
                let (w, h) = self.occlusion_targets.as_ref().map_or((1, 1), |o| o.size);
                let plane = effects.occlusion.map_or(1.0, |r| r * OCCLUSION_PLANE);
                [w as f32, h as f32, plane, 0.0]
            },
            unproject: effects::unproject(camera, aspect),
            draft: scene.draft.map_or([0.0; 4], |a| {
                let n = glam::DVec3::from(a.pull).normalize_or_zero();
                let sin = a.angle.clamp(0.0, 89.9).to_radians().sin();
                [n.x as f32, n.y as f32, n.z as f32, sin as f32]
            }),
            draft_positive: theme.cad.draft_positive.to_array(),
            draft_requires: theme.cad.draft_requires.to_array(),
            draft_negative: theme.cad.draft_negative.to_array(),
            ground: effects.ground.unwrap_or([0.0; 4]),
            env: [
                f32::from(u8::from(self.env_lights(scene))),
                0.0,
                (environment::LEVELS - 1) as f32,
                0.0,
            ],
            env_turn: self.env.as_ref().map_or([1.0, 0.0, 0.0, 0.0], |e| {
                [e.light.turn.cos(), e.light.turn.sin(), 0.0, 0.0]
            }),
            env_key: self
                .env
                .as_ref()
                .and_then(|e| e.light.key)
                .map_or([0.0; 4], |k| [k.dir.x, k.dir.y, k.dir.z, k.size]),
            env_key_light: self
                .env
                .as_ref()
                .and_then(|e| e.light.key)
                .map_or([0.0; 4], |k| {
                    [k.radiance.x, k.radiance.y, k.radiance.z, 1.0]
                }),
            env_sh: self.env.as_ref().map_or([[0.0; 4]; 9], |e| e.light.sh),
            wire_color: wire_color(theme).to_array(),
            sets: [hovered_count, scene.through.bits(), 0, 0],
        };
        // refining (`refine`): the frame as it is, or shifted a fraction of
        // a pixel, or nothing to draw
        let draw = match (&mut self.refine, &mut self.print) {
            (Some(refine), Some(p)) => {
                p.write(bytemuck::bytes_of(&globals));
                let draw = refine.next(p.finish());
                if let Draw::Sample(k) = draw {
                    let [x, y] = refine::jitter(k);
                    // clip space moved, so every point moves alike on screen
                    let shift = glam::Mat4::from_translation(Vec3::new(
                        2.0 * x / size.0 as f32,
                        -2.0 * y / size.1 as f32,
                        0.0,
                    ));
                    globals.view_proj = (shift
                        * glam::Mat4::from_cols_array_2d(&globals.view_proj))
                    .to_cols_array_2d();
                }
                Some(draw)
            }
            _ => None,
        };
        self.queue
            .write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));
        draw
    }

    /// The shadow map's view this frame: where the GPU
    /// fits it, fitted to the faces the prepass (`prepass`, its key) saw,
    /// in this frame's commands before the map is drawn, unless what the
    /// fit was made from is as it was; and copied, each frame, over the
    /// globals' map (`plan.frame`) before anything reads it. Else
    /// `plan.frame`. What the map's view was made from, as a number.
    fn fit_shadow_map(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        plan: &ShadowPlan,
        camera: &Camera,
        aspect: f64,
        prepass: Option<u64>,
    ) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let fit = (**self.shadow_fit).as_ref();
        let targets = self.occlusion_targets.as_ref();
        let group = targets.and_then(|o| o.fit_group.as_ref());
        let (Some(fit), Some(o), Some(group), Some(prepass)) = (fit, targets, group, prepass)
        else {
            plan.frame
                .view_proj
                .to_cols_array()
                .map(f32::to_bits)
                .hash(&mut h);
            return h.finish();
        };
        let uniform = FitUniform::new(
            &plan.light,
            plan.in_view,
            camera,
            aspect,
            self.quality.shadows.shadow_size(),
            o.size,
        );
        prepass.hash(&mut h);
        bytemuck::bytes_of(&uniform).hash(&mut h);
        let key = h.finish();
        if self.fitted != Some(key) {
            self.queue
                .write_buffer(&fit.params, 0, bytemuck::bytes_of(&uniform));
            fit.encode(encoder, group, o.size);
            self.fitted = Some(key);
            self.effects_drawn.fits += 1;
        }
        fit.copy_into(
            encoder,
            &self.globals_buffer,
            std::mem::offset_of!(Globals, light_view_proj) as u64,
            std::mem::offset_of!(Globals, shadow_params) as u64,
        );
        key
    }

    /// The shadow map from the key (`effects`), unless what it was made
    /// from (`key`: the scene and the map's view) is as it was.
    fn draw_shadow_map(&mut self, encoder: &mut wgpu::CommandEncoder, scene: &Scene, key: u64) {
        let Some(map) = &self.shadow_map else {
            return;
        };
        if self.shadow_made == Some(key) {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("cad-shadow"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &map.view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, &self.globals_bind_group, &[]);
        pass.set_bind_group(2, &self.empty_clear_group, &[]);
        // (a section's cut faces are told in the shader)
        let solid = match scene.section {
            Some(_) => &self.shadow_pipeline,
            None => &self.shadow_solid_pipeline,
        };
        let mut set = None;
        // what is see-through casts no shadow
        for obj in scene.objects.iter().filter(|o| o.visible && !o.see_through) {
            self.draw_runs(
                &mut pass,
                obj,
                [[&self.shadow_pipeline, solid]; 2],
                &mut set,
                true,
            );
        }
        drop(pass);
        self.shadow_made = Some(key);
        self.effects_drawn.shadow_maps += 1;
    }

    /// The prepass (`effects`): the opaque faces' normals and view depths
    /// at its share of the view's pixels, the ground's too (a face), for
    /// AO and the shadow map's fit; unless what it was made from (`key`,
    /// the scene's, and the camera) is as it was. Its own key; `None`
    /// while it is not drawn.
    fn draw_prepass(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        camera: &Camera,
        aspect: f64,
        key: u64,
        ground: bool,
    ) -> Option<u64> {
        let (Some(o), Some(t)) = (&self.occlusion_targets, &self.target) else {
            return None;
        };
        let key = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            key.hash(&mut h);
            camera
                .view_projection(aspect)
                .to_cols_array()
                .map(f32::to_bits)
                .hash(&mut h);
            (o.size, ground).hash(&mut h);
            h.finish()
        };
        if self.prepass_made == Some(key) {
            return Some(key);
        }
        {
            let target = |view| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })
            };
            let mut z = target(&o.z);
            if let Some(z) = &mut z {
                z.ops.load = wgpu::LoadOp::Clear(wgpu::Color {
                    r: effects::NOTHING_Z,
                    g: 0.0,
                    b: 0.0,
                    a: 0.0,
                });
            }
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cad-prepass"),
                color_attachments: &[target(&o.normal), z],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &o.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            pass.set_bind_group(2, &t.prepass_bind_group, &[]);
            let pipelines = match scene.section {
                Some(_) => [&self.prepass_cut_pipeline; 2],
                None => [&self.prepass_pipeline, &self.prepass_solid_pipeline],
            };
            let mut set = None;
            // nor shades what it hides
            for obj in scene.objects.iter().filter(|o| o.visible && !o.see_through) {
                self.draw_runs(&mut pass, obj, [pipelines; 2], &mut set, false);
            }
            // the ground a face too: it shades what stands on it, and
            // what stands on it shades it; and it takes
            // a shadow, so the map spans what of it is seen
            if ground {
                pass.set_pipeline(&self.ground_prepass_pipeline);
                pass.set_bind_group(1, &self.identity_object.1, &[]);
                pass.draw(0..6, 0..1);
            }
        }
        self.prepass_made = Some(key);
        self.effects_drawn.prepasses += 1;
        Some(key)
    }

    /// Ambient occlusion (`effects`) from the prepass (`prepass`, its
    /// key): the occlusion and its blur, unless what it was made from is
    /// as it was.
    fn draw_occlusion(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        camera: &Camera,
        aspect: f64,
        radius: f32,
        prepass: u64,
    ) {
        let samples = self.quality.occlusion.occlusion_samples();
        let key = {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            prepass.hash(&mut h);
            (radius.to_bits(), samples).hash(&mut h);
            h.finish()
        };
        let Some(o) = &self.occlusion_targets else {
            return;
        };
        if self.occlusion_made == Some(key) {
            return;
        }
        let mut kernel = [[0.0; 4]; effects::MAX_SAMPLES];
        for (k, s) in kernel.iter_mut().zip(effects::kernel(samples)) {
            *k = s;
        }
        let uniform = OcclusionUniform {
            unproject: effects::unproject(camera, aspect),
            params: [radius, radius * 0.03, OCCLUSION_STRENGTH, samples as f32],
            size: [
                o.size.0 as f32,
                o.size.1 as f32,
                radius * OCCLUSION_PLANE,
                0.0,
            ],
            kernel,
        };
        self.queue.write_buffer(
            &self.occlusion_passes.uniform,
            0,
            bytemuck::bytes_of(&uniform),
        );
        let p = &self.occlusion_passes;
        effects::full_screen_pass(
            encoder,
            "cad-occlusion",
            &o.raw,
            &p.ssao_pipeline,
            &o.ssao_group,
        );
        effects::full_screen_pass(
            encoder,
            "cad-occlusion-blur",
            &o.blurred,
            &p.blur_pipeline,
            &o.blur_group,
        );
        self.occlusion_made = Some(key);
    }

    /// Draws the scene into `target`, a colour texture view of `width`x`height`
    /// device pixels in the configured format, `scale` device pixels per
    /// logical pixel (line widths are logical). Also refreshes the ID texture.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        scale: f32,
        scene: &Scene,
        camera: &Camera,
        theme: &Theme,
    ) {
        // the frame's depth range round what it shows
        let fitted = camera.with_depth_for(scene.view_bounds());
        let camera = &fitted;
        self.ensure_target(width, height);
        // ensure_target just made it.
        let size = self.target.as_ref().map(|t| t.size).unwrap();
        // refining: frames are drawn into its own, then into its mean
        let frame = self.refine.as_mut().map(|r| r.frame(&self.device, size));
        self.print = self.refine.as_ref().map(|_| {
            let mut p = Print::new();
            scene.id().hash(&mut p);
            self.matcap_key.hash(&mut p);
            self.quality.hash(&mut p);
            scene.selected.hash(&mut p);
            scene.created.hash(&mut p);
            scene.wireframe.hash(&mut p);
            // a reference image moved or made fainter is another frame
            for i in &scene.images {
                i.key.hash(&mut p);
                i.picture.hash(&mut p);
                i.opacity.to_bits().hash(&mut p);
                for c in &i.corners {
                    c.map(f32::to_bits).hash(&mut p);
                }
            }
            p
        });
        self.upload_objects(scene, theme);
        self.upload_images(scene);
        self.upload_overlays(scene, theme);
        self.upload_data(scene);
        self.upload_id_sets(scene);
        let aspect = size.0 as f64 / size.1.max(1) as f64;
        let effects = self.plan_effects(scene, camera, aspect);
        self.ensure_effects(effects.shadow.is_some(), effects.occlusion.is_some());
        let draw = self.write_globals(scene, camera, theme, size, scale.max(0.5), &effects);
        if draw == Some(Draw::Done) {
            // still, every sample in: the screen holds their mean
            return;
        }
        let color = frame.unwrap_or_else(|| target.clone());
        self.mark_seen(camera.view_projection(aspect), size, scale);

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("cad-frame"),
            });

        // A section view: how many solids the cut is inside at each pixel,
        // so a solid's inside fills the cut there alone (AO's prepass too)
        if scene.section.is_some() {
            let t = self.target.as_ref().unwrap();
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cad-solid-count"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.solid_count_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.solid_count_pipeline);
            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            pass.set_bind_group(2, &self.empty_clear_group, &[]);
            for obj in scene.objects.iter().filter(|o| o.visible) {
                self.draw_object(&mut pass, obj);
            }
        }

        // Shadows and AO, before what reads them; each
        // left as it is while what it was made from is (a hover): the
        // prepass, AO from it, the shadow map's fit to it,
        // the map
        if effects.shadow.is_some() || effects.occlusion.is_some() {
            let key = effects::scene_key(scene);
            let ground = effects.ground.is_some();
            let prepass = self.draw_prepass(&mut encoder, scene, camera, aspect, key, ground);
            if let (Some(radius), Some(prepass)) = (effects.occlusion, prepass) {
                self.draw_occlusion(&mut encoder, camera, aspect, radius, prepass);
            }
            if let Some(plan) = &effects.shadow {
                let fitted = self.fit_shadow_map(&mut encoder, plan, camera, aspect, prepass);
                let mut h = std::collections::hash_map::DefaultHasher::new();
                (key, fitted).hash(&mut h);
                self.draw_shadow_map(&mut encoder, scene, h.finish());
            }
        }
        let through = scene.lit_through();
        if !through.is_empty() {
            self.ensure_through_depth();
        }
        let t = self.target.as_ref().unwrap();

        // Clear bodies: where their nearest faces are, so
        // the lines behind them go under them (cleared to nothing when
        // there are none).
        let clear_bodies: Vec<&crate::scene::RenderObject> =
            if scene.shading == Shading::Materials && scene.draft.is_none() && !scene.wireframe {
                scene
                    .objects
                    .iter()
                    .filter(|o| {
                        o.visible
                            && (o.group_looks.iter().flatten().any(|l| l.is_clear())
                                || o.face_looks.iter().any(|(_, l)| l.is_clear()))
                    })
                    .collect()
            } else {
                Vec::new()
            };
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cad-clear-depth"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.clear_depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.clear_depth_pipeline);
            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            pass.set_bind_group(2, &self.empty_clear_group, &[]);
            for obj in &clear_bodies {
                self.draw_object(&mut pass, obj);
            }
        }

        let bg = theme.cad.viewport_bg_bottom;
        let passes = std::iter::once(("cad-color", &color, false))
            .chain(t.ids.as_ref().map(|(_, view)| ("cad-id", view, true)));
        for (pass_label, view, is_id) in passes {
            let clear = if is_id {
                wgpu::Color::TRANSPARENT
            } else {
                wgpu::Color {
                    r: bg.r as f64,
                    g: bg.g as f64,
                    b: bg.b as f64,
                    a: 1.0,
                }
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(pass_label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(0.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            pass.set_bind_group(2, &t.clear_bind_group, &[]);
            if !is_id {
                pass.set_pipeline(&self.background_pipeline);
                pass.set_bind_group(1, &self.identity_object.1, &[]);
                pass.draw(0..3, 0..1);
                // the ground on it
                if effects.ground.is_some() {
                    pass.set_pipeline(&self.ground_pipeline);
                    pass.draw(0..6, 0..1);
                }
            }

            let pipelines = if is_id {
                [[&self.mesh_id_pipeline; 2]; 2]
            } else if scene.wireframe {
                [[&self.mesh_wire_pipeline; 2]; 2]
            } else if scene.section.is_some() {
                [[&self.mesh_cut_pipeline; 2], [&self.wood_cut_pipeline; 2]]
            } else {
                [
                    [&self.mesh_pipeline, &self.mesh_solid_pipeline],
                    [&self.wood_pipeline, &self.wood_solid_pipeline],
                ]
            };
            let mut set = None;
            // what a cut takes away picks nothing
            for obj in scene
                .objects
                .iter()
                .filter(|o| o.visible && !(is_id && o.highlight == Highlight::Removed))
            {
                self.draw_runs(&mut pass, obj, pipelines, &mut set, false);
            }
            if !is_id && !scene.data.is_empty() {
                pass.set_pipeline(&self.data_pipeline);
                pass.set_bind_group(1, &self.identity_object.1, &[]);
                for d in &scene.data {
                    let Some(gpu) = self.data.get(&d.key) else {
                        continue;
                    };
                    pass.set_vertex_buffer(0, gpu.vertex_buffer.slice(..));
                    pass.set_index_buffer(gpu.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..gpu.index_count, 0, 0..1);
                }
            }
            // (a pipeline is set only where something is drawn with it: the
            // first frame would wait for it to be made, `pipelines`)
            if !is_id {
                let previews = scene.objects.iter().filter(|o| {
                    o.visible
                        && (o.see_through
                            || matches!(
                                o.highlight,
                                Highlight::Preview | Highlight::Ghost | Highlight::Aside
                            ))
                });
                for (i, obj) in previews.enumerate() {
                    if i == 0 {
                        pass.set_pipeline(&self.mesh_preview_pipeline);
                    }
                    self.draw_object(&mut pass, obj);
                }
            }

            if !is_id {
                self.draw_fills(&mut pass, scene, false);
                // reference images over the planes they lie on, picking
                // nothing; the groups the meshes bind after
                // them set again
                if !scene.images.is_empty() {
                    self.draw_images(&mut pass, scene);
                    pass.set_bind_group(0, &self.globals_bind_group, &[]);
                    pass.set_bind_group(2, &t.clear_bind_group, &[]);
                }
            }

            // What a cut takes away: see-through where
            // nothing is in front of it, then again through what hides
            // it, fainter; over the fills, so a face lit as picked (the
            // face a hole goes in) does not wash it out.
            if !is_id {
                for pipeline in [&self.mesh_preview_pipeline, &self.mesh_xray_pipeline] {
                    let removed = scene
                        .objects
                        .iter()
                        .filter(|o| o.visible && o.highlight == Highlight::Removed);
                    for (i, obj) in removed.enumerate() {
                        if i == 0 {
                            pass.set_pipeline(pipeline);
                        }
                        self.draw_object(&mut pass, obj);
                    }
                }
            }
            drop(pass);

            // What is picked or pointed at from a list, through what is in
            // front of it (`Scene::through`): the nearest of
            // its faces alone, before the lines, which stay sharp over it
            if let Some(depth) = t
                .through_depth_view
                .as_ref()
                .filter(|_| !is_id && !through.is_empty())
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("cad-through"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: depth,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    ..Default::default()
                });
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                pass.set_bind_group(2, &t.lines_bind_group, &[]);
                pass.set_pipeline(&self.through_depth_pipeline);
                for obj in &through {
                    self.draw_object(&mut pass, obj);
                }
                drop(pass);
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("cad-through"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                        depth_slice: None,
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: depth,
                        depth_ops: None,
                        stencil_ops: None,
                    }),
                    ..Default::default()
                });
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                pass.set_bind_group(2, &t.lines_bind_group, &[]);
                pass.set_pipeline(&self.through_pipeline);
                for obj in &through {
                    self.draw_object(&mut pass, obj);
                }
            }

            // The rest writes no depth and reads the faces' as it stands: a
            // body's edge is hidden where a face is in front of its centre
            // line by more than the meshes can disagree
            // (`hidden_at_centre`), not only where one is in front of each
            // pixel of its width by more than the few pixels' worth it is
            // pulled by, which on a big model seen whole
            // was centimetres: a hull's structure showed through it.
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(if is_id {
                    "cad-id-lines"
                } else {
                    "cad-color-lines"
                }),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                // read only, so it can be read as a texture too
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &t.depth_view,
                    depth_ops: None,
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            pass.set_bind_group(2, &t.lines_bind_group, &[]);

            // the lines behind clear bodies, then the bodies over them and
            // what else is behind (dimmed as it is), then the other lines,
            // sharp: a glass block's own edges, what is in front of it
            if !is_id && !clear_bodies.is_empty() {
                pass.set_pipeline(&self.line_under_pipeline);
                self.draw_lines(&mut pass, scene);
                for pipeline in [
                    &self.mesh_clear_back_pipeline,
                    &self.mesh_clear_front_pipeline,
                ] {
                    pass.set_pipeline(pipeline);
                    for obj in &clear_bodies {
                        self.draw_object(&mut pass, obj);
                    }
                }
            }

            // wireframe's hidden edges, faint, under the rest
            if !is_id && scene.wireframe {
                pass.set_pipeline(&self.line_hidden_pipeline);
                self.draw_lines(&mut pass, scene);
            }
            if self.lines_over(Over::Depth) || scene.objects.iter().any(|o| o.visible) {
                pass.set_pipeline(if is_id {
                    &self.line_id_pipeline
                } else {
                    &self.line_pipeline
                });
                self.draw_lines(&mut pass, scene);
            }
            if !is_id && !through.is_empty() {
                pass.set_pipeline(&self.line_through_pipeline);
                for obj in &through {
                    self.draw_edges(&mut pass, obj);
                }
            }
            if !is_id {
                // what the model hides of the lines it is drawn behind
                if self.lines_over(Over::Behind) {
                    pass.set_pipeline(&self.line_behind_pipeline);
                }
                pass.set_bind_group(1, &self.identity_object.1, &[]);
                for (buffer, count, _) in
                    self.overlay_buffers.iter().filter(|b| b.2 == Over::Behind)
                {
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..4, 0..*count);
                }
                self.draw_fills(&mut pass, scene, true);
                if self.lines_over(Over::Top) {
                    pass.set_pipeline(&self.line_top_pipeline);
                }
                for (buffer, count, _) in self.overlay_buffers.iter().filter(|b| b.2 == Over::Top) {
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..4, 0..*count);
                }
            }
        }
        if let (Some(Draw::Sample(k)), Some(refine)) = (draw, &self.refine) {
            refine.finish(&mut encoder, target, k);
        }
        self.queue.submit([encoder.finish()]);
    }

    /// One object's edges, with the pipeline set.
    fn draw_edges(&self, pass: &mut wgpu::RenderPass<'_>, obj: &crate::scene::RenderObject) {
        let Some(gpu) = self.objects.get(&obj.name) else {
            return;
        };
        for b in gpu.batches.iter().filter(|b| b.seen) {
            if let Some(edges) = &b.mesh.edge_buffer {
                pass.set_bind_group(1, &b.bind_group, &[]);
                pass.set_vertex_buffer(0, edges.slice(..));
                pass.draw(0..4, b.lines.clone());
            }
        }
    }

    /// Whether any overlay's lines are drawn `over`.
    fn lines_over(&self, over: Over) -> bool {
        self.overlay_buffers.iter().any(|b| b.2 == over)
    }

    /// Every body's edges and the overlays not drawn on top, with the
    /// pipeline set.
    fn draw_lines(&self, pass: &mut wgpu::RenderPass<'_>, scene: &Scene) {
        for obj in scene.objects.iter().filter(|o| o.visible) {
            self.draw_edges(pass, obj);
        }
        pass.set_bind_group(1, &self.identity_object.1, &[]);
        for (buffer, count, _) in self.overlay_buffers.iter().filter(|b| b.2 == Over::Depth) {
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..4, 0..*count);
        }
    }

    /// The shadow map as the GPU fitted it to the faces in view on the
    /// last frame that fitted one: what the shadow pass
    /// and the faces' shader read. Waits for the GPU, for tests. `None`
    /// where the GPU does not fit the map, or before it has.
    pub fn shadow_fit(&self) -> Option<effects::GpuFit> {
        self.fitted?;
        (**self.shadow_fit)
            .as_ref()?
            .read(&self.device, &self.queue)
    }

    /// The ID texture of the last frame, while the ID pass is drawn
    /// (`set_draw_ids`).
    pub fn id_texture(&self) -> Option<&wgpu::Texture> {
        self.target
            .as_ref()
            .and_then(|t| t.ids.as_ref())
            .map(|(texture, _)| texture)
    }
}

/// Wireframe's edge colour: of the theme's edge tones and
/// its faces' colour, the one farthest in lightness from the view's ground,
/// so the edges read with no faces behind them.
fn wire_color(theme: &Theme) -> cad_theme::Rgba {
    let cad = &theme.cad;
    let ground = 0.5 * (cad.viewport_bg_top.luminance() + cad.viewport_bg_bottom.luminance());
    [cad.edge_light, cad.edge_dark, cad.face, cad.edge]
        .into_iter()
        .filter(|c| c.a > 0.0)
        .max_by(|a, b| {
            let (a, b) = (
                (a.luminance() - ground).abs(),
                (b.luminance() - ground).abs(),
            );
            a.total_cmp(&b)
        })
        .unwrap_or(cad.edge)
}

/// `id` as a run with these `bases` holds it (`MeshBatch::bases`): its
/// face's, edge's or vertex's index less the run's first. The shader's
/// `rebase` adds them back.
fn local_pick_id(id: u32, bases: &[u32; 4]) -> u32 {
    let decoded = crate::pick::PickId::decode(id);
    let base = match decoded.map(|p| p.kind) {
        Some(crate::pick::PickKind::Face) => bases[0],
        Some(crate::pick::PickKind::Edge) => bases[1],
        Some(crate::pick::PickKind::Vertex) => bases[2],
        _ => 0,
    };
    match decoded {
        Some(p) if base > 0 && p.index > base => crate::pick::PickId {
            index: p.index - base,
            ..p
        }
        .encode(),
        _ => id,
    }
}

/// The segments of `set` in `range` as GPU instances.
fn line_instances(
    set: &LineSet,
    range: std::ops::Range<usize>,
    default_color: Rgba,
) -> Vec<LineInstance> {
    let width = if set.width_px > 0.0 {
        set.width_px
    } else {
        1.0
    };
    set.segments[range.clone()]
        .iter()
        .zip(range)
        .map(|([a, b], i)| LineInstance {
            a: *a,
            b: *b,
            color: set
                .colors
                .get(i)
                .copied()
                .unwrap_or(default_color)
                .to_array(),
            pick_id: set.pick_ids.get(i).copied().unwrap_or(0),
            width,
            background: set.under_model as u32 | (set.tube as u32) << 1,
            pull: set.pulls.get(i).copied().unwrap_or(-1.0),
        })
        .collect()
}

/// Where each fill drawn on top (`on_top`), or each of the others, ends
/// among their vertices, by its place in `fills` (one more than the
/// fills: where the first starts, 0, then each one's end).
fn fill_ends(fills: &[FillSet], on_top: bool) -> Vec<u32> {
    let mut ends = Vec::with_capacity(fills.len() + 1);
    let mut n = 0u32;
    ends.push(0);
    for set in fills {
        if set.on_top == on_top {
            n += set.triangles.len() as u32 * 3;
        }
        ends.push(n);
    }
    ends
}

/// One draw of the fills: a range of the frame's fill buffer, or a kept
/// fill whole.
#[derive(Clone, Debug, PartialEq)]
enum FillRun {
    Fills(std::ops::Range<u32>),
    Kept(u64),
}

/// The draws that put each kept fill (its place, `KeptFill::at`, and its
/// key) among the frame's fills (`fill_ends`) where it goes, in order.
fn fill_runs(ends: &[u32], kept: &[(usize, u64)]) -> Vec<FillRun> {
    let end = |at: usize| {
        ends.get(at.min(ends.len().saturating_sub(1)))
            .copied()
            .unwrap_or(0)
    };
    let mut kept = kept.to_vec();
    kept.sort_by_key(|(at, _)| *at);
    let mut runs = Vec::new();
    let mut from = 0;
    for (at, key) in kept {
        let to = end(at);
        runs.push(FillRun::Fills(from..to));
        runs.push(FillRun::Kept(key));
        from = to;
    }
    runs.push(FillRun::Fills(from..end(usize::MAX)));
    runs
}

/// The fills drawn on top (`on_top`), or the others.
fn fill_vertices(fills: &[FillSet], on_top: bool) -> Vec<FillVertex> {
    fills
        .iter()
        .filter(|set| set.on_top == on_top)
        .flat_map(|set| {
            let color = set.color.to_array();
            set.triangles.iter().flatten().map(move |p| FillVertex {
                position: *p,
                color,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(triangles: usize, on_top: bool) -> FillSet {
        FillSet {
            triangles: vec![[[0.0; 3]; 3]; triangles],
            color: Rgba::default(),
            on_top,
        }
    }

    /// The id sets the shader searches, each sorted,
    /// without repeats, the selected first; and the place of each id in
    /// the texture the shader reads it at.
    #[test]
    fn the_id_sets_are_sorted_selected_first() {
        let selected: Vec<u32> = (0..3000).rev().chain(0..10).collect();
        let (ids, counts) = id_sets(&selected, &[9, 2, 9], &[7, 5]);
        assert_eq!(counts, (3000, 2, 2));
        assert!(ids[..3000].windows(2).all(|w| w[0] < w[1]));
        assert_eq!(&ids[3000..], [2, 9, 5, 7]);
        assert_eq!(id_sets(&[], &[], &[]), (vec![], (0, 0, 0)));
    }

    /// A kept fill is drawn where it stands among the
    /// frame's fills (after the first `at`), so what is drawn over what
    /// is as it was with it one of them; the fills on top count apart.
    #[test]
    fn a_kept_fill_is_drawn_in_its_place_among_the_fills() {
        let fills = [fill(2, false), fill(1, true), fill(3, false)];
        let ends = fill_ends(&fills, false);
        assert_eq!(ends, [0, 6, 6, 15]);
        assert_eq!(fill_ends(&fills, true), [0, 0, 3, 3]);
        // after the first two: the first's six vertices, it, the third's
        assert_eq!(
            fill_runs(&ends, &[(2, 7)]),
            [
                FillRun::Fills(0..6),
                FillRun::Kept(7),
                FillRun::Fills(6..15)
            ]
        );
        // none kept: one draw of them all; one past the end: last
        assert_eq!(fill_runs(&ends, &[]), [FillRun::Fills(0..15)]);
        assert_eq!(
            fill_runs(&ends, &[(9, 1), (0, 2)]),
            [
                FillRun::Fills(0..0),
                FillRun::Kept(2),
                FillRun::Fills(0..15),
                FillRun::Kept(1),
                FillRun::Fills(15..15)
            ]
        );
    }
}
