//! Environments: the Render look lit by an HDR image of
//! a real place (an equirectangular Radiance `.hdr`) in place of the
//! procedural studio of `looks.rs`.
//!
//! The light stays where the studio's is: an
//! environment turns with the camera, as the studio does, its up the
//! screen's, turned about it so that its brightest light (a softbox, the
//! sun) comes from the studio's key's side. That light is taken out of the
//! image and drawn as a light of its own, the key (`Key`), so the view's
//! shadows are cast by it and only its share of the light is shadowed.
//! The rest of the image lights the faces two ways: matte faces by its
//! irradiance, nine spherical-harmonic coefficients (`sh`); reflections
//! from its radiance blurred for each roughness, on the GPU
//! (`env.wgsl`'s `fs_prefilter`), the levels of one texture.
//!
//! Every environment is brought to the studio's brightness (`exposure`),
//! so a switch from one to another changes the light, not the exposure.
//!
//! Directions here are the environment's: y up, the image's middle
//! towards -z, its right quarter towards +x.

use cad_words::render::environment as words;
use glam::Vec3;
use std::f32::consts::PI;

/// An HDR image: linear RGB, rows from the top.
#[derive(Clone, Debug)]
pub struct Hdr {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<[f32; 3]>,
}

/// Reads a Radiance `.hdr` (RGBE, run-length encoded or flat).
pub fn read_hdr(bytes: &[u8]) -> Result<Hdr, String> {
    let mut at = 0;
    let mut line = || -> Result<&[u8], String> {
        let start = at;
        let end = bytes[start..]
            .iter()
            .position(|b| *b == b'\n')
            .ok_or(words::AN_HDR_IMAGES_HEADER_ENDS_EARLY.text())?;
        at = start + end + 1;
        Ok(&bytes[start..start + end])
    };
    let magic = line()?;
    if !(magic.starts_with(b"#?RADIANCE") || magic.starts_with(b"#?RGBE")) {
        return Err(words::NOT_A_RADIANCE_HDR_IMAGE.text().into());
    }
    loop {
        let l = line()?;
        if l.is_empty() {
            break;
        }
        if l.starts_with(b"FORMAT=") && l != b"FORMAT=32-bit_rle_rgbe" {
            return Err(words::ONLY_RGBE_HDR_IMAGES_ARE_READ.text().into());
        }
    }
    let size = String::from_utf8_lossy(line()?).into_owned();
    let parts: Vec<&str> = size.split_whitespace().collect();
    let (height, width) = match parts.as_slice() {
        ["-Y", h, "+X", w] => (
            h.parse::<u32>().map_err(|_| words::A_BAD_HDR_SIZE.text())?,
            w.parse::<u32>().map_err(|_| words::A_BAD_HDR_SIZE.text())?,
        ),
        _ => return Err(words::ONLY_TOP_DOWN_LEFT_TO_RIGHT.text().into()),
    };
    let mut data = &bytes[at..];
    let mut pixels = Vec::with_capacity((width * height) as usize);
    let mut scan = vec![[0u8; 4]; width as usize];
    for _ in 0..height {
        let rle = (8..32768).contains(&width)
            && data.len() >= 4
            && data[0] == 2
            && data[1] == 2
            && u32::from(data[2]) << 8 | u32::from(data[3]) == width;
        if rle {
            data = &data[4..];
            for channel in 0..4 {
                let mut x = 0usize;
                while x < width as usize {
                    let (&count, rest) = data
                        .split_first()
                        .ok_or(words::AN_HDR_IMAGE_ENDS_EARLY.text())?;
                    data = rest;
                    if count > 128 {
                        let n = usize::from(count - 128);
                        let (&v, rest) = data
                            .split_first()
                            .ok_or(words::AN_HDR_IMAGE_ENDS_EARLY.text())?;
                        data = rest;
                        for p in scan.iter_mut().skip(x).take(n) {
                            p[channel] = v;
                        }
                        x += n;
                    } else {
                        let n = usize::from(count);
                        if n == 0 || data.len() < n || x + n > width as usize {
                            return Err(words::A_BAD_HDR_SCANLINE.text().into());
                        }
                        for (p, v) in scan.iter_mut().skip(x).zip(&data[..n]) {
                            p[channel] = *v;
                        }
                        data = &data[n..];
                        x += n;
                    }
                }
            }
        } else {
            let n = width as usize * 4;
            if data.len() < n {
                return Err(words::AN_HDR_IMAGE_ENDS_EARLY.text().into());
            }
            for (p, c) in scan.iter_mut().zip(data[..n].chunks_exact(4)) {
                *p = [c[0], c[1], c[2], c[3]];
            }
            data = &data[n..];
        }
        pixels.extend(scan.iter().map(|[r, g, b, e]| {
            if *e == 0 {
                [0.0; 3]
            } else {
                let f = (f32::from(*e) - 136.0).exp2();
                [
                    (f32::from(*r) + 0.5) * f,
                    (f32::from(*g) + 0.5) * f,
                    (f32::from(*b) + 0.5) * f,
                ]
            }
        }));
    }
    Ok(Hdr {
        width,
        height,
        pixels,
    })
}

/// The direction a texel's centre looks along.
pub fn direction(x: u32, y: u32, width: u32, height: u32) -> Vec3 {
    let theta = (y as f32 + 0.5) / height as f32 * PI;
    let phi = (x as f32 + 0.5) / width as f32 * 2.0 * PI - PI;
    Vec3::new(
        theta.sin() * phi.sin(),
        theta.cos(),
        -theta.sin() * phi.cos(),
    )
}

/// Where a direction falls in the image, 0 to 1 across and down
/// (`env.wgsl`'s and `scene.wgsl`'s `env_uv`).
pub fn uv(d: Vec3) -> [f32; 2] {
    let phi = d.x.atan2(-d.z);
    let theta = d.y.clamp(-1.0, 1.0).acos();
    [phi / (2.0 * PI) + 0.5, theta / PI]
}

fn luminance(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// The environment's brightest light, drawn as a light of its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    /// Towards it (the environment's directions).
    pub dir: Vec3,
    /// Its mean radiance, linear RGB.
    pub radiance: Vec3,
    /// Its half-size, radians: the disc of its solid angle.
    pub size: f32,
}

impl Key {
    /// The light it gives a face square to it.
    pub fn irradiance(&self) -> Vec3 {
        self.radiance * (PI * self.size * self.size)
    }
}

/// An environment made ready to light with.
#[derive(Clone, Debug)]
pub struct Prepared {
    /// The image less its key, at the studio's brightness, RGBA16F's
    /// bits, rows from the top; and each smaller level, halved, down to
    /// a pixel high (the prefilter reads the levels by how wide a sample
    /// is).
    pub levels: Vec<(u32, u32, Vec<[u16; 4]>)>,
    /// The irradiance of the image less its key, over pi (the light a
    /// white matte face gives back): nine coefficients of the spherical
    /// harmonics, cosine-convolved, for `irradiance_sh`.
    pub sh: [Vec3; 9],
    pub key: Option<Key>,
    /// How far it was turned about the up to bring its key to the
    /// studio's key's side, radians.
    pub turn: f32,
    /// What its radiance was scaled by to be as bright as the studio.
    pub exposure: f32,
}

/// Cells of the coarse image the key is looked for in, across (about
/// 6° each): where the most light comes from at that size is a softbox's
/// face or the sun with its glow, not one hot pixel.
const KEY_CELLS: u32 = 64;

/// Of the brightest cell's mean radiance, what a texel needs to be part of
/// the key grown from it: a softbox's whole face, a sun's disc.
const KEY_SHARE: f32 = 0.5;

/// And of the whole image's mean: an evenly lit room has no key.
const KEY_OVER_MEAN: f32 = 4.0;

/// Larger than this, the brightest part of the image is no light but a
/// bright sky or wall: no key is taken out (steradians, a disc of about
/// 50°).
const KEY_MOST: f32 = 0.6;

/// Makes `hdr` ready to light with, its key turned to `towards` (the
/// studio's key, view space, as the environment turns with the camera)
/// and its brightness matched to `studio_up`, the studio's irradiance
/// straight up (`looks::irradiance`).
pub fn prepare(hdr: &Hdr, towards: Vec3, studio_up: Vec3) -> Prepared {
    let (w, h) = (hdr.width, hdr.height);
    let mut pixels = hdr.pixels.clone();
    let solid = |y: u32| {
        let theta = (y as f32 + 0.5) / h as f32 * PI;
        (2.0 * PI / w as f32) * (PI / h as f32) * theta.sin()
    };
    let key = take_key(&mut pixels, w, h, &solid);
    // irradiance less the key, over pi, in nine coefficients
    let mut sh = [Vec3::ZERO; 9];
    for y in 0..h {
        let d_omega = solid(y);
        for x in 0..w {
            let c = Vec3::from_array(pixels[(y * w + x) as usize]) * d_omega;
            let basis = sh_basis(direction(x, y, w, h));
            for (s, b) in sh.iter_mut().zip(basis) {
                *s += c * b;
            }
        }
    }
    // cosine-convolved (Ramamoorthi and Hanrahan), then over pi
    let band = [PI, 2.0 * PI / 3.0, PI / 4.0];
    for (i, s) in sh.iter_mut().enumerate() {
        let l = match i {
            0 => 0,
            1..=3 => 1,
            _ => 2,
        };
        *s *= band[l] / PI;
    }
    // as bright as the studio straight up, its key with it
    let up = irradiance_sh(&sh, Vec3::Y)
        + key.map_or(Vec3::ZERO, |k| {
            k.irradiance() / PI * k.dir.dot(Vec3::Y).max(0.0)
        });
    let lum = |v: Vec3| luminance(v.to_array());
    let exposure = if lum(up) > 1e-6 {
        lum(studio_up) / lum(up)
    } else {
        1.0
    };
    for s in &mut sh {
        *s *= exposure;
    }
    for p in &mut pixels {
        *p = p.map(|c| c * exposure);
    }
    let key = key.map(|k| Key {
        radiance: k.radiance * exposure,
        ..k
    });
    // turned about the up so its key comes from the studio key's side
    let azimuth = |d: Vec3| d.x.atan2(-d.z);
    let turn = key.map_or(0.0, |k| azimuth(towards) - azimuth(k.dir));
    Prepared {
        levels: levels(&pixels, w, h),
        sh,
        key,
        turn,
        exposure,
    }
}

/// Takes the image's brightest light out of it: the bright region round
/// its brightest texel, filled with what is round it. `None` where that is
/// no light (too large: a bright sky).
fn take_key(pixels: &mut [[f32; 3]], w: u32, h: u32, solid: &impl Fn(u32) -> f32) -> Option<Key> {
    let lum: Vec<f32> = pixels.iter().map(|p| luminance(*p)).collect();
    // where the most light comes from: the coarse cell of most power
    let (cw, ch) = (KEY_CELLS.min(w), (KEY_CELLS / 2).min(h));
    let mut power = vec![0.0f32; (cw * ch) as usize];
    let mut area = vec![0.0f32; (cw * ch) as usize];
    let mut total = (0.0f32, 0.0f32);
    for y in 0..h {
        let d_omega = solid(y);
        for x in 0..w {
            let cell = ((y * ch / h) * cw + x * cw / w) as usize;
            let l = lum[(y * w + x) as usize];
            power[cell] += l * d_omega;
            area[cell] += d_omega;
            total.0 += l * d_omega;
            total.1 += d_omega;
        }
    }
    let best = (0..power.len()).max_by(|a, b| power[*a].total_cmp(&power[*b]))?;
    if power[best] <= 0.0 {
        return None;
    }
    let bright = (KEY_SHARE * power[best] / area[best]).max(KEY_OVER_MEAN * total.0 / total.1);
    // grown from the cell's brightest texel, joined across the seam
    let (bx, by) = (best as u32 % cw, best as u32 / cw);
    let in_cell = |i: usize| {
        let (x, y) = (i as u32 % w, i as u32 / w);
        x * cw / w == bx && y * ch / h == by
    };
    let peak_at = (0..lum.len())
        .filter(|i| in_cell(*i))
        .max_by(|a, b| lum[*a].total_cmp(&lum[*b]))?;
    if lum[peak_at] < bright {
        return None;
    }
    let mut inside = vec![false; pixels.len()];
    let mut stack = vec![peak_at];
    inside[peak_at] = true;
    let mut region = Vec::new();
    while let Some(i) = stack.pop() {
        region.push(i);
        let (x, y) = ((i as u32) % w, (i as u32) / w);
        let mut near = vec![((x + 1) % w, y), ((x + w - 1) % w, y)];
        if y > 0 {
            near.push((x, y - 1));
        }
        if y + 1 < h {
            near.push((x, y + 1));
        }
        for (nx, ny) in near {
            let j = (ny * w + nx) as usize;
            if !inside[j] && lum[j] >= bright {
                inside[j] = true;
                stack.push(j);
            }
        }
    }
    let omega: f32 = region.iter().map(|i| solid(*i as u32 / w)).sum();
    if omega > KEY_MOST {
        return None;
    }
    // what fills it: the mean of the texels round it
    let mut rim = Vec3::ZERO;
    let mut rim_n = 0.0;
    for &i in &region {
        let (x, y) = ((i as u32) % w, (i as u32) / w);
        for (nx, ny) in [
            ((x + 1) % w, y),
            ((x + w - 1) % w, y),
            (x, y.saturating_sub(1)),
            (x, (y + 1).min(h - 1)),
        ] {
            let j = (ny * w + nx) as usize;
            if !inside[j] {
                rim += Vec3::from_array(pixels[j]);
                rim_n += 1.0;
            }
        }
    }
    let fill = if rim_n > 0.0 { rim / rim_n } else { Vec3::ZERO };
    let mut power = Vec3::ZERO;
    let mut towards = Vec3::ZERO;
    for &i in &region {
        let (x, y) = ((i as u32) % w, (i as u32) / w);
        let d_omega = solid(y);
        let c = (Vec3::from_array(pixels[i]) - fill).max(Vec3::ZERO);
        power += c * d_omega;
        towards += direction(x, y, w, h) * luminance(c.to_array()) * d_omega;
        pixels[i] = fill.to_array();
    }
    let dir = towards.try_normalize()?;
    Some(Key {
        dir,
        radiance: power / omega,
        size: (omega / PI).sqrt(),
    })
}

/// The nine real spherical harmonics at `d` (bands 0 to 2).
pub fn sh_basis(d: Vec3) -> [f32; 9] {
    let (x, y, z) = (d.x, d.y, d.z);
    [
        0.282_095,
        0.488_603 * y,
        0.488_603 * z,
        0.488_603 * x,
        1.092_548 * x * y,
        1.092_548 * y * z,
        0.315_392 * (3.0 * z * z - 1.0),
        1.092_548 * x * z,
        0.546_274 * (x * x - y * y),
    ]
}

/// The irradiance over pi a face of normal `n` gets from `sh`
/// (`scene.wgsl`'s `env_irradiance`).
pub fn irradiance_sh(sh: &[Vec3; 9], n: Vec3) -> Vec3 {
    sh.iter()
        .zip(sh_basis(n))
        .fold(Vec3::ZERO, |acc, (c, b)| acc + *c * b)
        .max(Vec3::ZERO)
}

/// The image and its halvings, as RGBA16F: half-floats hold up to
/// 65504, plenty once the key is out.
fn levels(pixels: &[[f32; 3]], w: u32, h: u32) -> Vec<(u32, u32, Vec<[u16; 4]>)> {
    let mut out = Vec::new();
    let mut cur: Vec<[f32; 3]> = pixels.to_vec();
    let (mut cw, mut ch) = (w, h);
    loop {
        out.push((
            cw,
            ch,
            cur.iter()
                .map(|p| {
                    [
                        half(p[0].min(65000.0)),
                        half(p[1].min(65000.0)),
                        half(p[2].min(65000.0)),
                        half(1.0),
                    ]
                })
                .collect(),
        ));
        if ch == 1 {
            break;
        }
        let (nw, nh) = ((cw / 2).max(1), (ch / 2).max(1));
        let mut next = vec![[0.0f32; 3]; (nw * nh) as usize];
        for y in 0..nh {
            for x in 0..nw {
                let mut s = [0.0f32; 3];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let sx = (x * 2 + dx).min(cw - 1);
                    let sy = (y * 2 + dy).min(ch - 1);
                    let p = cur[(sy * cw + sx) as usize];
                    for c in 0..3 {
                        s[c] += p[c] * 0.25;
                    }
                }
                next[(y * nw + x) as usize] = s;
            }
        }
        cur = next;
        cw = nw;
        ch = nh;
    }
    out
}

/// An f32 as IEEE half-float bits (round to nearest; past the range,
/// infinity; under it, nought).
pub fn half(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let mant = bits & 0x7f_ffff;
    if exp == 0xff {
        return sign | 0x7c00 | if mant != 0 { 0x200 } else { 0 };
    }
    let e = exp - 127 + 15;
    if e >= 0x1f {
        return sign | 0x7c00;
    }
    if e <= 0 {
        if e < -10 {
            return sign;
        }
        let m = (mant | 0x80_0000) >> (1 - e);
        return sign | ((m + 0x1000) >> 13) as u16;
    }
    let rounded = ((e as u32) << 10 | (mant >> 13)) + u32::from(mant & 0x1000 != 0);
    sign | rounded as u16
}

/// The environments the app comes with: Poly Haven's, CC0, 1K (`assets/environments/README.md`).
/// None of them is the studio of `looks.rs`, the Render look's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Preset {
    OpenSky,
    Loft,
    WhiteStudio,
    WarmStudio,
    Warehouse,
}

impl Preset {
    pub const ALL: [Preset; 5] = [
        Preset::WhiteStudio,
        Preset::WarmStudio,
        Preset::Loft,
        Preset::Warehouse,
        Preset::OpenSky,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Preset::OpenSky => "open_sky",
            Preset::Loft => "loft",
            Preset::WhiteStudio => "white_studio",
            Preset::WarmStudio => "warm_studio",
            Preset::Warehouse => "warehouse",
        }
    }

    pub fn parse(s: &str) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| p.id() == s)
    }

    pub fn label(self) -> cad_words::Msg {
        match self {
            Preset::OpenSky => words::OPEN_SKY,
            Preset::Loft => words::LOFT,
            Preset::WhiteStudio => words::WHITE_STUDIO,
            Preset::WarmStudio => words::WARM_STUDIO,
            Preset::Warehouse => words::WAREHOUSE,
        }
    }

    /// Its image, a Radiance `.hdr` compiled in.
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Preset::OpenSky => {
                include_bytes!("../assets/environments/kloofendal_48d_partly_cloudy_puresky.hdr")
            }
            Preset::Loft => include_bytes!("../assets/environments/photo_studio_loft_hall.hdr"),
            Preset::WhiteStudio => include_bytes!("../assets/environments/studio_small_09.hdr"),
            Preset::WarmStudio => include_bytes!("../assets/environments/ferndale_studio_03.hdr"),
            Preset::Warehouse => include_bytes!("../assets/environments/empty_warehouse_01.hdr"),
        }
    }

    /// Made ready to light the view with, as the studio would: its key on
    /// the studio key's side, as bright as the studio.
    pub fn prepare(self) -> Result<Prepared, String> {
        let hdr = read_hdr(self.bytes())?;
        Ok(prepare(
            &hdr,
            studio_key(),
            crate::looks::irradiance(Vec3::Y),
        ))
    }

    /// Its chip: a mirror ball in it, turned and as bright as the view
    /// has it, `size` pixels square, RGBA8 (straight alpha, clear round
    /// the ball).
    pub fn chip(self, size: u32) -> Vec<u8> {
        match read_hdr(self.bytes()) {
            Ok(hdr) => chip(&hdr, size),
            Err(_) => vec![0; (size * size * 4) as usize],
        }
    }
}

/// The studio's key, the side an environment's key is turned to.
fn studio_key() -> Vec3 {
    Vec3::from_array(crate::looks::KEY).normalize()
}

/// A direction of the view as the environment's, turned back about the up
/// by `turn` (`scene.wgsl`'s `env_turned`).
pub fn turned(d: Vec3, turn: f32) -> Vec3 {
    let (c, s) = (turn.cos(), turn.sin());
    Vec3::new(d.x * c + d.z * s, d.y, d.z * c - d.x * s)
}

/// `hdr` an eighth the size each way, each texel the mean of what it
/// covers: enough for a chip.
fn shrunk(hdr: &Hdr) -> Hdr {
    let (w, h) = ((hdr.width / 8).max(1), (hdr.height / 8).max(1));
    let (fx, fy) = (hdr.width / w, hdr.height / h);
    let mut pixels = vec![[0.0f32; 3]; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            let mut sum = Vec3::ZERO;
            for j in 0..fy {
                for i in 0..fx {
                    let at = ((y * fy + j) * hdr.width + x * fx + i) as usize;
                    sum += Vec3::from_array(hdr.pixels[at]);
                }
            }
            pixels[(y * w + x) as usize] = (sum / (fx * fy) as f32).to_array();
        }
    }
    Hdr {
        width: w,
        height: h,
        pixels,
    }
}

/// A mirror ball in `hdr`, as a chip (`Preset::chip`).
pub fn chip(hdr: &Hdr, size: u32) -> Vec<u8> {
    let small = shrunk(hdr);
    let p = prepare(&small, studio_key(), crate::looks::irradiance(Vec3::Y));
    let (w, h) = (small.width, small.height);
    crate::looks::sphere_with(size, |n| {
        let reflected = n * (2.0 * n.z) - Vec3::Z;
        let [u, v] = uv(turned(reflected, p.turn));
        let x = ((u * w as f32) as u32).min(w - 1);
        let y = ((v * h as f32) as u32).min(h - 1);
        let c = Vec3::from_array(small.pixels[(y * w + x) as usize]);
        crate::looks::encode(c * p.exposure * MIRROR)
    })
}

/// What a chip's mirror ball gives back of what it sees (the studio's
/// chip's too).
pub const MIRROR: f32 = 0.8;

/// Levels of the prefiltered reflections, roughness 0, 0.2 … 1
/// (`scene.wgsl` reads level roughness × (LEVELS − 1)).
pub const LEVELS: u32 = 6;

/// An environment on the GPU: its reflections, a level for each
/// roughness, and the sampler that reads them (round the seam, clamped
/// at the poles).
pub(crate) struct EnvGpu {
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
}

pub(crate) fn sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("cad-environment"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        ..Default::default()
    })
}

/// A texel of nothing: what the faces' shader binds while no environment
/// lights them.
pub(crate) fn stand_in(device: &wgpu::Device, queue: &wgpu::Queue) -> EnvGpu {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("cad-environment-none"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        texture.as_image_copy(),
        bytemuck::cast_slice(&[[0u16; 4]]),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(8),
            rows_per_image: Some(1),
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    EnvGpu {
        view: texture.create_view(&Default::default()),
        sampler: sampler(device),
    }
}

/// Puts `p` on the GPU: its levels as the source, then each roughness's
/// reflections drawn from them (`env.wgsl`).
pub(crate) fn upload(device: &wgpu::Device, queue: &wgpu::Queue, p: &Prepared) -> EnvGpu {
    let (w, h) = (p.levels[0].0, p.levels[0].1);
    let extent = |w, h| wgpu::Extent3d {
        width: w,
        height: h,
        depth_or_array_layers: 1,
    };
    let source = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("cad-environment-source"),
        size: extent(w, h),
        mip_level_count: p.levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, (lw, lh, texels)) in p.levels.iter().enumerate() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &source,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(texels),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(lw * 8),
                rows_per_image: Some(*lh),
            },
            extent(*lw, *lh),
        );
    }
    let out = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("cad-environment"),
        size: extent(w, h),
        mip_level_count: LEVELS,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("cad-environment"),
        source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
            "shaders/env.wgsl"
        ))),
    });
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("cad-environment-prefilter"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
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
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("cad-environment-prefilter"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("cad-environment-prefilter"),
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
            entry_point: Some("fs_prefilter"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba16Float,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    });
    let sampler = sampler(device);
    let source_view = source.create_view(&Default::default());
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("cad-environment-prefilter"),
    });
    for level in 0..LEVELS {
        let (lw, lh) = ((w >> level).max(1), (h >> level).max(1));
        let params: [f32; 4] = [
            level as f32 / (LEVELS - 1) as f32,
            p.levels.len() as f32,
            lw as f32,
            lh as f32,
        ];
        let uniform = wgpu::util::DeviceExt::create_buffer_init(
            device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("cad-environment-prefilter"),
                contents: bytemuck::cast_slice(&params),
                usage: wgpu::BufferUsages::UNIFORM,
            },
        );
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cad-environment-prefilter"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&source_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let view = out.create_view(&wgpu::TextureViewDescriptor {
            base_mip_level: level,
            mip_level_count: Some(1),
            ..Default::default()
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("cad-environment-prefilter"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
    queue.submit([encoder.finish()]);
    EnvGpu {
        view: out.create_view(&Default::default()),
        sampler,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directions_and_uvs_agree() {
        let (w, h) = (64, 32);
        for (x, y) in [(0, 0), (17, 9), (40, 20), (63, 31)] {
            let [u, v] = uv(direction(x, y, w, h));
            assert!((u * w as f32 - (x as f32 + 0.5)).abs() < 1e-3, "{x} {u}");
            assert!((v * h as f32 - (y as f32 + 0.5)).abs() < 1e-3, "{y} {v}");
        }
        // the image's middle is ahead (-z), its top up
        assert!(direction(32, 16, w, h).dot(-Vec3::Z) > 0.99);
        assert!(direction(0, 0, w, h).y > 0.99);
    }

    #[test]
    fn halves_round_trip_where_they_can() {
        for (v, bits) in [
            (0.0, 0),
            (1.0, 0x3c00),
            (-2.0, 0xc000),
            (0.5, 0x3800),
            (65504.0, 0x7bff),
        ] {
            assert_eq!(half(v), bits, "{v}");
        }
        assert_eq!(half(1e6), 0x7c00);
    }

    /// A grey room with a small bright light up and to the right.
    fn room() -> Hdr {
        let (w, h) = (128, 64);
        let light = Vec3::new(0.5, 0.6, -0.6).normalize();
        let pixels = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| {
                let d = direction(x, y, w, h);
                if d.dot(light) > 0.99 {
                    [40.0; 3]
                } else {
                    [0.5; 3]
                }
            })
            .collect();
        Hdr {
            width: w,
            height: h,
            pixels,
        }
    }

    #[test]
    fn the_brightest_light_is_taken_out_as_the_key() {
        let hdr = room();
        let towards = Vec3::new(-0.55, 0.62, 0.56).normalize();
        let p = prepare(&hdr, towards, Vec3::splat(1.0));
        let key = p.key.expect("a key");
        let light = Vec3::new(0.5, 0.6, -0.6).normalize();
        assert!(key.dir.dot(light) > 0.995, "{:?}", key.dir);
        // a disc of about 8°
        assert!((0.1..0.2).contains(&key.size), "{}", key.size);
        // what is left is the room, even all round
        let a = irradiance_sh(&p.sh, Vec3::Y);
        let b = irradiance_sh(&p.sh, -Vec3::X);
        assert!((a - b).length() < 0.05 * a.length(), "{a} {b}");
        // turned so the key comes from the studio key's side
        let turned = Vec3::new(
            key.dir.x * p.turn.cos() - key.dir.z * p.turn.sin(),
            key.dir.y,
            key.dir.z * p.turn.cos() + key.dir.x * p.turn.sin(),
        );
        let az = |d: Vec3| d.x.atan2(-d.z);
        assert!((az(turned) - az(towards)).abs() < 1e-3);
    }

    #[test]
    fn an_environment_is_as_bright_as_the_studio_straight_up() {
        let p = prepare(&room(), Vec3::Y, Vec3::splat(0.8));
        let key = p.key.unwrap();
        let up = irradiance_sh(&p.sh, Vec3::Y) + key.irradiance() / PI * key.dir.y.max(0.0);
        assert!((luminance(up.to_array()) - 0.8).abs() < 1e-3, "{up}");
    }

    /// Each environment the app comes with reads and makes a chip.
    #[test]
    fn the_presets_read_and_make_chips() {
        for p in Preset::ALL {
            assert_eq!(Preset::parse(p.id()), Some(p));
            let hdr = read_hdr(p.bytes()).unwrap();
            assert_eq!((hdr.width, hdr.height), (1024, 512), "{}", p.label());
            let chip = p.chip(16);
            assert_eq!(chip.len(), 16 * 16 * 4);
            assert_eq!(chip[3], 0, "clear in the corner");
            assert_eq!(chip[(8 * 16 + 8) * 4 + 3], 255, "the ball in the middle");
        }
        assert_eq!(Preset::parse("nowhere"), None);
    }

    #[test]
    fn a_small_hdr_reads() {
        // two pixels, flat (too narrow to run-length encode)
        let mut bytes = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 1 +X 2\n".to_vec();
        bytes.extend([128, 64, 0, 129, 0, 0, 0, 0]);
        let hdr = read_hdr(&bytes).unwrap();
        assert_eq!((hdr.width, hdr.height), (2, 1));
        assert!((hdr.pixels[0][0] - 1.0).abs() < 0.01, "{:?}", hdr.pixels[0]);
        assert!((hdr.pixels[0][1] - 0.5).abs() < 0.01);
        assert_eq!(hdr.pixels[1], [0.0; 3]);
    }
}
