//! Shadows and ambient occlusion: the view's Shadows and
//! Ambient Occlusion switches, each at the quality Settings has
//! ([`EffectsQuality`]).
//!
//! - Shadows: a shadow map, an orthographic view of the scene from the
//!   studio's key softbox (`looks::KEY`), fixed to the camera as the
//!   studio is: a shadow falls down and away from the eye, behind what
//!   casts it, in every look. The map is as wide as the faces the camera
//!   sees ([`LightView`]), so it narrows as the view zooms
//!   in and a detail keeps a sharp shadow: AO's prepass draws their view
//!   depths, and a compute pass (`shadow_fit.wgsl`, `ShadowFit`) finds
//!   their window in the light's view and fits the map to it in the same
//!   frame, before the map is drawn. The faces' shader reads the map
//!   through a filter of a few taps. Where the device runs no compute
//!   shaders the map takes in what of the scene's box is in view.
//! - Ambient occlusion: screen-space, at half or all of the view's pixels.
//!   The opaque faces are drawn again, their normals and depths only (the
//!   prepass, `scene.wgsl`); then how much of a hemisphere round each
//!   pixel's point is inside the scene, from a few samples turned from
//!   pixel to pixel (`occlusion.wgsl`); then blurred over the four by four
//!   pixels the turning repeats in, never across a step in depth; the
//!   faces' shader reads it from the AO texels nearest its own depth.
//!
//! Neither is made again on a frame where nothing it shows changed (a
//! hover, a pick, a line drawn): [`scene_key`] says what that is.

use crate::camera::{Camera, Projection};
use crate::scene::Scene;
use cad_words::render::effects as words;
use glam::{DMat4, DVec2, DVec3, Mat4};
use std::hash::{Hash, Hasher};

/// How finely shadows or AO are worked out, against how long they take.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Quality {
    Low,
    #[default]
    Medium,
    High,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Low, Quality::Medium, Quality::High];

    pub fn id(self) -> &'static str {
        match self {
            Quality::Low => "low",
            Quality::Medium => "medium",
            Quality::High => "high",
        }
    }

    pub fn parse(s: &str) -> Option<Quality> {
        Quality::ALL.into_iter().find(|q| q.id() == s)
    }

    pub fn label(self) -> cad_words::Msg {
        match self {
            Quality::Low => words::LOW,
            Quality::Medium => words::MEDIUM,
            Quality::High => words::HIGH,
        }
    }

    /// The shadow map's side, texels.
    pub fn shadow_size(self) -> u32 {
        match self {
            Quality::Low => 1024,
            Quality::Medium => 2048,
            Quality::High => 4096,
        }
    }

    /// The shadow filter's taps a side, each comparing and blending two
    /// by two texels.
    pub fn shadow_taps(self) -> u32 {
        match self {
            Quality::Low => 2,
            Quality::Medium => 3,
            Quality::High => 4,
        }
    }

    /// AO works at one pixel in this many each way.
    pub fn occlusion_divisor(self) -> u32 {
        match self {
            Quality::Low | Quality::Medium => 2,
            Quality::High => 1,
        }
    }

    /// AO's samples a pixel.
    pub fn occlusion_samples(self) -> u32 {
        match self {
            Quality::Low => 12,
            Quality::Medium | Quality::High => 16,
        }
    }
}

/// Shadows' and AO's qualities (Settings › Appearance).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct EffectsQuality {
    pub shadows: Quality,
    pub occlusion: Quality,
}

/// The most samples AO takes a pixel (`occlusion.wgsl`'s kernel).
pub const MAX_SAMPLES: usize = 32;

/// How the shadow map sees the scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightFrame {
    /// World to the map's clip space (orthographic).
    pub view_proj: Mat4,
    /// The world size of one texel, the larger way: how far a face is
    /// pushed off itself before it is looked up, so it does not shadow
    /// itself.
    pub texel: f64,
}

/// The shadow map's view of `bounds` (the scene's, world) lit from
/// `light` (unit, towards the light), `size` texels a side, for `camera`
/// at `aspect`: looking along the light, as wide as the points of the
/// scene the camera sees (`seen`, world: a shadow falls on a point in
/// view only along the light, so nothing wider is needed), as deep as all
/// of `bounds` (what casts it may be out of view). With no points seen,
/// as wide as what of `bounds` is in view. Its edges step in eighths of
/// an octave and its middle in texels, so panning moves it by whole
/// texels and a shadow does not crawl. `None` when there is nothing to
/// light, or a perspective view holds none of `bounds`' depths.
///
/// The renderer takes the seen points' window on the GPU (`ShadowFit`)
/// and fits the map there as [`LightView::frame`] does.
pub fn light_frame(
    bounds: [DVec3; 2],
    camera: &Camera,
    aspect: f64,
    light: DVec3,
    size: u32,
    seen: Option<&[DVec3]>,
) -> Option<LightFrame> {
    let view = LightView::new(bounds, light)?;
    let in_view = view.in_view(camera, aspect)?;
    let window = seen
        .and_then(|points| view.window_of(points.iter().copied()))
        .unwrap_or(in_view);
    Some(view.frame(window, size))
}

/// The light's view of the box it lights: looking along the light at the
/// box's middle, from twice its radius away. The shadow map is a window
/// of it ([`LightView::frame`]), as deep as all of the box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightView {
    /// World to the light's view; right-handed, so in front of the light
    /// is -z.
    pub view: DMat4,
    /// The box lit (world).
    pub bounds: [DVec3; 2],
    /// The box's least and most in the light's view.
    pub lo: DVec3,
    pub hi: DVec3,
    /// The box's radius.
    pub radius: f64,
}

/// A window of the light's view: its least and most x and y.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub lo: DVec2,
    pub hi: DVec2,
}

/// A box's corners.
fn corners([lo, hi]: [DVec3; 2]) -> impl Iterator<Item = DVec3> {
    (0..8).map(move |k| {
        DVec3::new(
            if k & 1 == 0 { lo.x } else { hi.x },
            if k & 2 == 0 { lo.y } else { hi.y },
            if k & 4 == 0 { lo.z } else { hi.z },
        )
    })
}

/// The least and most of `points`, each way; inside out for none.
fn extent(points: impl Iterator<Item = DVec3>) -> (DVec3, DVec3) {
    points.fold(
        (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN)),
        |(a, b), p| (a.min(p), b.max(p)),
    )
}

impl LightView {
    /// The view of `bounds` (world) lit from `light` (towards it); `None`
    /// when there is nothing to light.
    pub fn new(bounds: [DVec3; 2], light: DVec3) -> Option<LightView> {
        let [lo, hi] = bounds;
        let centre = (lo + hi) * 0.5;
        let radius = (hi - lo).length() * 0.5;
        if !(radius > 0.0 && radius.is_finite()) || light.length_squared() < 1e-12 {
            return None;
        }
        let light = light.normalize();
        let up = if light.z.abs() < 0.99 {
            DVec3::Z
        } else {
            DVec3::Y
        };
        let view = DMat4::look_at_rh(centre + light * (2.0 * radius), centre, up);
        let (lo, hi) = extent(corners(bounds).map(|p| view.transform_point3(p)));
        Some(LightView {
            view,
            bounds,
            lo,
            hi,
            radius,
        })
    }

    /// The window that holds `points` (world): the faces the camera sees,
    /// which is all a map must hold. `None` for no points.
    pub fn window_of(&self, points: impl IntoIterator<Item = DVec3>) -> Option<Window> {
        let (lo, hi) = extent(points.into_iter().map(|p| self.view.transform_point3(p)));
        (lo.x <= hi.x).then_some(Window {
            lo: lo.truncate(),
            hi: hi.truncate(),
        })
    }

    /// The window of what of the box the view of `camera` at `aspect`
    /// takes in, faces seen or not: the view between the box's nearest
    /// and farthest depths. Zoomed in, that reaches through the whole box
    /// and is little narrower than it, so it is only the map's fallback,
    /// where nothing seen is known. `None` when a
    /// perspective view holds none of the box's depths.
    pub fn in_view(&self, camera: &Camera, aspect: f64) -> Option<Window> {
        let view = camera.view_matrix();
        let (v_lo, v_hi) = extent(corners(self.bounds).map(|p| view.transform_point3(p)));
        let (far, near) = (-v_lo.z, -v_hi.z);
        let half_h = camera.ortho_half_height();
        let frustum: Vec<DVec3> = match camera.projection {
            Projection::Orthographic => [near, far]
                .into_iter()
                .flat_map(|d| {
                    [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
                        .map(|(x, y)| DVec3::new(x * half_h * aspect, y * half_h, -d))
                })
                .collect(),
            Projection::Perspective { fov_deg } => {
                let near = near.max(camera.near);
                if far <= near {
                    return None;
                }
                let t = (fov_deg.to_radians() * 0.5).tan();
                [near, far]
                    .into_iter()
                    .flat_map(|d| {
                        [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
                            .map(|(x, y)| DVec3::new(x * t * aspect * d, y * t * d, -d))
                    })
                    .collect()
            }
        };
        let to_light = self.view * view.inverse();
        let (lo, hi) = extent(frustum.iter().map(|p| to_light.transform_point3(*p)));
        Some(Window {
            lo: lo.truncate(),
            hi: hi.truncate(),
        })
    }

    /// The least a window spans: a ten-thousandth of the box.
    pub fn least(&self) -> f64 {
        self.radius * 1e-4
    }

    /// The map's near and far in the light's view: all of the box, with a
    /// little to spare, in view or not (what casts a shadow may not be).
    pub fn depths(&self) -> (f64, f64) {
        let pad = self.radius * 0.01;
        (-self.hi.z - pad, -self.lo.z + pad)
    }

    /// The shadow map over `window`, `size` texels a side: cut to the box
    /// (all of the box where that leaves nothing), its sides stepped in
    /// eighths of an octave with two texels to spare and its middle in
    /// whole texels, so a pan moves it by whole texels and a shadow does
    /// not crawl. `shadow_fit.wgsl`'s `place` is the same on the GPU.
    pub fn frame(&self, window: Window, size: u32) -> LightFrame {
        let (b_lo, b_hi) = (self.lo.truncate(), self.hi.truncate());
        let (mut lo, mut hi) = (window.lo.max(b_lo), window.hi.min(b_hi));
        if !(lo.x <= hi.x && lo.y <= hi.y) {
            // none of it in the box: all of the box, so the map still is
            (lo, hi) = (b_lo, b_hi);
        }
        let size = f64::from(size.max(2));
        let least = self.least();
        let step = |e: f64| {
            let e = e.max(least) * (1.0 + 4.0 / size);
            2f64.powf((e.log2() * 8.0).ceil() / 8.0)
        };
        let (ex, ey) = (step(hi.x - lo.x), step(hi.y - lo.y));
        let (tx, ty) = (ex / size, ey / size);
        let cx = ((lo.x + hi.x) * 0.5 / tx).round() * tx;
        let cy = ((lo.y + hi.y) * 0.5 / ty).round() * ty;
        let (near, far) = self.depths();
        let proj = DMat4::orthographic_rh(
            cx - ex * 0.5,
            cx + ex * 0.5,
            cy - ey * 0.5,
            cy + ey * 0.5,
            near,
            far,
        );
        LightFrame {
            view_proj: (proj * self.view).as_mat4(),
            texel: tx.max(ty),
        }
    }
}

/// How far AO looks for what hides a point, world units: a twelfth of
/// the scene's size, whatever the zoom. Its reach was also at most an
/// eighth of the view's height, to shade a detail zoomed in to at the
/// detail's scale, and so the part's look changed as the view zoomed: past
/// some zoom its grooves and creases turned dark at once, as if the part
/// were more reflective. The look is the
/// part's, not the zoom's.
pub fn occlusion_radius(bounds: [DVec3; 2]) -> f64 {
    let size = (bounds[1] - bounds[0]).length();
    (size / 12.0).max(1e-6)
}

/// How far below the part the ground is, of the scene's radius: clear of
/// its lowest face, so the face is not lost in it.
pub const GROUND_GAP: f64 = 0.002;

/// How far round the part the ground reaches, of the scene's radius:
/// where a low key's shadow still falls, faded out to its edge.
pub const GROUND_SPREAD: f64 = 2.0;

/// The ground: a floor under `bounds` along world up
/// (Z), catching the part's shadows and occlusion: its centre (x, y), its
/// height and half its width, world. `None` from below it, where it would
/// hide the part, and edge-on.
pub fn ground(bounds: [DVec3; 2], camera: &Camera) -> Option<[f32; 4]> {
    let [lo, hi] = bounds;
    let radius = (hi - lo).length() * 0.5;
    if !(radius > 0.0 && radius.is_finite()) {
        return None;
    }
    let z = lo.z - radius * GROUND_GAP;
    let above = match camera.projection {
        Projection::Orthographic => camera.direction().z > 0.02,
        Projection::Perspective { .. } => camera.eye().z > z + radius * 0.02,
    };
    let c = (lo + hi) * 0.5;
    above.then_some([
        c.x as f32,
        c.y as f32,
        z as f32,
        (radius * GROUND_SPREAD) as f32,
    ])
}

/// What turns a point on the screen and its view depth into its point in
/// view space, for `camera` at `aspect`: `x, y` the half width and height
/// of the view (orthographic), `z, w` those per unit of depth
/// (perspective), so the point is `ndc × (xy + depth × zw)`.
pub fn unproject(camera: &Camera, aspect: f64) -> [f32; 4] {
    match camera.projection {
        Projection::Orthographic => {
            let h = camera.ortho_half_height();
            [(h * aspect) as f32, h as f32, 0.0, 0.0]
        }
        Projection::Perspective { fov_deg } => {
            let t = (fov_deg.to_radians() * 0.5).tan();
            [0.0, 0.0, (t * aspect) as f32, t as f32]
        }
    }
}

/// AO's samples: `n` points in the hemisphere round +z (the normal), as
/// (x, y, z, 0): spread round evenly (a Hammersley set, denser towards
/// the normal as light falls), never flat along the face, and gathering
/// towards the middle, as a near neighbour hides more of the sky than a
/// far one.
pub fn kernel(n: u32) -> Vec<[f32; 4]> {
    let n = n.clamp(1, MAX_SAMPLES as u32);
    (0..n)
        .map(|i| {
            let u = (i as f32 + 0.5) / n as f32;
            let phi = std::f32::consts::TAU * radical_inverse(i, 2);
            let z = (1.0 - u).sqrt().max(0.15);
            let s = (1.0 - z * z).max(0.0).sqrt();
            let w = radical_inverse(i, 3);
            let scale = 0.15 + 0.85 * w * w;
            [s * phi.cos() * scale, s * phi.sin() * scale, z * scale, 0.0]
        })
        .collect()
}

/// `i`'s digits in `base` mirrored about the point: 0.5, 0.25, 0.75…
fn radical_inverse(mut i: u32, base: u32) -> f32 {
    let mut out = 0.0f32;
    let mut f = 1.0 / base as f32;
    i += 1;
    while i > 0 {
        out += (i % base) as f32 * f;
        i /= base;
        f /= base as f32;
    }
    out
}

/// What the shadow map and AO are made from in `scene`, as a number: the
/// same while no object is shown, hidden, moved, meshed again or turned
/// clear, the look and the section as they were (a hover or a pick
/// changes none of it).
pub fn scene_key(scene: &Scene) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    // another tab's scene of the same names and versions (a PDM
    // version beside its working copy) is not this one
    scene.id().hash(&mut h);
    std::mem::discriminant(&scene.shading).hash(&mut h);
    scene.ground.hash(&mut h);
    scene
        .section
        .map(|s| (s.origin.map(f64::to_bits), s.normal.map(f64::to_bits)))
        .hash(&mut h);
    for o in &scene.objects {
        o.name.hash(&mut h);
        o.visible.hash(&mut h);
        o.see_through.hash(&mut h);
        o.mesh_version.hash(&mut h);
        std::mem::discriminant(&o.highlight).hash(&mut h);
        for v in o.transform.iter().flatten() {
            v.to_bits().hash(&mut h);
        }
        for l in &o.group_looks {
            l.is_some_and(|l| l.is_clear()).hash(&mut h);
        }
        o.group_solid.hash(&mut h);
        o.uncut.hash(&mut h);
    }
    h.finish()
}

/// AO's uniform (`occlusion.wgsl`'s `Occlusion`).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct OcclusionUniform {
    /// `unproject`'s.
    pub unproject: [f32; 4],
    /// x: radius (view units); y: how far in front a point must be to
    /// hide a sample; z: strength; w: samples.
    pub params: [f32; 4],
    /// x, y: the AO textures' size; z: how far off a neighbour's plane the
    /// blur still takes it (view units).
    pub size: [f32; 4],
    pub kernel: [[f32; 4]; MAX_SAMPLES],
}

pub(crate) const NORMAL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
pub(crate) const Z_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
pub(crate) const AO_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
/// What a view depth texel holds where nothing is: farther than anything,
/// so it hides no sample.
pub(crate) const NOTHING_Z: f64 = -1.0e30;

/// The shadow map, at its quality's size, while shadows show.
pub(crate) struct ShadowMap {
    pub size: u32,
    pub view: wgpu::TextureView,
}

impl ShadowMap {
    pub fn new(device: &wgpu::Device, size: u32) -> ShadowMap {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cad-shadow-map"),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::renderer::DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        ShadowMap {
            size,
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
        }
    }
}

/// An invocation of the fit's `reduce` takes this many texels each way,
/// a workgroup this many invocations (`shadow_fit.wgsl`'s `BLOCK` and
/// `GROUP`).
const FIT_BLOCK: u32 = 4;
const FIT_GROUP: u32 = 16;

/// The prepass's share of the view's pixels each way where it is drawn
/// for shadows alone (AO's own where AO shows): enough to fit the map to,
/// as each texel's square reaches its neighbours'.
pub(crate) const FIT_DIVISOR: u32 = 2;

/// What the GPU fits the shadow map from (`shadow_fit.wgsl`'s `Fit`).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct FitUniform {
    to_light: [[f32; 4]; 4],
    light_view: [[f32; 4]; 4],
    unproject: [f32; 4],
    size: [f32; 4],
    bounds: [f32; 4],
    fallback: [f32; 4],
    depth: [f32; 4],
}

impl FitUniform {
    /// `light`'s map, `size` texels a side, fitted to what the view of
    /// `camera` at `aspect` shows, from the prepass's view depths
    /// (`prepass` texels), or to `fallback` where it shows nothing.
    pub fn new(
        light: &LightView,
        fallback: Window,
        camera: &Camera,
        aspect: f64,
        size: u32,
        prepass: (u32, u32),
    ) -> FitUniform {
        let (near, far) = light.depths();
        let window = |w: Window| [w.lo.x, w.lo.y, w.hi.x, w.hi.y].map(|v| v as f32);
        FitUniform {
            to_light: (light.view * camera.view_matrix().inverse())
                .as_mat4()
                .to_cols_array_2d(),
            light_view: light.view.as_mat4().to_cols_array_2d(),
            unproject: unproject(camera, aspect),
            size: [
                prepass.0 as f32,
                prepass.1 as f32,
                size.max(2) as f32,
                light.least() as f32,
            ],
            bounds: window(Window {
                lo: light.lo.truncate(),
                hi: light.hi.truncate(),
            }),
            fallback: window(fallback),
            depth: [near as f32, far as f32, 0.0, 0.0],
        }
    }
}

/// The shadow map as the GPU fitted it (`shadow_fit.wgsl`'s `Made`),
/// read back (`Renderer::shadow_fit`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuFit {
    /// World to the map's clip space, and a texel, world units: what the
    /// shadow pass and the faces' shader read.
    pub view_proj: Mat4,
    pub texel: f32,
    /// Fitted to the faces seen, not to the fallback.
    pub seen: bool,
    /// The window of the light's view it was fitted to, before it was cut
    /// to the box: the faces seen, or the fallback.
    pub window: Window,
}

/// How many times the renderer has drawn the prepass (AO's and the fit's),
/// fitted the shadow map and drawn the map (`Renderer::effects_drawn`): a
/// frame that leaves them as they were (a hover, a refining frame) adds
/// to none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EffectsDrawn {
    pub prepasses: u64,
    pub fits: u64,
    pub shadow_maps: u64,
}

/// `shadow_fit.wgsl`'s `Made`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Made {
    view_proj: [[f32; 4]; 4],
    texel: [f32; 4],
    window: [f32; 4],
}

/// Fitting the shadow map to the faces the view shows, on the GPU
/// (`shadow_fit.wgsl`), in the frame that draws the map.
pub(crate) struct ShadowFit {
    reduce: wgpu::ComputePipeline,
    place: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    /// `FitUniform`.
    pub params: wgpu::Buffer,
    /// The four atomics `reduce` keeps the window in.
    seen: wgpu::Buffer,
    /// `Made`.
    made: wgpu::Buffer,
}

impl ShadowFit {
    /// `None` on a device that runs no compute shaders, or none this big
    /// (a GL one): the map then takes in what of the box is in view
    /// (`LightView::in_view`).
    pub fn new(device: &wgpu::Device) -> Option<ShadowFit> {
        let limits = device.limits();
        if limits.max_compute_invocations_per_workgroup < FIT_GROUP * FIT_GROUP
            || limits.max_compute_workgroup_size_x < FIT_GROUP
            || limits.max_compute_workgroup_size_y < FIT_GROUP
            || limits.max_compute_workgroup_storage_size < 16 * FIT_GROUP * FIT_GROUP
            || limits.max_compute_workgroups_per_dimension == 0
            || limits.max_storage_buffers_per_shader_stage < 2
        {
            return None;
        }
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cad-shadow-fit"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "shaders/shadow_fit.wgsl"
            ))),
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let buffer = |ty| wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let storage = wgpu::BufferBindingType::Storage { read_only: false };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cad-shadow-fit"),
            entries: &[
                entry(0, buffer(wgpu::BufferBindingType::Uniform)),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(2, buffer(storage)),
                entry(3, buffer(storage)),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cad-shadow-fit"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |label: &str, entry_point: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some(entry_point),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let buffer = |label: &str, size: usize, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage,
                mapped_at_creation: false,
            })
        };
        use wgpu::BufferUsages as U;
        Some(ShadowFit {
            reduce: pipeline("cad-shadow-fit-reduce", "reduce"),
            place: pipeline("cad-shadow-fit-place", "place"),
            layout,
            params: buffer(
                "cad-shadow-fit",
                std::mem::size_of::<FitUniform>(),
                U::UNIFORM | U::COPY_DST,
            ),
            seen: buffer("cad-shadow-fit-seen", 16, U::STORAGE | U::COPY_DST),
            made: buffer(
                "cad-shadow-fit-made",
                std::mem::size_of::<Made>(),
                U::STORAGE | U::COPY_SRC,
            ),
        })
    }

    /// The bind group that fits the map to the view depths `z` (the
    /// prepass's).
    pub fn group(&self, device: &wgpu::Device, z: &wgpu::TextureView) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cad-shadow-fit"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(z),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.seen.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.made.as_entire_binding(),
                },
            ],
        })
    }

    /// Fits the map to the view depths `group` binds (`size` texels), with
    /// `params` written for this frame: the window of what they show, and
    /// the map over it, into `made`.
    pub fn encode(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        group: &wgpu::BindGroup,
        size: (u32, u32),
    ) {
        encoder.clear_buffer(&self.seen, 0, None);
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("cad-shadow-fit"),
            timestamp_writes: None,
        });
        pass.set_bind_group(0, group, &[]);
        pass.set_pipeline(&self.reduce);
        let span = FIT_GROUP * FIT_BLOCK;
        pass.dispatch_workgroups(size.0.div_ceil(span), size.1.div_ceil(span), 1);
        pass.set_pipeline(&self.place);
        pass.dispatch_workgroups(1, 1, 1);
    }

    /// The map's view and texel as fitted into `globals` at `view_proj`
    /// and `texel`, where the shadow pass and the faces' shader read
    /// them: on every frame that reads the map, as the frame's own
    /// globals, written before, hold the fallback.
    pub fn copy_into(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        globals: &wgpu::Buffer,
        view_proj: u64,
        texel: u64,
    ) {
        let at = |offset: usize| offset as u64;
        encoder.copy_buffer_to_buffer(
            &self.made,
            at(std::mem::offset_of!(Made, view_proj)),
            globals,
            view_proj,
            64,
        );
        encoder.copy_buffer_to_buffer(
            &self.made,
            at(std::mem::offset_of!(Made, texel)),
            globals,
            texel,
            4,
        );
    }

    /// What `made` holds, read back: waits for the GPU (tests).
    pub fn read(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Option<GpuFit> {
        let size = std::mem::size_of::<Made>() as u64;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cad-shadow-fit-read"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&self.made, 0, &buffer, 0, size);
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.map_async(wgpu::MapMode::Read, .., move |r| {
            let _ = tx.send(r.is_ok());
        });
        device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        if !rx.recv().unwrap_or(false) {
            return None;
        }
        let made: Made = bytemuck::pod_read_unaligned(&buffer.get_mapped_range(..));
        let [x0, y0, x1, y1] = made.window.map(f64::from);
        Some(GpuFit {
            view_proj: Mat4::from_cols_array_2d(&made.view_proj),
            texel: made.texel[0],
            seen: made.texel[1] > 0.5,
            window: Window {
                lo: DVec2::new(x0, y0),
                hi: DVec2::new(x1, y1),
            },
        })
    }
}

/// The prepass's textures and AO's, at a share of the view's pixels,
/// while AO or shadows show: the prepass's depth, normals and view depths
/// (which the shadow map is fitted to), the occlusion as
/// worked out and as blurred.
pub(crate) struct OcclusionTargets {
    /// The view's size they are for, and the divisor of it (AO's while it
    /// shows, else `FIT_DIVISOR`).
    pub view_size: (u32, u32),
    pub divisor: u32,
    pub size: (u32, u32),
    pub depth: wgpu::TextureView,
    pub normal: wgpu::TextureView,
    pub z: wgpu::TextureView,
    pub raw: wgpu::TextureView,
    pub blurred: wgpu::TextureView,
    pub ssao_group: wgpu::BindGroup,
    pub blur_group: wgpu::BindGroup,
    /// What fits the shadow map to the view depths (`ShadowFit::group`),
    /// where the GPU fits it.
    pub fit_group: Option<wgpu::BindGroup>,
}

/// AO's own passes: the occlusion and its blur, full-screen triangles
/// over AO's textures.
pub(crate) struct OcclusionPasses {
    pub ssao_pipeline: wgpu::RenderPipeline,
    pub blur_pipeline: wgpu::RenderPipeline,
    ssao_layout: wgpu::BindGroupLayout,
    blur_layout: wgpu::BindGroupLayout,
    pub uniform: wgpu::Buffer,
}

impl OcclusionPasses {
    pub fn new(device: &wgpu::Device) -> OcclusionPasses {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cad-occlusion"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "shaders/occlusion.wgsl"
            ))),
        });
        let uniform_entry = wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        // occlusion: the normals and view depths; blur: the occlusion
        // worked out and the view depths, and the normals for each
        // neighbour's plane
        let ssao_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cad-occlusion"),
            entries: &[uniform_entry, texture_entry(1), texture_entry(2)],
        });
        let blur_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cad-occlusion-blur"),
            entries: &[
                uniform_entry,
                texture_entry(1),
                texture_entry(2),
                texture_entry(3),
            ],
        });
        let pipeline = |label: &str, layout: &wgpu::BindGroupLayout, fs: &str| {
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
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
                        format: AO_FORMAT,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let ssao_pipeline = pipeline("cad-occlusion", &ssao_layout, "fs_occlusion");
        let blur_pipeline = pipeline("cad-occlusion-blur", &blur_layout, "fs_blur");
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cad-occlusion"),
            size: std::mem::size_of::<OcclusionUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        OcclusionPasses {
            ssao_pipeline,
            blur_pipeline,
            ssao_layout,
            blur_layout,
            uniform,
        }
    }

    /// The prepass's and AO's textures for a view of `view_size` pixels,
    /// at one in `divisor` of them each way; with `fit`'s group over their
    /// view depths.
    pub fn targets(
        &self,
        device: &wgpu::Device,
        view_size: (u32, u32),
        divisor: u32,
        fit: Option<&ShadowFit>,
    ) -> OcclusionTargets {
        let size = (
            view_size.0.div_ceil(divisor).max(1),
            view_size.1.div_ceil(divisor).max(1),
        );
        let texture = |label: &str, format: wgpu::TextureFormat| {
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
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let depth = texture("cad-occlusion-depth", crate::renderer::DEPTH_FORMAT);
        let normal = texture("cad-occlusion-normal", NORMAL_FORMAT);
        let z = texture("cad-occlusion-z", Z_FORMAT);
        let raw = texture("cad-occlusion-raw", AO_FORMAT);
        let blurred = texture("cad-occlusion", AO_FORMAT);
        let group = |label: &str, layout: &wgpu::BindGroupLayout, views: &[&wgpu::TextureView]| {
            let mut entries = vec![wgpu::BindGroupEntry {
                binding: 0,
                resource: self.uniform.as_entire_binding(),
            }];
            for (i, v) in views.iter().enumerate() {
                entries.push(wgpu::BindGroupEntry {
                    binding: i as u32 + 1,
                    resource: wgpu::BindingResource::TextureView(v),
                });
            }
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout,
                entries: &entries,
            })
        };
        let ssao_group = group("cad-occlusion", &self.ssao_layout, &[&normal, &z]);
        let blur_group = group(
            "cad-occlusion-blur",
            &self.blur_layout,
            &[&raw, &z, &normal],
        );
        let fit_group = fit.map(|f| f.group(device, &z));
        OcclusionTargets {
            view_size,
            divisor,
            size,
            depth,
            normal,
            z,
            raw,
            blurred,
            ssao_group,
            blur_group,
            fit_group,
        }
    }
}

/// Draws a full-screen triangle into `view` with `pipeline` and `group`.
pub(crate) fn full_screen_pass(
    encoder: &mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    group: &wgpu::BindGroup,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                store: wgpu::StoreOp::Store,
            },
            depth_slice: None,
        })],
        depth_stencil_attachment: None,
        ..Default::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.draw(0..3, 0..1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::StandardView;

    fn bounds() -> [DVec3; 2] {
        [DVec3::new(-50.0, -20.0, 0.0), DVec3::new(50.0, 20.0, 30.0)]
    }

    fn clip(m: Mat4, p: DVec3) -> glam::Vec3 {
        m.project_point3(p.as_vec3())
    }

    fn inside(c: glam::Vec3) -> bool {
        c.x.abs() <= 1.0 + 1e-4 && c.y.abs() <= 1.0 + 1e-4 && (-1e-4..=1.0 + 1e-4).contains(&c.z)
    }

    /// Points of the scene, a grid through its box.
    fn grid() -> Vec<DVec3> {
        let [lo, hi] = bounds();
        let mut out = Vec::new();
        for i in 0..=8 {
            for j in 0..=8 {
                for k in 0..=8 {
                    let t = DVec3::new(i as f64, j as f64, k as f64) / 8.0;
                    out.push(lo + (hi - lo) * t);
                }
            }
        }
        out
    }

    /// What `camera` sees of the box at `aspect`: where rays through its
    /// view, a grid of them out to its edges, first meet it (what the
    /// prepass draws).
    fn seen(camera: &Camera, aspect: f64) -> Vec<DVec3> {
        let [lo, hi] = bounds();
        let (w, h) = (900.0 * aspect, 900.0);
        let n = 200;
        let mut out = Vec::new();
        for i in 0..=n {
            for j in 0..=n {
                let (px, py) = (w * i as f64 / n as f64, h * j as f64 / n as f64);
                let (o, d) = camera.ray(px, py, w, h);
                // inside each pair of the box's faces from `near` to `far`
                let (mut near, mut far) = (0.0f64, f64::MAX);
                for k in 0..3 {
                    if d[k].abs() < 1e-12 {
                        if o[k] < lo[k] || o[k] > hi[k] {
                            far = -1.0;
                        }
                        continue;
                    }
                    let (a, b) = ((lo[k] - o[k]) / d[k], (hi[k] - o[k]) / d[k]);
                    near = near.max(a.min(b));
                    far = far.min(a.max(b));
                }
                if near <= far {
                    out.push(o + d * near);
                }
            }
        }
        out
    }

    /// Two tabs' scenes alike in everything but being two are not one
    /// for the shadow map and AO.
    #[test]
    fn another_scene_is_another_key() {
        let a = Scene::new();
        assert_eq!(scene_key(&a), scene_key(&a));
        assert_ne!(scene_key(&a), scene_key(&Scene::new()));
    }

    /// The ground is under the part, centred on it,
    /// seen from above only.
    #[test]
    fn the_ground_is_under_the_part_and_seen_from_above() {
        let mut c = Camera::default();
        c.set_view(StandardView::Isometric);
        c.fit(bounds()[0], bounds()[1]);
        let [x, y, z, half] = ground(bounds(), &c).expect("from above");
        assert_eq!((x, y), (0.0, 0.0));
        assert!(z < 0.0 && z > -0.5, "just below the bottom: {z}");
        assert!(half > 40.0);
        c.set_view(StandardView::Bottom);
        assert_eq!(ground(bounds(), &c), None, "from below");
        c.set_view(StandardView::Front);
        assert_eq!(ground(bounds(), &c), None, "edge-on");
        c.set_view(StandardView::Isometric);
        c.projection = Projection::Perspective { fov_deg: 40.0 };
        assert!(ground(bounds(), &c).is_some());
    }

    /// Every point of the scene the camera
    /// sees is in the shadow map, in both projections, zoomed out and in;
    /// every point of the scene is within its depth, in view or not (what
    /// casts the shadow); and zoomed in to a fifth, the map narrows to
    /// what is seen, its texels a good deal finer. Seeing nothing, the
    /// map holds every point of the scene in view.
    #[test]
    fn the_shadow_map_holds_what_is_in_view() {
        let light = DVec3::new(-0.3, 0.5, 0.8);
        for projection in [
            Projection::Orthographic,
            Projection::Perspective { fov_deg: 40.0 },
        ] {
            let mut fitted = Camera {
                projection,
                ..Default::default()
            };
            fitted.set_view(StandardView::Isometric);
            let [lo, hi] = bounds();
            fitted.fit(lo, hi);
            let aspect = 16.0 / 9.0;
            let frame_of = |camera: &Camera| {
                let seen = seen(camera, aspect);
                assert!(!seen.is_empty());
                let frame =
                    light_frame(bounds(), camera, aspect, light, 2048, Some(&seen)).unwrap();
                (frame, seen)
            };
            for zoom in [1.0, 0.2] {
                let mut camera = fitted;
                camera.distance *= zoom;
                let (frame, seen) = frame_of(&camera);
                for p in &seen {
                    assert!(
                        inside(clip(frame.view_proj, *p)),
                        "{projection:?} x{zoom}: {p} seen, not in the map"
                    );
                }
                let fallback = light_frame(bounds(), &camera, aspect, light, 2048, None).unwrap();
                let view = camera.view_projection(aspect);
                for p in grid() {
                    for f in [frame, fallback] {
                        let c = clip(f.view_proj, p);
                        assert!((-1e-4..=1.0 + 1e-4).contains(&c.z), "{p} at depth {}", c.z);
                    }
                    if inside(clip(view, p)) {
                        assert!(
                            inside(clip(fallback.view_proj, p)),
                            "{projection:?} x{zoom}: {p} in view, not in the fallback"
                        );
                    }
                }
                // zoomed in, the map narrows to what is in view
                if zoom < 1.0 {
                    let (whole, _) = frame_of(&fitted);
                    assert!(
                        frame.texel < whole.texel * 0.75,
                        "{projection:?}: {} zoomed in, {} the whole",
                        frame.texel,
                        whole.texel
                    );
                }
            }
        }
    }

    /// The window of nothing is none; one outside the box is all of the
    /// box, so the map still holds the scene.
    #[test]
    fn a_window_outside_the_box_maps_all_of_it() {
        let view = LightView::new(bounds(), DVec3::new(0.2, -0.4, 0.9)).unwrap();
        assert_eq!(view.window_of([]), None);
        let far = DVec2::splat(1e4);
        let outside = view.frame(
            Window {
                lo: far,
                hi: far * 2.0,
            },
            1024,
        );
        let whole = view.frame(
            Window {
                lo: view.lo.truncate(),
                hi: view.hi.truncate(),
            },
            1024,
        );
        assert_eq!(outside, whole);
        for p in grid() {
            assert!(inside(clip(outside.view_proj, p)), "{p}");
        }
    }

    /// Panning by less than the map's width keeps its size and moves it
    /// by whole texels, so a shadow's edge stays where it was on the part.
    #[test]
    fn panning_moves_the_shadow_map_by_whole_texels() {
        let mut camera = Camera::default();
        let [lo, hi] = bounds();
        camera.fit(lo, hi);
        camera.distance *= 0.3;
        let light = DVec3::new(0.2, -0.4, 0.9);
        let frame = |camera: &Camera| {
            let seen = seen(camera, 1.5);
            light_frame(bounds(), camera, 1.5, light, 1024, Some(&seen)).unwrap()
        };
        let a = frame(&camera);
        camera.target += camera.basis().0 * 0.37;
        let b = frame(&camera);
        assert_eq!(a.texel, b.texel);
        // the same scene point lands a whole number of texels further on
        let p = DVec3::new(3.0, 4.0, 5.0);
        let (ca, cb) = (clip(a.view_proj, p), clip(b.view_proj, p));
        let texels = (cb.x - ca.x) * 1024.0 * 0.5;
        assert!((texels - texels.round()).abs() < 1e-2, "{texels}");
    }

    #[test]
    fn the_kernel_is_in_the_hemisphere_and_off_the_face() {
        let k = kernel(16);
        assert_eq!(k.len(), 16);
        for s in &k {
            let v = glam::Vec3::new(s[0], s[1], s[2]);
            assert!(v.length() <= 1.0 + 1e-5 && v.length() >= 0.1);
            assert!(s[2] >= 0.15 * v.length() - 1e-5);
        }
        assert_eq!(kernel(99).len(), MAX_SAMPLES);
    }

    #[test]
    fn quality_reads_back_as_written() {
        for q in Quality::ALL {
            assert_eq!(Quality::parse(q.id()), Some(q));
        }
        assert_eq!(Quality::parse("ultra"), None);
    }
}
