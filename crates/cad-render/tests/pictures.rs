//! The renderer's pictures: a generated part drawn with no
//! window, in every look, compared with the accepted pictures beside this
//! file (`tests/pictures/<name>.png`). The geometry tests hold what a part is
//! (`tests/geometry/README.md`); these hold how it is drawn, what numbers cannot
//! see: shading, materials, edges, highlights, what Hide leaves out.
//!
//! Nothing but the renderer can change them: the part is made here and its
//! palette and looks are fixed here, so no change to the app, a theme, the
//! material library or the engine reaches them. A picture that changes is a
//! change to `cad-render`, its shaders or their inputs.
//!
//! ```sh
//! make render                                # compare; a change writes target/render/<name>.png
//! make render-accept                         # take this run's pictures, once they look right
//! make render-accept SHOT=zebra,draft        # some of them
//! ```
//!
//! `target/render/<name>.png` is the accepted picture, this run's and the
//! changed pixels side by side; `target/render/all.png` every shot. Accepted
//! on a Mac (Metal): another GPU rasterises otherwise, so elsewhere the shots
//! are drawn and not compared, and where there is no GPU the test passes,
//! saying so, as `scene_gpu` does.

use cad_core::ids::{ElementKind, ObjectName};
use cad_render::effects::{EffectsQuality, Quality};
use cad_render::environment::Preset;
use cad_render::looks::{LookParams, Matcap};
use cad_render::scene::{DraftAnalysis, FillSet, Highlight, MeshData, RenderObject, Shading};
use cad_render::scene::{LineSet, SectionPlane};
use cad_render::{Camera, DataSurface, PickId, Projection, Renderer, RendererConfig, Scene};
use cad_render::{StandardView, camera};
use cad_theme::{Rgba, Theme};
use glam::{DVec3, Mat4, Vec3};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::task::{Context, Poll, Waker};

/// Square, a multiple of 64 so a row reads back as it is.
const SIZE: u32 = 448;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// A pixel differs past this in a channel. Far tighter than the visual tests'
/// 24: two runs on one GPU come out byte for byte the same, and there is no
/// text or window here to flicker; at 8 a lighting 3% out passes on mid grey.
const TOLERANCE: u8 = 2;
/// How many pixels may differ: for what a driver's update does to an edge's
/// smoothing.
const MAX_PIXELS: usize = 16;

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(out) = future.as_mut().poll(&mut cx) {
            return out;
        }
        std::thread::yield_now();
    }
}

/// Every colour the renderer reads (`theme.cad`), fixed here: Classic CAD's,
/// spelled out, so a change to any theme is no change to a picture. A token
/// the renderer starts to read fails `the_palette_holds_every_colour_the_renderer_reads`,
/// or a theme's change would show in these as noise.
macro_rules! palette {
    ($($token:ident: $hex:literal,)*) => {
        const FROZEN: &[&str] = &[$(stringify!($token)),*];

        fn palette() -> Theme {
            let mut t = cad_theme::builtin::thumbnail();
            $(t.cad.$token = Rgba::from_hex($hex).expect("a colour");)*
            t
        }
    };
}

palette! {
    viewport_bg_top: "#d9dde3",
    viewport_bg_bottom: "#b4bac3",
    face: "#9fa6b0",
    face_selected: "#3a7bd5",
    face_preselected: "#e09a3e",
    face_created: "#4fb477",
    edge: "#2c3138",
    edge_selected: "#1d4f9e",
    edge_preselected: "#b5701b",
    section_cap: "#c9843c",
    draft_positive: "#2e8b3d",
    draft_requires: "#d8c23a",
    draft_negative: "#c96a10",
    sketch_fully_constrained: "#1f7a3d",
}

/// Builds a part's mesh a face at a time.
struct Builder {
    mesh: MeshData,
    slot: u16,
    faces: u32,
    edges: u32,
}

impl Builder {
    fn new(slot: u16, bbox: [[f32; 3]; 2], bodies: &[&str]) -> Builder {
        Builder {
            mesh: MeshData {
                positions: vec![].into(),
                normals: vec![].into(),
                pick_ids: vec![].into(),
                indices: vec![],
                edges: LineSet::new(1.5),
                vertices: vec![],
                bbox,
                groups: vec![].into(),
                group_bodies: bodies.iter().map(|b| Some(ObjectName::from(*b))).collect(),
                ray_index: Default::default(),
                face_boxes: Default::default(),
                grain: Default::default(),
                batches: Vec::new(),
            },
            slot,
            faces: 0,
            edges: 0,
        }
    }

    /// A face of `group`: its vertices with their normals, and its triangles.
    fn face(&mut self, group: u32, vertices: &[([f32; 3], [f32; 3])], triangles: &[[u32; 3]]) {
        self.faces += 1;
        let id = PickId::element(self.slot, ElementKind::Face, self.faces).encode();
        let first = self.mesh.positions.len() as u32;
        for (p, n) in vertices {
            self.mesh.positions.push(*p);
            self.mesh.normals.push(*n);
            self.mesh.pick_ids.push(id);
            self.mesh.groups.push(group);
        }
        for t in triangles {
            self.mesh.indices.extend(t.map(|k| first + k));
        }
    }

    fn edge(&mut self, points: &[[f32; 3]]) {
        self.edges += 1;
        let id = PickId::element(self.slot, ElementKind::Edge, self.edges).encode();
        for pair in points.windows(2) {
            self.mesh.edges.segments.push([pair[0], pair[1]]);
            self.mesh.edges.pick_ids.push(id);
        }
    }

    fn cuboid(&mut self, group: u32, lo: [f32; 3], hi: [f32; 3]) {
        let corner = |k: usize| {
            [
                if k & 1 == 0 { lo[0] } else { hi[0] },
                if k & 2 == 0 { lo[1] } else { hi[1] },
                if k & 4 == 0 { lo[2] } else { hi[2] },
            ]
        };
        let faces: [([f32; 3], [usize; 4]); 6] = [
            ([-1.0, 0.0, 0.0], [0, 4, 6, 2]),
            ([1.0, 0.0, 0.0], [1, 3, 7, 5]),
            ([0.0, -1.0, 0.0], [0, 1, 5, 4]),
            ([0.0, 1.0, 0.0], [2, 6, 7, 3]),
            ([0.0, 0.0, -1.0], [0, 2, 3, 1]),
            ([0.0, 0.0, 1.0], [4, 5, 7, 6]),
        ];
        for (normal, corners) in faces {
            let vs: Vec<_> = corners.iter().map(|k| (corner(*k), normal)).collect();
            self.face(group, &vs, &[[0, 1, 2], [0, 2, 3]]);
        }
        for (a, b) in [
            (0, 1),
            (2, 3),
            (4, 5),
            (6, 7),
            (0, 2),
            (1, 3),
            (4, 6),
            (5, 7),
            (0, 4),
            (1, 5),
            (2, 6),
            (3, 7),
        ] {
            self.edge(&[corner(a), corner(b)]);
        }
    }

    /// A round side and its top, standing on z.
    fn cylinder(&mut self, group: u32, at: [f32; 2], radius: f32, z: [f32; 2]) {
        const N: u32 = 64;
        let ring = |k: u32| {
            let a = k as f32 / N as f32 * std::f32::consts::TAU;
            (a.cos(), a.sin())
        };
        let mut side = vec![];
        let mut sides = vec![];
        for k in 0..=N {
            let (c, s) = ring(k);
            let n = [c, s, 0.0];
            side.push(([at[0] + radius * c, at[1] + radius * s, z[0]], n));
            side.push(([at[0] + radius * c, at[1] + radius * s, z[1]], n));
        }
        for k in 0..N {
            let i = 2 * k;
            sides.push([i, i + 2, i + 3]);
            sides.push([i, i + 3, i + 1]);
        }
        self.face(group, &side, &sides);
        let mut top = vec![([at[0], at[1], z[1]], [0.0, 0.0, 1.0])];
        let mut fan = vec![];
        for k in 0..=N {
            let (c, s) = ring(k);
            top.push((
                [at[0] + radius * c, at[1] + radius * s, z[1]],
                [0.0, 0.0, 1.0],
            ));
            if k < N {
                fan.push([0, k + 1, k + 2]);
            }
        }
        self.face(group, &top, &fan);
        let circle = |z: f32| -> Vec<[f32; 3]> {
            (0..=N)
                .map(|k| {
                    let (c, s) = ring(k);
                    [at[0] + radius * c, at[1] + radius * s, z]
                })
                .collect()
        };
        self.edge(&circle(z[0]));
        self.edge(&circle(z[1]));
    }

    /// A closed ring standing on z, in `n` flat sides.
    fn ring(&mut self, group: u32, radii: [f32; 2], z: [f32; 2], n: u32) {
        let at = |k: u32, r: f32, z: f32| {
            let a = k as f32 / n as f32 * std::f32::consts::TAU;
            ([r * a.cos(), r * a.sin(), z], [a.cos(), a.sin(), 0.0])
        };
        let strip = |from: &dyn Fn(u32) -> [([f32; 3], [f32; 3]); 2]| -> Vec<_> {
            (0..=n).flat_map(from).collect()
        };
        let out: Vec<[u32; 3]> = (0..n)
            .flat_map(|k| [[2 * k, 2 * k + 2, 2 * k + 3], [2 * k, 2 * k + 3, 2 * k + 1]])
            .collect();
        let turned: Vec<_> = out.iter().map(|t| [t[0], t[2], t[1]]).collect();
        let inward = |(p, n): ([f32; 3], [f32; 3])| (p, n.map(|v| -v));
        let flat = |(p, _): ([f32; 3], [f32; 3]), up: f32| (p, [0.0, 0.0, up]);
        let [inner, outer] = radii;
        self.face(
            group,
            &strip(&|k| [at(k, outer, z[0]), at(k, outer, z[1])]),
            &out,
        );
        self.face(
            group,
            &strip(&|k| [inward(at(k, inner, z[0])), inward(at(k, inner, z[1]))]),
            &turned,
        );
        for (z, up, sides) in [(z[1], 1.0, &out), (z[0], -1.0, &turned)] {
            let ring = strip(&|k| [flat(at(k, outer, z), up), flat(at(k, inner, z), up)]);
            self.face(group, &ring, sides);
        }
    }

    /// A dome: smooth curvature for materials and zebra to read.
    fn dome(&mut self, group: u32, at: [f32; 3], radius: f32) {
        const AROUND: u32 = 64;
        const UP: u32 = 24;
        let mut vs = vec![];
        let mut ts = vec![];
        for j in 0..=UP {
            let v = j as f32 / UP as f32 * std::f32::consts::FRAC_PI_2;
            for k in 0..=AROUND {
                let u = k as f32 / AROUND as f32 * std::f32::consts::TAU;
                let n = [v.cos() * u.cos(), v.cos() * u.sin(), v.sin()];
                vs.push((
                    [
                        at[0] + radius * n[0],
                        at[1] + radius * n[1],
                        at[2] + radius * n[2],
                    ],
                    n,
                ));
            }
        }
        let row = AROUND + 1;
        for j in 0..UP {
            for k in 0..AROUND {
                let (a, b) = (j * row + k, j * row + k + 1);
                let (c, d) = (a + row, b + row);
                ts.push([a, b, d]);
                ts.push([a, d, c]);
            }
        }
        self.face(group, &vs, &ts);
        let base: Vec<[f32; 3]> = (0..=AROUND)
            .map(|k| {
                let u = k as f32 / AROUND as f32 * std::f32::consts::TAU;
                [at[0] + radius * u.cos(), at[1] + radius * u.sin(), at[2]]
            })
            .collect();
        self.edge(&base);
    }

    fn object(self, name: &str, groups: usize) -> RenderObject {
        RenderObject {
            name: name.into(),
            slot: self.slot,
            visible: true,
            lit_as_body: false,
            painted: false,
            highlight: Default::default(),
            color: None,
            group_looks: vec![None; groups],
            face_looks: Vec::new(),
            group_solid: vec![true; groups],
            uncut: false,
            transform: Mat4::IDENTITY.to_cols_array_2d(),
            shared: None,
            mesh: self.mesh.into(),
            mesh_version: 1,
            pick_only: false,
            see_through: false,
            faint_edges: false,
        }
    }
}

/// The part every picture shows: a plate carrying a boss and a dome, three
/// bodies, so looks differ by body and curved faces read.
fn part(scene: &mut Scene) -> RenderObject {
    let slot = scene.slot_for(&ObjectName::from("Part"));
    let mut b = Builder::new(
        slot,
        [[-60.0, -40.0, 0.0], [60.0, 40.0, 46.0]],
        &["Plate", "Boss", "Dome"],
    );
    b.cuboid(0, [-60.0, -40.0, 0.0], [60.0, 40.0, 12.0]);
    b.cylinder(1, [-22.0, 0.0], 18.0, [12.0, 46.0]);
    b.dome(2, [28.0, 0.0, 12.0], 20.0);
    b.object("Part", 3)
}

/// A round wall of two solids that touch along a curved face, each with a mesh
/// of its own there: one's sides poke through the other's.
fn joined_wall(scene: &mut Scene) -> RenderObject {
    let slot = scene.slot_for(&ObjectName::from("Wall"));
    let bbox = [[-58.0, -58.0, 0.0], [58.0, 58.0, 50.0]];
    let mut b = Builder::new(slot, bbox, &["Inner", "Outer"]);
    b.ring(0, [30.0, 45.0], [0.0, 50.0], 48);
    b.ring(1, [45.0, 58.0], [0.0, 50.0], 37);
    b.object("Wall", 2)
}

/// A plain box, another object beside the part.
fn block(scene: &mut Scene, name: &str, lo: [f32; 3], hi: [f32; 3]) -> RenderObject {
    let slot = scene.slot_for(&ObjectName::from(name));
    let mut b = Builder::new(slot, [lo, hi], &[name]);
    b.cuboid(0, lo, hi);
    b.object(name, 1)
}

fn fitted(scene: &Scene) -> Camera {
    let [min, max] = scene.bounds().expect("something to draw");
    let v = |p: [f32; 3]| DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
    let mut c = Camera::default();
    c.set_view(StandardView::Isometric);
    c.fit(v(min), v(max));
    c
}

/// What a shot asks of the renderer besides its scene.
#[derive(Default)]
struct Ask {
    matcap: Option<Matcap>,
    environment: Option<Preset>,
    effects: Option<EffectsQuality>,
}

fn metal() -> LookParams {
    LookParams {
        color: [0.75, 0.76, 0.78],
        metallic: 1.0,
        roughness: 0.28,
        clear: 0.0,
        coat: 0.0,
        grain: None,
    }
}

fn paint() -> LookParams {
    LookParams {
        color: [0.62, 0.05, 0.04],
        metallic: 0.0,
        roughness: 0.4,
        clear: 0.0,
        coat: 1.0,
        grain: None,
    }
}

fn rubber() -> LookParams {
    LookParams {
        color: [0.03, 0.03, 0.035],
        metallic: 0.0,
        roughness: 0.85,
        clear: 0.0,
        coat: 0.0,
        grain: None,
    }
}

fn glass() -> LookParams {
    LookParams {
        color: [0.85, 0.92, 0.95],
        metallic: 0.0,
        roughness: 0.05,
        clear: 0.85,
        coat: 0.0,
        grain: None,
    }
}

fn medium() -> EffectsQuality {
    EffectsQuality {
        shadows: Quality::Medium,
        occlusion: Quality::Medium,
    }
}

/// A shot: what it shows, set up on the part. Each one's name is its file.
type Shot = (&'static str, fn(&mut Scene, &mut Camera, &mut Ask));

const SHOTS: &[Shot] = &[
    // how a body is drawn: the modelling look, its edges, the camera
    ("plain", |_, _, _| {}),
    ("no-edges", |s, _, _| s.hide_edges = true),
    ("perspective", |_, c, _| {
        c.projection = Projection::Perspective { fov_deg: 35.0 };
    }),
    ("from-the-front", |s, c, _| {
        let [min, max] = s.bounds().expect("the part");
        let v = |p: [f32; 3]| DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
        c.set_view(camera::StandardView::Front);
        c.fit(v(min), v(max));
    }),
    // what shows: hidden, moved, an instance of the same mesh
    ("hidden", |s, c, _| {
        let mut other = block(s, "Hidden", [70.0, -40.0, 0.0], [110.0, 40.0, 50.0]);
        other.visible = false;
        s.objects.push(other);
        let _ = c;
    }),
    ("placed", |s, c, _| {
        let moved = Mat4::from_translation(Vec3::new(170.0, 0.0, 0.0))
            * Mat4::from_rotation_z(0.6)
            * Mat4::from_scale(Vec3::splat(0.75));
        s.objects[0].shared = Some(("part".into(), 1));
        let mut twin = s.objects[0].clone();
        twin.name = "Part<2>".into();
        twin.slot = s.slot_for(&ObjectName::from("Part<2>"));
        twin.transform = moved.to_cols_array_2d();
        s.objects.push(twin);
        c.fit(DVec3::new(-70.0, -70.0, 0.0), DVec3::new(240.0, 70.0, 46.0));
    }),
    // what lights: picks, hovers, what a tool makes, each highlight
    ("picks", |s, _, _| {
        let slot = s.objects[0].slot;
        let id = |kind, n| PickId::element(slot, kind, n).encode();
        s.selected = vec![id(ElementKind::Face, 6), id(ElementKind::Edge, 13)];
        s.preselected = Some(id(ElementKind::Face, 8));
        s.preselected_also = Some(id(ElementKind::Edge, 14));
        s.created = vec![id(ElementKind::Face, 9)];
    }),
    ("highlights", |s, c, _| {
        s.objects.clear();
        let kinds = [
            ("None", Highlight::None),
            ("Preselected", Highlight::Preselected),
            ("RolledBack", Highlight::RolledBack),
            ("Error", Highlight::Error),
            ("Preview", Highlight::Preview),
            ("Ghost", Highlight::Ghost),
            ("Removed", Highlight::Removed),
        ];
        for (k, (name, h)) in kinds.into_iter().enumerate() {
            let (row, col) = ((k / 4) as f32, (k % 4) as f32);
            let at = [col * 40.0, row * 40.0];
            let lo = [at[0], at[1], 0.0];
            let hi = [at[0] + 30.0, at[1] + 30.0, 30.0];
            let mut o = block(s, name, lo, hi);
            o.highlight = h;
            s.objects.push(o);
        }
        c.fit(DVec3::new(0.0, 0.0, 0.0), DVec3::new(150.0, 70.0, 30.0));
    }),
    // the Render look: each body in its material, one clear
    ("materials", |s, _, _| {
        s.shading = Shading::Materials;
        s.objects[0].group_looks = vec![Some(metal()), Some(paint()), Some(rubber())];
    }),
    ("clear", |s, _, _| {
        s.shading = Shading::Materials;
        s.objects[0].group_looks = vec![Some(glass()), Some(paint()), Some(metal())];
    }),
    ("environment", |s, _, a| {
        s.shading = Shading::Materials;
        s.objects[0].group_looks = vec![Some(metal()), Some(paint()), Some(metal())];
        a.environment = Some(Preset::Loft);
    }),
    // the modelling looks and the surfacing and moulding checks
    ("matcap-clay", |s, _, a| {
        s.shading = Shading::Matcap;
        a.matcap = Some(Matcap::Clay);
    }),
    ("matcap-graphite", |s, _, a| {
        s.shading = Shading::Matcap;
        a.matcap = Some(Matcap::Graphite);
    }),
    ("zebra", |s, _, _| s.shading = Shading::Zebra),
    ("draft", |s, _, _| {
        s.draft = Some(DraftAnalysis {
            pull: [0.0, 0.0, 1.0],
            angle: 2.0,
        });
    }),
    ("section", |s, _, _| {
        s.section = Some(SectionPlane {
            origin: [0.0, 0.0, 0.0],
            normal: [0.0, -1.0, 0.0],
        });
    }),
    // the cut is whole where two solids touch along a curved face, with AO too
    ("section-joined", |s, c, a| {
        s.objects.clear();
        let wall = joined_wall(s);
        s.objects.push(wall);
        *c = fitted(s);
        s.section = Some(SectionPlane {
            origin: [0.0, 0.0, 0.0],
            normal: [0.0, -1.0, 0.0],
        });
        s.occlusion = true;
        a.effects = Some(medium());
    }),
    // shadows and ambient occlusion, on the ground and off it
    ("shadows", |s, _, a| {
        s.shadows = true;
        s.ground = true;
        a.effects = Some(medium());
    }),
    ("occlusion", |s, _, a| {
        s.occlusion = true;
        a.effects = Some(medium());
    }),
    ("materials-shadows", |s, _, a| {
        s.shading = Shading::Materials;
        s.objects[0].group_looks = vec![Some(metal()), Some(paint()), Some(rubber())];
        s.shadows = true;
        s.occlusion = true;
        s.ground = true;
        a.effects = Some(medium());
    }),
    // what the view draws besides bodies: lines each way, a fill, a study's
    // colours
    ("overlays", |s, _, _| {
        let red = Rgba::rgb(0.8, 0.1, 0.1);
        let blue = Rgba::rgb(0.1, 0.2, 0.8);
        let green = Rgba::rgb(0.1, 0.6, 0.2);
        let mut through = LineSet::new(2.5);
        through.push([-70.0, -20.0, 30.0], [70.0, -20.0, 30.0], red);
        through.push([-70.0, 20.0, 6.0], [70.0, 20.0, 6.0], red);
        let mut over = LineSet::new(2.5);
        over.on_top = true;
        over.push([-70.0, 0.0, 6.0], [70.0, 0.0, 6.0], blue);
        let mut tube = LineSet::new(4.0);
        tube.tube = true;
        tube.push([-60.0, -40.0, 60.0], [60.0, 40.0, 60.0], green);
        s.overlays.extend([through, over, tube]);
        s.fills.push(FillSet {
            triangles: vec![[[-60.0, 42.0, 0.0], [60.0, 42.0, 0.0], [0.0, 42.0, 50.0]]],
            color: Rgba::new(0.2, 0.6, 0.9, 0.5),
            on_top: false,
        });
    }),
    ("study-colours", |s, _, _| {
        s.hide_edges = true;
        const N: u32 = 24;
        let (mut positions, mut colors, mut indices) = (vec![], vec![], vec![]);
        for j in 0..=N {
            for k in 0..=N {
                let (u, v) = (k as f32 / N as f32, j as f32 / N as f32);
                positions.push([-60.0 + 120.0 * u, -40.0 + 80.0 * v, 12.02]);
                colors.push(Rgba::rgb(u, 1.0 - (2.0 * u - 1.0).abs(), v));
            }
        }
        for j in 0..N {
            for k in 0..N {
                let (a, b) = (j * (N + 1) + k, j * (N + 1) + k + 1);
                indices.extend([a, b, b + N + 1, a, b + N + 1, a + N + 1]);
            }
        }
        let normals = DataSurface::smooth_normals(&positions, &indices);
        s.data.push(DataSurface {
            key: "pressure".into(),
            version: 1,
            positions,
            normals,
            colors,
            indices,
        });
    }),
];

/// One frame, read back, as RGBA rows.
struct Target {
    device: wgpu::Device,
    queue: wgpu::Queue,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

impl Target {
    fn read(&self) -> Vec<u8> {
        let row = SIZE * 4;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pictures-readback"),
            size: (row * SIZE) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let extent = wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        };
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(SIZE),
                },
            },
            extent,
        );
        self.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.map_async(wgpu::MapMode::Read, .., move |r| {
            let _ = tx.send(r);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("the frame");
        rx.recv().expect("the frame").expect("mapped");
        let pixels = buffer.get_mapped_range(..).to_vec();
        // opaque: what shows is the colour, and a picture reads as it looks
        pixels
            .chunks_exact(4)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect()
    }
}

fn accepted_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pictures")
}

fn out_dir() -> PathBuf {
    // past the crate's own folder: the workspace's target, whichever checkout
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/render")
}

/// Which shots this run makes the accepted ones: `CAD_RENDER_ACCEPT`,
/// `all` or names, comma-separated.
fn accepting(name: &str) -> bool {
    std::env::var("CAD_RENDER_ACCEPT").is_ok_and(|v| v == "all" || v.split(',').any(|n| n == name))
}

/// How many pixels differ past [`TOLERANCE`], and those pixels in magenta on
/// a faint copy of `b`.
fn compare(a: &[u8], b: &[u8]) -> (usize, Vec<u8>) {
    let mut n = 0;
    let mut marks = Vec::with_capacity(b.len());
    for (p, q) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
        let differs = (0..3).any(|i| p[i].abs_diff(q[i]) > TOLERANCE);
        if differs {
            n += 1;
            marks.extend_from_slice(&[255, 0, 255, 255]);
        } else {
            marks.extend(q[..3].iter().map(|v| 180 + v / 4));
            marks.push(255);
        }
    }
    (n, marks)
}

/// Pictures in a row, with a gap: what the eye compares.
fn side_by_side(pictures: &[&[u8]]) -> image::RgbaImage {
    let gap = 8;
    let w = pictures.len() as u32 * (SIZE + gap) - gap;
    let mut sheet = image::RgbaImage::from_pixel(w, SIZE, image::Rgba([255, 255, 255, 255]));
    for (k, px) in pictures.iter().enumerate() {
        let x0 = k as u32 * (SIZE + gap);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let i = ((y * SIZE + x) * 4) as usize;
                sheet.put_pixel(x0 + x, y, image::Rgba([px[i], px[i + 1], px[i + 2], 255]));
            }
        }
    }
    sheet
}

/// Every shot, smaller, row by row in [`SHOTS`]' order.
fn contact_sheet(shots: &[(&str, Vec<u8>)]) -> image::RgbaImage {
    const ACROSS: u32 = 6;
    const STEP: u32 = 2;
    let cell = SIZE / STEP + 6;
    let rows = (shots.len() as u32).div_ceil(ACROSS);
    let mut sheet = image::RgbaImage::from_pixel(
        ACROSS * cell,
        rows * cell,
        image::Rgba([255, 255, 255, 255]),
    );
    for (k, (_, px)) in shots.iter().enumerate() {
        let (cx, cy) = (k as u32 % ACROSS * cell, k as u32 / ACROSS * cell);
        for y in 0..SIZE / STEP {
            for x in 0..SIZE / STEP {
                let i = (((y * STEP) * SIZE + x * STEP) * 4) as usize;
                sheet.put_pixel(
                    cx + x,
                    cy + y,
                    image::Rgba([px[i], px[i + 1], px[i + 2], 255]),
                );
            }
        }
    }
    sheet
}

fn save(path: &Path, rgba: &[u8]) {
    image::save_buffer(path, rgba, SIZE, SIZE, image::ColorType::Rgba8)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
}

/// A frame to draw into, and whether its pictures are compared with the
/// accepted ones (Metal's); none where there is no GPU, the test passing,
/// saying so, as `scene_gpu` does.
fn target() -> Option<(Target, bool)> {
    let instance = wgpu::Instance::default();
    let adapter = match block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
    {
        Ok(a) => a,
        Err(e) => {
            eprintln!("pictures: no wgpu adapter ({e}); skipping");
            return None;
        }
    };
    let compared = adapter.get_info().backend == wgpu::Backend::Metal;
    let (device, queue) = match block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
    {
        Ok(pair) => pair,
        Err(e) => {
            eprintln!("pictures: no wgpu device ({e}); skipping");
            return None;
        }
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("pictures-target"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let target = Target {
        device,
        queue,
        texture,
        view,
    };
    Some((target, compared))
}

/// `scene` seen by `camera` with what `ask` asks, read back: by a renderer
/// of its own, so no picture hangs on the one before.
fn draw(target: &Target, theme: &Theme, scene: &Scene, camera: &Camera, ask: &Ask) -> Vec<u8> {
    let mut renderer = Renderer::new(
        target.device.clone(),
        target.queue.clone(),
        RendererConfig {
            color_format: FORMAT,
        },
    );
    if let Some(m) = ask.matcap {
        renderer.set_matcap(m as u64, &m.image(256), 256);
    }
    if let Some(q) = ask.effects {
        renderer.set_quality(q);
    }
    if let Some(e) = ask.environment {
        renderer.set_environment(Some(1), || e.prepare().ok());
    }
    renderer.render(&target.view, SIZE, SIZE, 1.0, scene, camera, theme);
    target.read()
}

#[test]
fn every_look_draws_as_accepted() {
    let Some((target, compared)) = target() else {
        return;
    };
    if !compared {
        eprintln!("pictures: drawn and not compared: accepted on Metal, this is not");
    }
    let theme = palette();
    let out = out_dir();
    std::fs::create_dir_all(&out).expect("target/render");
    let mut drawn: Vec<(&str, Vec<u8>)> = vec![];
    let mut wrong: Vec<String> = vec![];
    for (name, set_up) in SHOTS {
        let mut scene = Scene::new();
        let object = part(&mut scene);
        scene.objects.push(object);
        let mut camera = fitted(&scene);
        let mut ask = Ask::default();
        set_up(&mut scene, &mut camera, &mut ask);
        let pixels = draw(&target, &theme, &scene, &camera, &ask);

        let accepted = accepted_dir().join(format!("{name}.png"));
        if accepting(name) {
            std::fs::create_dir_all(accepted_dir()).expect("tests/pictures");
            save(&accepted, &pixels);
        } else if compared {
            match image::open(&accepted) {
                Err(_) => wrong.push(format!("{name}: nothing accepted yet")),
                Ok(old) => {
                    let old = old.to_rgba8();
                    let (count, marks) = compare(old.as_raw(), &pixels);
                    if count > MAX_PIXELS {
                        side_by_side(&[old.as_raw(), &pixels, &marks])
                            .save(out.join(format!("{name}.png")))
                            .expect("a picture of the change");
                        wrong.push(format!("{name}: {count} pixels"));
                    } else {
                        let _ = std::fs::remove_file(out.join(format!("{name}.png")));
                    }
                }
            }
        }
        drawn.push((name, pixels));
    }
    contact_sheet(&drawn)
        .save(out.join("all.png"))
        .expect("the contact sheet");
    // a picture no shot makes any more is one to delete
    for e in std::fs::read_dir(accepted_dir())
        .into_iter()
        .flatten()
        .flatten()
    {
        let p = e.path();
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        if p.extension().is_some_and(|x| x == "png") && !SHOTS.iter().any(|(n, _)| *n == stem) {
            wrong.push(format!("{stem}: no shot makes it any more"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} pictures changed (accepted | this run | what changed, in target/render/<name>.png; \
         make render-accept takes them once they look right):\n  {}",
        wrong.len(),
        SHOTS.len(),
        wrong.join("\n  ")
    );
}

/// `triangles` each wound to agree with its corners' normals, as the
/// engine's meshes are.
fn wound(vertices: &[([f32; 3], [f32; 3])], triangles: Vec<[u32; 3]>) -> Vec<[u32; 3]> {
    let v = |k: u32| Vec3::from(vertices[k as usize].0);
    let n = |k: u32| Vec3::from(vertices[k as usize].1);
    triangles
        .into_iter()
        .map(|[a, b, c]| {
            let winding = (v(b) - v(a)).cross(v(c) - v(a));
            if winding.dot(n(a) + n(b) + n(c)) < 0.0 {
                [a, c, b]
            } else {
                [a, b, c]
            }
        })
        .collect()
}

/// Two open surface bodies, their normals facing `out` or in: an arch along
/// y (half a tube, all of it at a grazing angle seen end-on) and a bowl
/// opening up (its inside seen from above).
fn surfaces(scene: &mut Scene, out: bool) -> RenderObject {
    use std::f32::consts::{FRAC_PI_2, PI, TAU};
    let slot = scene.slot_for(&ObjectName::from("Surfaces"));
    let mut b = Builder::new(
        slot,
        [[-65.0, -60.0, -30.0], [65.0, 60.0, 30.0]],
        &["Arch", "Bowl"],
    );
    let sign = if out { 1.0 } else { -1.0 };
    const N: u32 = 48;
    let mut vs = vec![];
    let mut ts = vec![];
    for k in 0..=N {
        let a = k as f32 / N as f32 * PI;
        for y in [-60.0, 60.0] {
            let n = [sign * a.cos(), 0.0, sign * a.sin()];
            vs.push(([-35.0 + 30.0 * a.cos(), y, 30.0 * a.sin()], n));
        }
        if k < N {
            let i = 2 * k;
            ts.extend([[i, i + 2, i + 3], [i, i + 3, i + 1]]);
        }
    }
    b.face(0, &vs, &wound(&vs, ts));
    let (mut vs, mut ts) = (vec![], vec![]);
    const DOWN: u32 = 16;
    for j in 0..=DOWN {
        let d = j as f32 / DOWN as f32 * FRAC_PI_2;
        for k in 0..=N {
            let u = k as f32 / N as f32 * TAU;
            let o = Vec3::new(d.cos() * u.cos(), d.cos() * u.sin(), -d.sin());
            let p = Vec3::new(35.0, 0.0, 0.0) + 30.0 * o;
            vs.push((p.into(), (sign * o).into()));
            if j < DOWN && k < N {
                let (a, c) = (j * (N + 1) + k, (j + 1) * (N + 1) + k);
                ts.extend([[a, a + 1, c + 1], [a, c + 1, c]]);
            }
        }
    }
    b.face(1, &vs, &wound(&vs, ts));
    let mut o = b.object("Surfaces", 2);
    o.group_solid = vec![false; 2];
    o
}

/// A surface body has no inside: the side of it seen is lit as its own,
/// whichever way its normals face. Its normals and winding turned over, it
/// draws the same in every look and from every side, end-on above all,
/// where a surface whose normals faced away was lit with them mirrored in
/// the screen plane, upside down: one of a mirrored pair, from every side.
#[test]
fn a_surface_draws_alike_whichever_way_its_normals_face() {
    let Some((target, _)) = target() else {
        return;
    };
    let theme = palette();
    let out = out_dir();
    std::fs::create_dir_all(&out).expect("target/render");
    type Look = (&'static str, fn(&mut Scene, &mut Ask));
    let looks: &[Look] = &[
        ("plain", |_, _| {}),
        ("materials", |s, _| s.shading = Shading::Materials),
        ("environment", |s, a| {
            s.shading = Shading::Materials;
            a.environment = Some(Preset::Loft);
        }),
        ("matcap", |s, a| {
            s.shading = Shading::Matcap;
            a.matcap = Some(Matcap::Clay);
        }),
        ("zebra", |s, _| s.shading = Shading::Zebra),
        ("effects", |s, a| {
            s.shading = Shading::Materials;
            s.shadows = true;
            s.occlusion = true;
            s.ground = true;
            a.effects = Some(medium());
        }),
    ];
    // a view's name and how it turns the camera
    type View = (&'static str, fn(&Camera) -> Camera);
    let views: &[View] = &[
        ("end-on", |c| *c),
        ("near-end-on", |c| c.turned(0.25, 0.15, 0.0)),
        ("isometric", |c| {
            let mut c = *c;
            c.set_view(StandardView::Isometric);
            c
        }),
    ];
    let mut wrong = vec![];
    for (look, set_up) in looks {
        let scene_of = |out: bool| {
            let mut scene = Scene::new();
            let mut o = surfaces(&mut scene, out);
            o.group_looks = vec![Some(paint()), Some(metal())];
            scene.objects.push(o);
            let mut ask = Ask::default();
            set_up(&mut scene, &mut ask);
            (scene, ask)
        };
        let (outward, ask) = scene_of(true);
        let (inward, _) = scene_of(false);
        for (view, turn) in views {
            let mut camera = Camera::default();
            camera.set_view(StandardView::Front);
            let mut camera = turn(&camera);
            let [min, max] = outward.bounds().expect("the surfaces");
            let v = |p: [f32; 3]| DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
            camera.fit(v(min), v(max));
            let a = draw(&target, &theme, &outward, &camera, &ask);
            let b = draw(&target, &theme, &inward, &camera, &ask);
            let (count, marks) = compare(&a, &b);
            let name = format!("turned-over-{look}-{view}");
            if count > MAX_PIXELS {
                side_by_side(&[&a, &b, &marks])
                    .save(out.join(format!("{name}.png")))
                    .expect("a picture of the difference");
                wrong.push(format!("{look}, {view}: {count} pixels"));
            } else {
                let _ = std::fs::remove_file(out.join(format!("{name}.png")));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "turned over, the surfaces drew otherwise (facing out | in | what differs, in \
         target/render/turned-over-<look>-<view>.png):\n  {}",
        wrong.join("\n  ")
    );
}

/// What keeps a theme out of these pictures stays true as the renderer grows.
#[test]
fn the_palette_holds_every_colour_the_renderer_reads() {
    let sources = [
        include_str!("../src/renderer.rs"),
        include_str!("../src/scene.rs"),
        include_str!("../src/effects.rs"),
        include_str!("../src/looks.rs"),
        include_str!("../src/refine.rs"),
        include_str!("../src/environment.rs"),
    ];
    for text in sources {
        for (at, _) in text.match_indices(".cad.") {
            let token: String = text[at + 5..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            assert!(
                FROZEN.contains(&token.as_str()),
                "the renderer reads theme.cad.{token}: fix it in `palette!`, or a theme's \
                 change fails these pictures"
            );
        }
    }
}
