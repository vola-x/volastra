//! `wood <folder>`: the wood grain (`grain.rs`) on shapes made of each wood, a
//! picture each, to look at when the shading changes.

use cad_core::ids::{ElementKind, ObjectName};
use cad_render::camera::{Camera, Projection, StandardView};
use cad_render::grain::Grain;
use cad_render::looks::{LookParams, srgb_to_linear};
use cad_render::scene::{MeshData, Scene, Shading};
use cad_render::{LineSet, PickId};
use glam::Vec3;

#[derive(Default)]
struct Shape {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    indices: Vec<u32>,
    groups: Vec<u32>,
}

impl Shape {
    fn quad(&mut self, p: [Vec3; 4], n: [Vec3; 4], group: u32) {
        let at = self.positions.len() as u32;
        for k in 0..4 {
            self.positions.push(p[k].to_array());
            self.normals.push(n[k].to_array());
            self.groups.push(group);
        }
        let out = (p[1] - p[0]).cross(p[2] - p[0]).dot(n.iter().sum::<Vec3>()) > 0.0;
        let t = if out {
            [0, 1, 2, 0, 2, 3]
        } else {
            [0, 2, 1, 0, 3, 2]
        };
        self.indices.extend(t.map(|i| at + i));
    }

    /// A box from `a` to `b`, its edges rounded by `r`.
    fn block(&mut self, a: Vec3, b: Vec3, r: f32, group: u32) {
        const N: usize = 6;
        let (mid, half) = ((a + b) * 0.5, (b - a) * 0.5 - Vec3::splat(r));
        // a cube's faces, each a grid whose outer cells go round the edges
        let steps: Vec<(f32, f32)> = (0..=N)
            .map(|i| {
                (
                    -1.0,
                    (i as f32 / N as f32 - 1.0) * std::f32::consts::FRAC_PI_4,
                )
            })
            .chain((0..=N).map(|i| (1.0, i as f32 / N as f32 * std::f32::consts::FRAC_PI_4)))
            .collect();
        for axis in 0..3 {
            for side in [-1.0f32, 1.0] {
                let at = |(su, au): (f32, f32), (sv, av): (f32, f32)| {
                    let mut n = Vec3::ZERO;
                    n[axis] = side;
                    n[(axis + 1) % 3] = au.tan();
                    n[(axis + 2) % 3] = av.tan();
                    let n = n.normalize();
                    let mut c = Vec3::ZERO;
                    c[axis] = side * half[axis];
                    c[(axis + 1) % 3] = su * half[(axis + 1) % 3];
                    c[(axis + 2) % 3] = sv * half[(axis + 2) % 3];
                    (mid + c + n * r, n)
                };
                for u in steps.windows(2) {
                    for v in steps.windows(2) {
                        let c = [
                            at(u[0], v[0]),
                            at(u[1], v[0]),
                            at(u[1], v[1]),
                            at(u[0], v[1]),
                        ];
                        self.quad(c.map(|x| x.0), c.map(|x| x.1), group);
                    }
                }
            }
        }
    }

    /// `line` (radius, height) turned about the upright through `at`.
    fn turned(&mut self, at: Vec3, line: &[(f32, f32)], group: u32) {
        const SIDES: usize = 160;
        let normal = |i: usize| {
            let (a, b) = (line[i.saturating_sub(1)], line[(i + 1).min(line.len() - 1)]);
            let (r, h) = (b.1 - a.1, a.0 - b.0);
            let l = (r * r + h * h).sqrt().max(1e-6);
            (r / l, h / l)
        };
        let point = |i: usize, j: usize| {
            let t = std::f32::consts::TAU * j as f32 / SIDES as f32;
            let (s, c) = t.sin_cos();
            let (n, h) = normal(i);
            (
                at + Vec3::new(line[i].0 * c, line[i].0 * s, line[i].1),
                Vec3::new(n * c, n * s, h),
            )
        };
        for i in 0..line.len() - 1 {
            for j in 0..SIDES {
                let c = [
                    point(i, j),
                    point(i, j + 1),
                    point(i + 1, j + 1),
                    point(i + 1, j),
                ];
                self.quad(c.map(|x| x.0), c.map(|x| x.1), group);
            }
        }
    }

    fn mesh(self) -> MeshData {
        let n = self.positions.len();
        let count = self.groups.iter().max().map_or(0, |g| g + 1);
        let far = |f: fn(f32, f32) -> f32, from: f32| {
            self.positions.iter().fold([from; 3], |b, p| {
                [f(b[0], p[0]), f(b[1], p[1]), f(b[2], p[2])]
            })
        };
        MeshData {
            bbox: [far(f32::min, f32::MAX), far(f32::max, f32::MIN)],
            pick_ids: vec![PickId::element(0, ElementKind::Face, 1).encode(); n].into(),
            groups: self.groups.into(),
            group_bodies: (0..count)
                .map(|g| Some(ObjectName::from(format!("b{g}").as_str())))
                .collect(),
            positions: self.positions.into(),
            normals: self.normals.into(),
            indices: self.indices,
            edges: LineSet::new(1.0),
            vertices: vec![],
            ray_index: Default::default(),
            face_boxes: Default::default(),
            grain: Default::default(),
            batches: Vec::new(),
        }
    }
}

struct Species {
    name: &'static str,
    rgb: [u8; 3],
    grain: Grain,
    rough: f32,
}

const fn grain(rings: f32, contrast: f32, waves: f32, pores: f32) -> Grain {
    Grain {
        rings,
        contrast,
        waves,
        pores,
        boards: 0.0,
        plies: 0.0,
    }
}

const WOODS: [Species; 6] = [
    Species {
        name: "oak",
        rgb: [0xb9, 0x8f, 0x5e],
        grain: grain(3.2, 0.55, 0.35, 0.9),
        rough: 0.5,
    },
    Species {
        name: "walnut",
        rgb: [0x6b, 0x4a, 0x34],
        grain: grain(4.2, 0.6, 0.6, 0.55),
        rough: 0.45,
    },
    Species {
        name: "teak",
        rgb: [0xa8, 0x74, 0x42],
        grain: grain(3.6, 0.5, 0.4, 0.5),
        rough: 0.5,
    },
    Species {
        name: "pine",
        rgb: [0xd9, 0xb0, 0x7a],
        grain: grain(5.0, 0.95, 0.35, 0.0),
        rough: 0.55,
    },
    Species {
        name: "maple",
        rgb: [0xd8, 0xbb, 0x90],
        grain: grain(3.0, 0.22, 0.5, 0.06),
        rough: 0.45,
    },
    Species {
        name: "mahogany",
        rgb: [0x8a, 0x47, 0x2c],
        grain: grain(6.0, 0.3, 0.5, 0.6),
        rough: 0.4,
    },
];

fn look(s: &Species, boards: f32) -> LookParams {
    LookParams {
        color: s.rgb.map(|c| srgb_to_linear(c as f32 / 255.0)),
        metallic: 0.0,
        roughness: s.rough,
        clear: 0.0,
        coat: 0.0,
        grain: Some(Grain { boards, ..s.grain }),
    }
}

fn scene(shape: Shape, looks: Vec<LookParams>) -> Scene {
    let mut scene = Scene::new();
    let object = scene.upsert_mesh(&ObjectName::from("wood"), shape.mesh());
    object.group_solid = vec![true; looks.len()];
    object.group_looks = looks.into_iter().map(Some).collect();
    scene.shading = Shading::Materials;
    scene.hide_edges = true;
    scene
}

fn save(scene: &Scene, view: (f64, f64), near: f64, to: &str) {
    let mut c = Camera {
        projection: Projection::Perspective { fov_deg: 28.0 },
        ..Camera::default()
    };
    c.set_view(StandardView::Isometric);
    c.yaw = view.0.to_radians();
    c.pitch = view.1.to_radians();
    let [a, b] = scene.drawn_bounds().expect("a shape");
    let at = |p: [f32; 3]| Vec3::from_array(p).as_dvec3();
    c.fit(at(a), at(b));
    c.distance *= near;
    let theme = cad_theme::builtin::thumbnail();
    let png = cad_render::thumbnail::view_png(scene, &c, 1100, &theme).expect("a picture");
    std::fs::write(to, png).expect("written");
}

/// The pictures of `rows`, small, on one sheet.
fn sheet(dir: &str, rows: &[Vec<String>]) {
    const SIDE: u32 = 560;
    let (w, h) = (rows[0].len() as u32 * SIDE, rows.len() as u32 * SIDE);
    let mut all = image::RgbaImage::new(w, h);
    for (y, row) in rows.iter().enumerate() {
        for (x, name) in row.iter().enumerate() {
            let one = image::open(format!("{dir}/{name}.png")).expect("a picture");
            let one = one.resize_exact(SIDE, SIDE, image::imageops::FilterType::Triangle);
            let at = (x as u32 * SIDE, y as u32 * SIDE);
            image::imageops::replace(&mut all, &one.to_rgba8(), at.0.into(), at.1.into());
        }
    }
    all.save(format!("{dir}/sheet-{}.png", rows[0][0]))
        .expect("written");
}

fn main() {
    let dir = std::env::args().nth(1).expect("a folder");
    let v = Vec3::new;
    let bowl: Vec<(f32, f32)> = {
        let outer = (0..=24).map(|i| {
            let t = i as f32 / 24.0 * 1.45;
            (28.0 + 72.0 * t.sin(), 62.0 * (1.0 - t.cos()) + 0.0)
        });
        let inner = (0..=24).rev().map(|i| {
            let t = i as f32 / 24.0 * 1.45;
            (
                28.0 * i as f32 / 24.0 + 65.0 * t.sin(),
                8.0 + 55.0 * (1.0 - t.cos()),
            )
        });
        std::iter::once((0.0, 0.0))
            .chain(outer)
            .chain(inner)
            .collect()
    };
    for s in &WOODS {
        // a board, a block that shows its end, and a bowl
        let mut a = Shape::default();
        a.block(v(-150.0, -95.0, 0.0), v(150.0, 15.0, 22.0), 2.0, 0);
        a.block(v(-150.0, 45.0, 0.0), v(-70.0, 125.0, 80.0), 2.0, 1);
        a.turned(v(55.0, 118.0, 0.0), &bowl, 2);
        let l = look(s, 0.0);
        let a = scene(a, vec![l; 3]);
        save(&a, (-62.0, 34.0), 0.8, &format!("{dir}/{}.png", s.name));
        // near enough to see its pores, and boards joined
        let mut a = Shape::default();
        a.block(v(-60.0, -40.0, 0.0), v(60.0, 40.0, 18.0), 1.5, 0);
        let near = scene(a, vec![l]);
        save(
            &near,
            (-62.0, 40.0),
            0.75,
            &format!("{dir}/{}-near.png", s.name),
        );
        let mut a = Shape::default();
        a.block(v(-600.0, -400.0, 0.0), v(600.0, 400.0, 28.0), 3.0, 0);
        let top = scene(a, vec![look(s, 95.0)]);
        save(
            &top,
            (-62.0, 40.0),
            0.75,
            &format!("{dir}/{}-boards.png", s.name),
        );
    }
    // plywood: its layers on its edges
    let ply = LookParams {
        color: [0xd2, 0xb0, 0x84].map(|c| srgb_to_linear(c as f32 / 255.0)),
        grain: Some(Grain {
            plies: 1.5,
            ..grain(9.0, 0.3, 0.75, 0.1)
        }),
        ..look(&WOODS[4], 0.0)
    };
    let mut a = Shape::default();
    a.block(v(-150.0, -95.0, 0.0), v(150.0, 15.0, 18.0), 0.6, 0);
    a.block(v(-150.0, 45.0, 0.0), v(150.0, 63.0, 120.0), 0.6, 1);
    save(
        &scene(a, vec![ply; 2]),
        (-62.0, 34.0),
        0.8,
        &format!("{dir}/plywood.png"),
    );
    let mut a = Shape::default();
    a.block(v(-60.0, -40.0, 0.0), v(60.0, 40.0, 18.0), 0.6, 0);
    save(
        &scene(a, vec![ply]),
        (-62.0, 30.0),
        0.62,
        &format!("{dir}/plywood-near.png"),
    );
    let mut a = Shape::default();
    a.block(v(-600.0, -400.0, 0.0), v(600.0, 400.0, 18.0), 0.6, 0);
    save(
        &scene(a, vec![ply]),
        (-62.0, 40.0),
        0.75,
        &format!("{dir}/plywood-boards.png"),
    );
    for some in WOODS.chunks(3) {
        let row = |s: &Species| {
            ["", "-near", "-boards"]
                .map(|k| format!("{}{k}", s.name))
                .to_vec()
        };
        sheet(&dir, &some.iter().map(row).collect::<Vec<_>>());
    }
    let row = ["plywood", "plywood-near", "plywood-boards"].map(str::to_owned);
    sheet(&dir, &[row.to_vec()]);
}
