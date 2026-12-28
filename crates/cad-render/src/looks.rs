//! How a material or finish looks, and the modelling looks
//! (matcaps): one shading model, run here on the CPU for
//! the preview chips and the matcap images, and in `scene.wgsl`
//! (`shade_look`) for the viewport, the two kept line for line alike so
//! a chip shows what the part will.
//!
//! The light is a photo studio fixed to the camera (as a matcap is): a
//! bright ceiling, a dark floor, a large softbox up and to the left, a
//! strip light behind on the right. Everything is in view space: x right,
//! y up, z towards the viewer. Colours are linear until `encode`.

use cad_core::materials::Look;
use cad_words::render::looks as words;
use glam::Vec3;

/// A look as the shader takes it: linear colour, metallic, roughness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LookParams {
    pub color: [f32; 3],
    pub metallic: f32,
    pub roughness: f32,
    /// 0 opaque, 1 clear (`Look::clear`).
    pub clear: f32,
    /// 0 none, 1 a full clear lacquer over it (`Look::coat`).
    pub coat: f32,
    /// A wood's (`grain.rs`): the colour is the wood's as a whole.
    pub grain: Option<crate::grain::Grain>,
}

impl LookParams {
    pub fn from_look(look: &Look) -> LookParams {
        LookParams {
            color: look.color.unit().map(srgb_to_linear),
            metallic: look.metallic.clamp(0.0, 1.0),
            roughness: look.roughness.clamp(0.0, 1.0),
            clear: look.clear.clamp(0.0, 1.0),
            coat: look.coat.clamp(0.0, 1.0),
            grain: look.wood,
        }
    }

    /// An sRGB colour (a theme's) as a plain satin plastic.
    pub fn plain(srgb: [f32; 3]) -> LookParams {
        LookParams {
            color: srgb.map(srgb_to_linear),
            metallic: 0.0,
            roughness: 0.55,
            clear: 0.0,
            coat: 0.0,
            grain: None,
        }
    }

    pub fn is_clear(&self) -> bool {
        self.clear > 0.0
    }
}

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    a + (b - a) * t
}

/// The key's direction (view space, towards it): the light the view's
/// shadows are cast by (`effects`).
pub const KEY: [f32; 3] = [-0.55, 0.62, 0.56];

/// The studio's lights: direction (view space), half-size (radians),
/// brightness.
const BOXES: [([f32; 3], f32, f32); 4] = [
    // the key: a big softbox above and to the left, in front
    (KEY, 0.42, 3.0),
    // a strip behind on the right: the rim along a curved edge
    ([0.86, 0.18, -0.47], 0.2, 2.0),
    // a broad fill low on the right, so faces turned down still see light
    ([0.75, -0.35, 0.55], 0.5, 0.9),
    // a small kicker low on the left
    ([-0.8, -0.25, 0.3], 0.16, 0.8),
];

const CEILING: [f32; 3] = [0.78, 0.8, 0.84];
const HORIZON: [f32; 3] = [0.46, 0.47, 0.5];
const FLOOR: [f32; 3] = [0.24, 0.24, 0.25];

/// What the studio shows along `d` to a surface of `roughness`: the
/// rougher, the softer every edge of it and the flatter the room.
pub fn environment(d: Vec3, roughness: f32) -> Vec3 {
    let r = roughness;
    let (ceiling, horizon, floor) = (
        Vec3::from_array(CEILING),
        Vec3::from_array(HORIZON),
        Vec3::from_array(FLOOR),
    );
    let sky = mix(horizon, ceiling, smoothstep(0.0, 0.9, d.y));
    // just below the horizon a dark band (the backdrop's foot), then the
    // floor, lighter: a mirror shows a horizon, a face turned down light
    let ground = mix(horizon * 0.22, floor, smoothstep(0.05, 0.75, -d.y));
    let edge = 0.05 + 0.6 * r;
    let mut c = mix(ground, sky, smoothstep(-edge, edge, d.y));
    // a rough surface sees the room's average
    c = mix(c, Vec3::splat(0.3), 0.6 * r * r);
    for (dir, size, power) in BOXES {
        let a = d
            .dot(Vec3::from_array(dir).normalize())
            .clamp(-1.0, 1.0)
            .acos();
        let soft = 0.04 + 1.1 * r;
        let k = 1.0 - smoothstep(size - 0.5 * soft, size + soft, a);
        // as wide, as dim: the light it gives stays the same
        let spread = (size * size) / ((size + 0.6 * soft) * (size + 0.6 * soft));
        c += Vec3::splat(power * k * spread);
    }
    c
}

/// The light a matte surface facing `n` receives.
pub fn irradiance(n: Vec3) -> Vec3 {
    let (ceiling, floor) = (Vec3::from_array(CEILING), Vec3::from_array(FLOOR));
    let mut c = mix(floor * 2.0, ceiling * 0.75, n.y * 0.5 + 0.5);
    for (dir, size, power) in BOXES {
        let l = Vec3::from_array(dir).normalize();
        c += Vec3::splat(power * size * size * 1.6 * n.dot(l).max(0.0));
    }
    c
}

/// A surface's colour, linear, before tone mapping: `n` its normal and
/// `v` the direction to the eye, both in view space and unit length.
pub fn shade(look: &LookParams, n: Vec3, v: Vec3) -> Vec3 {
    let base = Vec3::from_array(look.color);
    let (m, r) = (look.metallic, look.roughness.max(0.02));
    let nv = n.dot(v).max(0.0);
    let f0 = mix(Vec3::splat(0.04), base, m);
    let fr = (Vec3::splat(1.0 - r).max(f0) - f0) * (1.0 - nv).powi(5);
    let f = f0 + fr;
    let reflected = (n * (2.0 * n.dot(v)) - v).normalize();
    let spec = environment(reflected, r) * f;
    let diffuse = base * irradiance(n) * (1.0 - m) * (Vec3::ONE - f);
    // the lacquer reflects first, glossy whatever the base; what it
    // reflects the base underneath does not get
    let fc = look.coat * coat_fresnel(nv);
    (diffuse + spec) * (1.0 - fc) + environment(reflected, COAT_ROUGHNESS) * fc
}

/// A clear lacquer's roughness: a car's paint, polished.
pub const COAT_ROUGHNESS: f32 = 0.04;

/// How much a clear lacquer reflects, at the view's angle `nv` to the
/// face: a varnish's 4 % face on, all of it at a glance.
pub fn coat_fresnel(nv: f32) -> f32 {
    0.04 + (1.0 - COAT_ROUGHNESS - 0.04) * (1.0 - nv).powi(5)
}

/// A see-through surface as the screen shows it, over what
/// is behind: `(over, cover)`, premultiplied, so the view draws `over +
/// behind × (1 − cover)`. It covers what is behind by how opaque it is,
/// and more edge-on (Fresnel: glass seen at a glance mirrors); its
/// reflections add on top wherever it is clear.
pub fn shade_clear(look: &LookParams, n: Vec3, v: Vec3) -> ([f32; 3], f32) {
    let base = Vec3::from_array(look.color);
    let (m, r) = (look.metallic, look.roughness.max(0.02));
    let nv = n.dot(v).max(0.0);
    let f0 = mix(Vec3::splat(0.04), base, m);
    let f = f0 + (Vec3::splat(1.0 - r).max(f0) - f0) * (1.0 - nv).powi(5);
    let reflected = (n * (2.0 * n.dot(v)) - v).normalize();
    let spec = environment(reflected, r) * f;
    let diffuse = base * irradiance(n) * (1.0 - m) * (Vec3::ONE - f);
    let cover = ((1.0 - look.clear) + look.clear * f.max_element()).clamp(0.0, 1.0);
    let solid = Vec3::from_array(encode(diffuse + spec));
    let shine = Vec3::from_array(encode(spec));
    let over = solid * cover + shine * (1.0 - cover);
    (over.to_array(), cover)
}

/// Linear light to what the screen shows: a filmic curve (ACES, fitted),
/// then sRGB.
pub fn encode(c: Vec3) -> [f32; 3] {
    let c = c * 0.8;
    let t = (c * (c * 2.51 + 0.03)) / (c * (c * 2.43 + 0.59) + 0.14);
    t.to_array().map(linear_to_srgb)
}

/// How big a ball a wood's chip is, its radius, mm.
const CHIP: f32 = 15.0;

/// A sphere in `look`, `size` pixels square, RGBA8 (straight alpha, the
/// edge anti-aliased): the chip a material's row shows. A clear one is
/// see-through as in the view, its reflections kept.
pub fn sphere_rgba(look: &LookParams, size: u32) -> Vec<u8> {
    if !look.is_clear() {
        // a wood's, turned so its grain runs a little up to the right
        let turn = glam::Mat3::from_rotation_z(-0.35) * glam::Mat3::from_rotation_x(-0.6);
        let foot = 2.0 * CHIP / size as f32;
        return sphere_with(size, |n| {
            let grained = look.grain.map(|g| {
                let base = Vec3::from_array(look.color);
                let color = crate::grain::on_chip(&g, base, turn * n * CHIP, foot);
                LookParams {
                    color: color.to_array(),
                    ..*look
                }
            });
            encode(shade(grained.as_ref().unwrap_or(look), n, Vec3::Z))
        });
    }
    sphere_alpha(size, |n| {
        // premultiplied to straight: the reflections count as cover
        let (over, cover) = shade_clear(look, n, Vec3::Z);
        let a = over.iter().fold(cover, |a, c| a.max(*c)).clamp(1e-3, 1.0);
        (over.map(|c| c / a), a)
    })
}

/// A sphere shaded by `f` of its view-space normal (a matcap's image is
/// one, edge to edge).
pub fn sphere_with(size: u32, f: impl Fn(Vec3) -> [f32; 3]) -> Vec<u8> {
    sphere_alpha(size, |n| (f(n), 1.0))
}

/// `sphere_with`, `f` giving each point's alpha too.
fn sphere_alpha(size: u32, f: impl Fn(Vec3) -> ([f32; 3], f32)) -> Vec<u8> {
    let mut out = vec![0u8; (size * size * 4) as usize];
    let half = size as f32 * 0.5;
    for y in 0..size {
        for x in 0..size {
            // 4 samples a pixel for the rim, colour weighted by alpha
            let mut acc = [0.0f32; 3];
            let mut alpha = 0.0;
            for (sx, sy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let px = (x as f32 + sx - half) / half;
                let py = (half - (y as f32 + sy)) / half;
                let rr = px * px + py * py;
                if rr > 1.0 {
                    continue;
                }
                let n = Vec3::new(px, py, (1.0 - rr).sqrt());
                let (c, a) = f(n);
                for i in 0..3 {
                    acc[i] += c[i] * a;
                }
                alpha += a;
            }
            let i = ((y * size + x) * 4) as usize;
            if alpha > 0.0 {
                for c in 0..3 {
                    out[i + c] = (acc[c] / alpha * 255.0).round() as u8;
                }
                out[i + 3] = (alpha / 4.0 * 255.0).round() as u8;
            }
        }
    }
    out
}

/// The modelling looks: matcaps, an image of
/// a lit sphere the part's faces take by which way they face the screen.
/// They say nothing about what the part is made of; they show its form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Matcap {
    /// The theme's face colour, lit as before (no image).
    #[default]
    Studio,
    Clay,
    Porcelain,
    Graphite,
    RedWax,
    /// Black and white bands along the reflection: where two faces meet
    /// smoothly the bands run on unbroken (zebra stripes, a surfacing
    /// check). The view draws them at every pixel (`Shading::Zebra`); this image is the look's chip.
    Zebra,
}

impl Matcap {
    pub const ALL: [Matcap; 6] = [
        Matcap::Studio,
        Matcap::Clay,
        Matcap::Porcelain,
        Matcap::Graphite,
        Matcap::RedWax,
        Matcap::Zebra,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Matcap::Studio => "studio",
            Matcap::Clay => "clay",
            Matcap::Porcelain => "porcelain",
            Matcap::Graphite => "graphite",
            Matcap::RedWax => "red_wax",
            Matcap::Zebra => "zebra",
        }
    }

    pub fn parse(s: &str) -> Option<Matcap> {
        Matcap::ALL.into_iter().find(|m| m.id() == s)
    }

    pub fn label(self) -> cad_words::Msg {
        match self {
            Matcap::Studio => words::STUDIO,
            Matcap::Clay => words::CLAY,
            Matcap::Porcelain => words::PORCELAIN,
            Matcap::Graphite => words::GRAPHITE,
            Matcap::RedWax => words::RED_WAX,
            Matcap::Zebra => words::ZEBRA,
        }
    }

    /// The colour a sphere's point facing `n` shows, sRGB. `Studio` has
    /// no image of its own (the theme lights it); here it is a neutral
    /// grey for its chip.
    pub fn color(self, n: Vec3) -> [f32; 3] {
        let look = |rgb: [u8; 3], m: f32, r: f32| LookParams::from_look(&Look::new(rgb, m, r));
        match self {
            Matcap::Studio => encode(shade(&look([0x9a, 0x9e, 0xa6], 0.0, 0.6), n, Vec3::Z)),
            Matcap::Clay => encode(shade(&look([0xc2, 0xa8, 0x92], 0.0, 0.78), n, Vec3::Z)),
            Matcap::Porcelain => encode(shade(&look([0xee, 0xee, 0xec], 0.0, 0.16), n, Vec3::Z)),
            Matcap::Graphite => encode(shade(&look([0x2a, 0x2c, 0x31], 0.0, 0.22), n, Vec3::Z)),
            Matcap::RedWax => encode(shade(&look([0xa8, 0x22, 0x1e], 0.0, 0.3), n, Vec3::Z)),
            Matcap::Zebra => {
                // upright bands round the room, seen in the reflection: a
                // smooth join keeps them unbroken
                let r = (n * (2.0 * n.z) - Vec3::Z).normalize();
                let a = r.x.atan2(r.z) / std::f32::consts::PI * 9.0;
                let w = (a.rem_euclid(1.0) - 0.5).abs() * 2.0;
                let band = smoothstep(0.42, 0.58, w);
                let shade = 0.82 + 0.18 * n.z;
                let v = (0.06 + 0.9 * band) * shade;
                [v, v, v]
            }
        }
    }

    /// The image the shader samples: `size` square, RGBA8, the sphere
    /// filling it (its corners take the rim's colour, so sampling just
    /// outside does not go dark).
    pub fn image(self, size: u32) -> Vec<u8> {
        let mut out = vec![0u8; (size * size * 4) as usize];
        let half = size as f32 * 0.5;
        for y in 0..size {
            for x in 0..size {
                let px = (x as f32 + 0.5 - half) / half;
                let py = (half - (y as f32 + 0.5)) / half;
                let mut v = glam::Vec2::new(px, py);
                if v.length() > 0.999 {
                    v = v.normalize() * 0.999;
                }
                let n = Vec3::new(v.x, v.y, (1.0 - v.length_squared()).max(0.0).sqrt());
                let c = self.color(n);
                let i = ((y * size + x) * 4) as usize;
                for k in 0..3 {
                    out[i + k] = (c[k].clamp(0.0, 1.0) * 255.0).round() as u8;
                }
                out[i + 3] = 255;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_round_trips() {
        for v in [0.0, 0.02, 0.2, 0.5, 0.9, 1.0] {
            assert!((linear_to_srgb(srgb_to_linear(v)) - v).abs() < 1e-5);
        }
    }

    #[test]
    fn metal_mirrors_and_plastic_scatters() {
        let chrome = LookParams::from_look(&Look::new([0xe8, 0xe9, 0xec], 1.0, 0.04));
        let chalk = LookParams::from_look(&Look::new([0xe8, 0xe9, 0xec], 0.0, 0.95));
        // facing the key light's reflection: chrome far brighter there
        let key = Vec3::from_array(BOXES[0].0).normalize();
        let n = (key + Vec3::Z).normalize();
        assert!(shade(&chrome, n, Vec3::Z).x > 2.0 * shade(&chalk, n, Vec3::Z).x);
        // facing the floor's reflection: chrome dark, chalk still lit
        let n = (Vec3::new(0.0, -1.0, 0.0) + Vec3::Z).normalize();
        assert!(shade(&chrome, n, Vec3::Z).x < shade(&chalk, n, Vec3::Z).x);
    }

    #[test]
    fn a_rougher_box_is_wider_and_dimmer() {
        let key = Vec3::from_array(BOXES[0].0).normalize();
        assert!(environment(key, 0.05).x > environment(key, 0.8).x);
        // well off the box, a rough surface still catches some of it
        let off = (key + Vec3::new(0.6, -0.6, 0.0)).normalize();
        assert!(environment(off, 0.8).x > environment(off, 0.05).x);
    }

    /// A clear look lets what is behind through straight on, less so
    /// edge-on; its reflections stay.
    #[test]
    fn glass_shows_what_is_behind_and_mirrors_at_a_glance() {
        let glass = LookParams::from_look(&Look::new([0xc9, 0xe2, 0xdc], 0.0, 0.03).clear(0.9));
        let (_, facing) = shade_clear(&glass, Vec3::Z, Vec3::Z);
        assert!(facing < 0.2, "straight on, mostly clear: {facing}");
        let grazing = Vec3::new(0.0, 0.995, 0.1).normalize();
        let (_, edge) = shade_clear(&glass, grazing, Vec3::Z);
        assert!(edge > 2.0 * facing, "edge-on it mirrors: {edge}");
        // opaque, it is the plain shading
        let solid = LookParams {
            clear: 0.0,
            ..glass
        };
        let (over, cover) = shade_clear(&solid, Vec3::Z, Vec3::Z);
        assert_eq!(cover, 1.0);
        let plain = encode(shade(&solid, Vec3::Z, Vec3::Z));
        assert!(over.iter().zip(plain).all(|(a, b)| (a - b).abs() < 1e-5));
        // its chip lets the panel through
        let chip = sphere_rgba(&glass, 32);
        let a = chip[(16 * 32 + 16) * 4 + 3];
        assert!(a > 0 && a < 200, "see-through in the middle: {a}");
    }

    #[test]
    fn chips_are_round_and_anti_aliased() {
        let look = LookParams::plain([0.6, 0.6, 0.6]);
        let px = sphere_rgba(&look, 32);
        assert_eq!(px.len(), 32 * 32 * 4);
        let alpha = |x: usize, y: usize| px[(y * 32 + x) * 4 + 3];
        assert_eq!(alpha(0, 0), 0, "a corner is clear");
        assert_eq!(alpha(16, 16), 255, "the middle is solid");
        assert!(
            (0..32).any(|x| alpha(x, 4) > 0 && alpha(x, 4) < 255),
            "the rim is soft"
        );
    }

    #[test]
    fn matcaps_round_trip_their_ids_and_fill_their_image() {
        for m in Matcap::ALL {
            assert_eq!(Matcap::parse(m.id()), Some(m));
            let img = m.image(16);
            assert!(img.chunks(4).all(|p| p[3] == 255));
        }
        // zebra has both black and white bands
        let img = Matcap::Zebra.image(64);
        let lum: Vec<u8> = img.chunks(4).map(|p| p[0]).collect();
        assert!(lum.iter().any(|v| *v < 40) && lum.iter().any(|v| *v > 200));
    }

    #[test]
    fn a_coat_shines_sharp_over_a_matte_base() {
        let matte = LookParams {
            color: [0.1, 0.2, 0.6],
            metallic: 0.0,
            roughness: 0.8,
            clear: 0.0,
            coat: 0.0,
            grain: None,
        };
        let coated = LookParams { coat: 1.0, ..matte };
        // what the coat adds where `n` mirrors `d` to the eye
        let gain = |d: Vec3| {
            let n = (Vec3::Z + d.normalize()).normalize();
            (shade(&coated, n, Vec3::Z) - shade(&matte, n, Vec3::Z)).element_sum() / 3.0
        };
        // the key, sharp in the lacquer; beside it, next to nothing
        let at_key = gain(Vec3::from_array(KEY));
        let beside = gain(Vec3::new(0.0, 0.3, 1.0));
        assert!(
            at_key > 0.05 && at_key > 3.0 * beside,
            "{at_key} vs {beside}"
        );
    }
}
