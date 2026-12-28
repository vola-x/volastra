//! Shapes to show a material on: a sphere, a cube and a rounded
//! pyramid, each about the origin and as big as the others in a view, so one can
//! take another's place under the same camera.

use crate::camera::{Camera, Projection, StandardView};
use crate::looks::LookParams;
use crate::pick::PickId;
use crate::scene::{LineSet, MeshData, Scene, Shading};
use cad_core::ids::{ElementKind, ObjectName};
use glam::{DVec3, Vec3};

/// How far each reaches from the origin, about, in mm.
pub const REACH: f32 = 54.0;
/// Steps round a quarter of a round.
const STEPS: usize = 12;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Sample {
    #[default]
    Sphere,
    Cube,
    Pyramid,
}

impl Sample {
    pub const ALL: [Sample; 3] = [Sample::Sphere, Sample::Cube, Sample::Pyramid];

    /// As a command names it.
    pub fn word(self) -> &'static str {
        match self {
            Sample::Sphere => "sphere",
            Sample::Cube => "cube",
            Sample::Pyramid => "pyramid",
        }
    }

    pub fn parse(word: &str) -> Option<Sample> {
        Sample::ALL.into_iter().find(|s| s.word() == word)
    }

    /// A scene of it alone, in `look`.
    pub fn scene(self, look: LookParams) -> Scene {
        let mut scene = Scene::new();
        let object = scene.upsert_mesh(&ObjectName::from("sample"), self.mesh());
        object.group_looks = vec![Some(look)];
        object.group_solid = vec![true];
        scene.shading = Shading::Materials;
        scene.hide_edges = true;
        scene
    }

    fn mesh(self) -> MeshData {
        let mut b = Builder::default();
        match self {
            Sample::Sphere => b.sphere(REACH * 0.9),
            Sample::Cube => {
                // its edges broken, as a real one's are: they catch the light
                let (r, h) = (1.2, REACH / 3f32.sqrt());
                let k = h - r;
                let at = |i: usize| {
                    let s = |bit: usize| if i >> bit & 1 == 1 { k } else { -k };
                    Vec3::new(s(0), s(1), s(2))
                };
                let points: Vec<Vec3> = (0..8).map(at).collect();
                let faces: [&[usize]; 6] = [
                    &[0, 2, 3, 1],
                    &[4, 5, 7, 6],
                    &[0, 1, 5, 4],
                    &[2, 6, 7, 3],
                    &[0, 4, 6, 2],
                    &[1, 3, 7, 5],
                ];
                b.rounded(&points, &faces, r);
            }
            Sample::Pyramid => {
                let (r, half, low, high) = (9.0, 33.0, -25.0, 34.0);
                let points = [
                    Vec3::new(-half, -half, low),
                    Vec3::new(half, -half, low),
                    Vec3::new(half, half, low),
                    Vec3::new(-half, half, low),
                    Vec3::new(0.0, 0.0, high),
                ];
                let faces: [&[usize]; 5] = [
                    &[0, 3, 2, 1],
                    &[0, 1, 4],
                    &[1, 2, 4],
                    &[2, 3, 4],
                    &[3, 0, 4],
                ];
                b.rounded(&points, &faces, r);
            }
        }
        b.mesh()
    }
}

/// A camera that shows any of them whole, from above and to one side.
pub fn camera() -> Camera {
    let mut c = Camera {
        projection: Projection::Perspective { fov_deg: 28.0 },
        ..Camera::default()
    };
    c.set_view(StandardView::Isometric);
    c.pitch = 24f64.to_radians();
    let half = DVec3::splat(f64::from(REACH) / 3f64.sqrt());
    c.fit(-half, half);
    c
}

#[derive(Default)]
struct Builder {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    indices: Vec<u32>,
}

impl Builder {
    fn point(&mut self, p: Vec3, n: Vec3) -> u32 {
        self.positions.push(p.to_array());
        self.normals.push(n.to_array());
        self.positions.len() as u32 - 1
    }

    /// A triangle, whichever way round it is given, facing as its points do.
    fn triangle(&mut self, t: [u32; 3]) {
        let v = |list: &[[f32; 3]], i: u32| Vec3::from(list[i as usize]);
        let [a, b, c] = t.map(|i| v(&self.positions, i));
        let out = t.iter().map(|&i| v(&self.normals, i)).sum::<Vec3>();
        let face = (b - a).cross(c - a);
        // a round's strip comes to a point where two sides meet
        if face.length_squared() < 1e-9 {
            return;
        }
        match face.dot(out) < 0.0 {
            true => self.indices.extend([t[0], t[2], t[1]]),
            false => self.indices.extend(t),
        }
    }

    fn sphere(&mut self, r: f32) {
        let (rings, sides) = (STEPS * 4, STEPS * 8);
        let mut rows = vec![];
        for i in 0..=rings {
            let up = std::f32::consts::PI * i as f32 / rings as f32;
            let row: Vec<u32> = (0..=sides)
                .map(|j| {
                    let round = std::f32::consts::TAU * j as f32 / sides as f32;
                    let n = Vec3::new(up.sin() * round.cos(), up.sin() * round.sin(), up.cos());
                    self.point(n * r, n)
                })
                .collect();
            rows.push(row);
        }
        for pair in rows.windows(2) {
            self.strip(&pair[0], &pair[1]);
        }
    }

    fn strip(&mut self, a: &[u32], b: &[u32]) {
        for (a, b) in a.windows(2).zip(b.windows(2)) {
            self.triangle([a[0], a[1], b[1]]);
            self.triangle([a[0], b[1], b[0]]);
        }
    }

    /// The solid of `points` and `faces`, convex, each face in order round it,
    /// grown by a ball of radius `r`: its faces moved out, a round along each
    /// edge and part of the ball at each corner.
    fn rounded(&mut self, points: &[Vec3], faces: &[&[usize]], r: f32) {
        let centre = points.iter().sum::<Vec3>() / points.len() as f32;
        let normals: Vec<Vec3> = faces
            .iter()
            .map(|f| {
                let [a, b, c] = [points[f[0]], points[f[1]], points[f[2]]];
                let n = (b - a).cross(c - a).normalize();
                if n.dot(a - centre) < 0.0 { -n } else { n }
            })
            .collect();
        for (f, &n) in faces.iter().zip(&normals) {
            let ids: Vec<u32> = f
                .iter()
                .map(|&i| self.point(points[i] + n * r, n))
                .collect();
            for k in 1..ids.len() - 1 {
                self.triangle([ids[0], ids[k], ids[k + 1]]);
            }
        }
        // from one normal to another, evenly enough, the same for an edge's
        // round and the corners at its ends, so they meet
        let between = |a: Vec3, b: Vec3, i: usize| a.lerp(b, i as f32 / STEPS as f32).normalize();
        let sides = |f: &[usize]| -> Vec<(usize, usize)> {
            (0..f.len()).map(|k| (f[k], f[(k + 1) % f.len()])).collect()
        };
        for (i, f) in faces.iter().enumerate() {
            for (j, g) in faces.iter().enumerate().skip(i + 1) {
                let shared = sides(f)
                    .into_iter()
                    .find(|&(a, b)| sides(g).iter().any(|&s| s == (a, b) || s == (b, a)));
                let Some((a, b)) = shared else { continue };
                let mut row = |p: Vec3| -> Vec<u32> {
                    (0..=STEPS)
                        .map(|k| {
                            let n = between(normals[i], normals[j], k);
                            self.point(p + n * r, n)
                        })
                        .collect()
                };
                let (a, b) = (row(points[a]), row(points[b]));
                self.strip(&a, &b);
            }
        }
        for (v, &p) in points.iter().enumerate() {
            // the faces at it, in order round it
            let mut round: Vec<usize> = vec![];
            let meets = |a: usize, b: usize| {
                sides(faces[a]).iter().any(|&(x, y)| {
                    (x == v || y == v)
                        && sides(faces[b]).iter().any(|&s| s == (x, y) || s == (y, x))
                })
            };
            let at: Vec<usize> = (0..faces.len())
                .filter(|&i| faces[i].contains(&v))
                .collect();
            round.extend(at.first());
            while let Some(&next) = round
                .last()
                .and_then(|&l| at.iter().find(|&&i| !round.contains(&i) && meets(l, i)))
            {
                round.push(next);
            }
            let top = round.iter().map(|&i| normals[i]).sum::<Vec3>().normalize();
            for k in 0..round.len() {
                let (a, b) = (normals[round[k]], normals[round[(k + 1) % round.len()]]);
                // rows from the middle out to the round's edge
                let mut last = vec![self.point(p + top * r, top)];
                for i in 1..=STEPS {
                    let row: Vec<u32> = (0..=i)
                        .map(|j| {
                            let rim = a.lerp(b, j as f32 / i as f32);
                            let n = match i == STEPS {
                                true => between(a, b, j),
                                false => top.lerp(rim, i as f32 / STEPS as f32).normalize(),
                            };
                            self.point(p + n * r, n)
                        })
                        .collect();
                    for j in 0..i {
                        self.triangle([last[j], row[j], row[j + 1]]);
                        if j + 1 < i {
                            self.triangle([last[j], row[j + 1], last[j + 1]]);
                        }
                    }
                    last = row;
                }
            }
        }
    }

    fn mesh(self) -> MeshData {
        let n = self.positions.len();
        let far = |f: fn(f32, f32) -> f32, from: f32| {
            self.positions.iter().fold([from; 3], |b, p| {
                [f(b[0], p[0]), f(b[1], p[1]), f(b[2], p[2])]
            })
        };
        let bbox = [far(f32::min, f32::MAX), far(f32::max, f32::MIN)];
        MeshData {
            pick_ids: vec![PickId::element(0, ElementKind::Face, 1).encode(); n].into(),
            groups: vec![0; n].into(),
            group_bodies: vec![Some(ObjectName::from("sample"))],
            positions: self.positions.into(),
            normals: self.normals.into(),
            indices: self.indices,
            edges: LineSet::new(1.0),
            vertices: vec![],
            bbox,
            ray_index: Default::default(),
            face_boxes: Default::default(),
            grain: Default::default(),
            batches: Vec::new(),
        }
    }
}
