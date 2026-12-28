//! Wood: a grain worked out for each point drawn from where in
//! its body that is (`shaders/wood.wgsl`), so it needs no picture and nothing
//! unwrapped, and a cut through a board shows the end of the grain its faces
//! show the side of. Here is what the shader is told: how a wood's grain is, and
//! how each body lies in the tree it came from.

use crate::pick::{INDEX_MASK, KIND_SHIFT};
use crate::scene::MeshData;
pub use cad_core::materials::Wood as Grain;
use glam::{DMat4, Mat3, Vec3};
use std::sync::{Arc, Mutex};

/// How many texels of the look table a body's grain takes.
pub const TEXELS: usize = 4;

/// How a body lies in the wood: the grain runs along `along`, `across` is
/// the way its boards lie side by side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub centre: Vec3,
    pub along: Vec3,
    pub across: Vec3,
}

impl Frame {
    /// The texels the shader reads, `from` putting the mesh drawn where the
    /// frame was worked out.
    pub(crate) fn texels(&self, g: &Grain, from: DMat4) -> [[f32; 4]; TEXELS] {
        let back = from.inverse().as_mat4();
        let (c, a, b) = (
            back.transform_point3(self.centre),
            back.transform_vector3(self.along).normalize_or_zero(),
            back.transform_vector3(self.across).normalize_or_zero(),
        );
        [
            [g.rings.max(0.05), g.contrast, g.waves, g.pores],
            [a.x, a.y, a.z, g.boards.max(0.0)],
            [b.x, b.y, b.z, g.plies.max(0.0)],
            [c.x, c.y, c.z, 0.0],
        ]
    }
}

/// Each body's frame in a mesh, worked out when the first of its bodies is wood
/// and kept with it, as its faces' boxes are (`face_boxes`).
#[derive(Default)]
pub struct Frames(Mutex<Option<Arc<Kept>>>);

pub struct Kept {
    points: usize,
    /// By the mesh's groups.
    pub bodies: Vec<Frame>,
    /// The group each face is of, `Face{i+1}`'s at `i`.
    pub of_face: Vec<u32>,
}

impl Clone for Frames {
    fn clone(&self) -> Self {
        Self(Mutex::new(self.0.lock().map(|b| b.clone()).unwrap_or(None)))
    }
}

/// Not part of what a mesh is.
impl PartialEq for Frames {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for Frames {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Frames")
    }
}

impl Frames {
    pub fn of(&self, mesh: &MeshData) -> Arc<Kept> {
        let points = mesh.positions.len();
        let mut kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(k) = kept.as_ref().filter(|k| k.points == points) {
            return k.clone();
        }
        let made = Arc::new(Kept::of(mesh));
        *kept = Some(made.clone());
        made
    }
}

impl Kept {
    fn of(mesh: &MeshData) -> Kept {
        let count = mesh.group_bodies.len().max(1);
        // each body's area, its middle and how it spreads about the origin
        let mut sums = vec![(0f64, glam::DVec3::ZERO, glam::DMat3::ZERO); count];
        let mut of_face: Vec<u32> = vec![];
        let outer = |v: glam::DVec3| glam::DMat3::from_cols(v * v.x, v * v.y, v * v.z);
        for t in mesh.indices.as_chunks::<3>().0 {
            let group = mesh.groups.get(t[0] as usize).copied().unwrap_or(0);
            let id = mesh.pick_ids[t[0] as usize];
            // 1: a face's (`PickId::encode`)
            if (id >> KIND_SHIFT) & 3 == 1 {
                let face = (id & INDEX_MASK) as usize;
                if of_face.len() < face {
                    of_face.resize(face, 0);
                }
                if face > 0 {
                    of_face[face - 1] = group;
                }
            }
            let Some(sum) = sums.get_mut(group as usize) else {
                continue;
            };
            let [a, b, c] = t.map(|i| Vec3::from(mesh.positions[i as usize]).as_dvec3());
            let area = (b - a).cross(c - a).length() * 0.5;
            let all = a + b + c;
            sum.0 += area;
            sum.1 += all * (area / 3.0);
            sum.2 += (outer(a) + outer(b) + outer(c) + outer(all)) * (area / 12.0);
        }
        let bodies = sums
            .into_iter()
            .map(|(area, middle, spread)| {
                if area <= 0.0 {
                    return Frame {
                        centre: Vec3::ZERO,
                        along: Vec3::X,
                        across: Vec3::Y,
                    };
                }
                let centre = middle / area;
                let about = spread * (1.0 / area) - outer(centre);
                let (along, across) = longest(about);
                Frame {
                    centre: centre.as_vec3(),
                    along,
                    across,
                }
            })
            .collect();
        Kept {
            points: mesh.positions.len(),
            bodies,
            of_face,
        }
    }
}

/// The two directions a body spreads furthest in, by its covariance: the
/// longest first. A direction almost one of the part's own is that one, and
/// where two are as long as each other the part's X, then Y, is before the rest.
fn longest(m: glam::DMat3) -> (Vec3, Vec3) {
    let (sizes, axes) = eigen(m);
    let mut at = [0, 1, 2];
    at.sort_by(|&a, &b| sizes[b].total_cmp(&sizes[a]));
    let own = [glam::DVec3::X, glam::DVec3::Y, glam::DVec3::Z];
    let near = |v: glam::DVec3| {
        let o = own.into_iter().find(|o| o.dot(v).abs() > 0.9976);
        o.unwrap_or(v)
    };
    let alike = |a: usize, b: usize| sizes[at[b]] > sizes[at[a]] * 0.94;
    // the part's own direction that lies most in the plane square to `n`
    let within = |n: glam::DVec3| {
        let flat = own.map(|o| o - n * o.dot(n));
        let best = (0..3).find(|&i| flat[i].length() > 0.8).unwrap_or(0);
        flat[best].normalize()
    };
    let (along, across) = match (alike(0, 1), alike(1, 2)) {
        // a ball, a cube
        (true, true) => (own[0], own[1]),
        // a disc, a square panel
        (true, false) => {
            let n = near(axes[at[2]]);
            let a = within(n);
            (a, n.cross(a))
        }
        // a rod: its boards lie any way round it
        (false, true) => {
            let a = near(axes[at[0]]);
            (a, within(a))
        }
        (false, false) => (near(axes[at[0]]), near(axes[at[1]])),
    };
    let across = (across - along * across.dot(along)).normalize_or(along.any_orthonormal_vector());
    let m = Mat3::from_cols(along.as_vec3(), across.as_vec3(), Vec3::ZERO);
    (m.x_axis, m.y_axis)
}

/// A symmetric matrix's sizes and the directions they are along (Jacobi).
fn eigen(m: glam::DMat3) -> ([f64; 3], [glam::DVec3; 3]) {
    let mut a = m.to_cols_array_2d();
    let mut v = glam::DMat3::IDENTITY.to_cols_array_2d();
    for _ in 0..24 {
        let (p, q) = [(0, 1), (0, 2), (1, 2)]
            .into_iter()
            .max_by(|x, y| a[x.0][x.1].abs().total_cmp(&a[y.0][y.1].abs()))
            .expect("three");
        if a[p][q].abs() < 1e-12 * (a[0][0] + a[1][1] + a[2][2]).abs() {
            break;
        }
        let turn = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
        let t = turn.signum() / (turn.abs() + (turn * turn + 1.0).sqrt());
        let t = if turn == 0.0 { 1.0 } else { t };
        let c = 1.0 / (t * t + 1.0).sqrt();
        let s = t * c;
        for row in &mut a {
            let (x, y) = (row[p], row[q]);
            (row[p], row[q]) = (c * x - s * y, s * x + c * y);
        }
        for m in [&mut a, &mut v] {
            let (x, y) = (m[p], m[q]);
            m[p] = std::array::from_fn(|k| c * x[k] - s * y[k]);
            m[q] = std::array::from_fn(|k| s * x[k] + c * y[k]);
        }
    }
    ([a[0][0], a[1][1], a[2][2]], v.map(glam::DVec3::from_array))
}

fn mixed(h: u32) -> u32 {
    let s = h.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let w = ((s >> ((s >> 28) + 4)) ^ s).wrapping_mul(277_803_737);
    (w >> 22) ^ w
}

fn hash(p: [i32; 3]) -> u32 {
    let z = mixed(p[2] as u32);
    mixed((p[0] as u32).wrapping_add(mixed((p[1] as u32).wrapping_add(z))))
}

fn unit(h: u32) -> f32 {
    (h >> 8) as f32 / 16_777_216.0
}

fn noise(p: Vec3) -> f32 {
    let i = p.floor();
    let f = p - i;
    let w = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let i = i.as_ivec3();
    let at = |x, y, z| unit(hash([i.x + x, i.y + y, i.z + z]));
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let layer = |z| {
        let near = lerp(at(0, 0, z), at(1, 0, z), w.x);
        lerp(near, lerp(at(0, 1, z), at(1, 1, z), w.x), w.y)
    };
    lerp(layer(0), layer(1), w.z) * 2.0 - 1.0
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `wood.wgsl`'s `wood` for a chip, a ball some 30 mm across: the colour of its
/// point `p`, the grain along x, its rings and layers and none of what is finer
/// than a chip's pixels, `foot` mm wide.
pub fn on_chip(g: &Grain, base: Vec3, p: Vec3, foot: f32) -> Vec3 {
    // across, up and along (the layers and boards below count from the middle
    // both ways, and their sums wrap as the shader's do)
    let mut p = Vec3::new(p.y, p.z, p.x);
    let mut seed = 5u32;
    let mut tone = 0.0;
    if g.plies > 0.0 {
        let ply = (p.y / g.plies + 0.5).floor() as i32;
        seed = mixed(seed.wrapping_add(ply as u32));
        if ply & 1 != 0 {
            p = Vec3::new(p.z, p.y, p.x);
            tone += 0.22;
        }
    }
    if g.boards > 0.0 {
        // as many as show on a ball
        let wide = g.boards.min(12.0);
        let k = (p.x / wide + 0.5).floor();
        p.x -= k * wide;
        seed = mixed(seed.wrapping_add((k as i32) as u32));
        tone += 1.1 * (1.0 - smooth(0.0, foot, 0.5 * wide - p.x.abs()));
    }
    let [h1, h2, h3] = [0, 1, 2].map(|k| unit(mixed(seed.wrapping_add(k))));
    // rings a ball so small shows several of
    let rings = g.rings.clamp(foot * 2.5, 4.0);
    let z = p.z + h3 * 9000.0;
    let bend = |k: f32, y: f32| noise(Vec3::new(z * k, y, 0.5));
    let mut c = Vec3::new(p.x, p.y, 0.0);
    c += Vec3::new((h1 - 0.5) * 9.0, 6.0 + 9.0 * h2, 0.0) * rings;
    c += Vec3::new(bend(0.0035, 1.5), bend(0.0045, 9.5), 0.0) * rings * (1.0 + 3.5 * g.waves);
    let mut r = c.length() + z * 0.006;
    r += noise(Vec3::new(c.x * 0.22 / rings, c.y * 0.22 / rings, z * 0.02)) * rings * 1.6 * g.waves;
    let years = r / rings + 0.55 * noise(Vec3::new(r / rings * 0.45, h1 * 90.0, 3.5));
    let year = years.fract();
    let late = year.powf(2.6) * (1.0 - smooth(1.0 - (foot / rings).clamp(0.07, 0.5), 1.0, year));
    let that = 0.65 + 0.7 * unit(hash([years.floor() as i32, 7, 7]));
    tone += (late * that - 0.24) * g.contrast * 1.5;
    tone += 0.16 * noise(Vec3::new(p.x * 0.3, p.y * 0.3, z * 0.01));
    let k = tone.clamp(-0.6, 2.2) * 0.62;
    base * base.max(Vec3::splat(0.002)).powf(k)
}
