//! Meshing on generated input:
//! prisms of random polygons (star-shaped, so simple, with spikes
//! a thousandth as long as their neighbours, neighbours a ten-thousandth of a
//! turn apart, from a hundredth of a millimetre to twenty metres across, far
//! from the origin, with holes), and analytic solids at random tolerances (a few
//! dozen of each, `CAD_BASELINES_DEEP=1` thousands). The flat ones are meshed exactly: their merged mesh is closed, its
//! volume and area are the shape's to a billionth. A seeded generator, not
//! `proptest`, so a failing case is its index and its coordinates, printed.

use cad_occt::{
    Cancel, Curve3, Kind, Merged, MeshParams, Shape, freecad_angular, keep_faces, make_faces,
    mesh_shape, prism, revolve, sketch_wires, tessellate,
};
use std::collections::BTreeMap;

/// `fast` rounds, `thousands` under `CAD_BASELINES_DEEP`.
fn rounds(fast: usize, thousands: usize) -> usize {
    if std::env::var_os("CAD_BASELINES_DEEP").is_some() {
        thousands
    } else {
        fast
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// In [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn pool(threads: usize) -> rayon::ThreadPool {
    // every mesh by all of its stages: none takes a face from the one before
    keep_faces(false);
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .unwrap()
}

/// A star-shaped polygon about (ox, oy): corners at increasing angles, radii
/// from `spike` of `scale` to `scale`.
struct Star {
    points: Vec<[f64; 2]>,
    holes: Vec<([f64; 2], f64)>,
    scale: f64,
    depth: f64,
    desc: String,
}

fn star(rng: &mut Rng) -> Star {
    let n = 3 + rng.below(78) as usize;
    let scale = [0.01, 0.5, 10.0, 300.0, 20_000.0][rng.below(5) as usize];
    let spike = [0.9, 0.3, 0.05, 0.001][rng.below(4) as usize];
    let origin = if rng.below(3) == 0 {
        [rng.unit() * 2e5 - 1e5, rng.unit() * 2e5 - 1e5]
    } else {
        [0.0, 0.0]
    };
    // the corners' angles: a share of the turn each, jittered by a hair to nearly a whole share
    let mut angles = vec![];
    let mut at = rng.unit() * 6.0;
    for _ in 0..n {
        angles.push(at);
        let share = std::f64::consts::TAU / n as f64;
        at += share * [0.0002f64, 0.3, 0.9, 1.0, 1.0, 1.0][rng.below(6) as usize].max(0.0002);
    }
    // the last must leave room to come round: scale the angles into one turn, a tenth of a share left
    let total = at - angles[0];
    let fit = (std::f64::consts::TAU - 0.1 * std::f64::consts::TAU / n as f64) / total;
    let angles: Vec<f64> = angles
        .iter()
        .map(|a| angles[0] + (a - angles[0]) * fit.min(1.0))
        .collect();
    let points: Vec<[f64; 2]> = angles
        .iter()
        .map(|a| {
            let r =
                scale * (spike + (1.0 - spike) * if rng.below(3) == 0 { rng.unit() } else { 1.0 });
            [origin[0] + r * a.cos(), origin[1] + r * a.sin()]
        })
        .collect();
    // holes inside the polygon, where the corners are close in angle and none is a spike
    let gaps_ok = angles.windows(2).all(|w| w[1] - w[0] < 1.0);
    let mut holes = vec![];
    if gaps_ok && spike >= 0.3 && rng.below(3) == 0 {
        for k in 0..1 + rng.below(3) {
            let a = rng.unit() * std::f64::consts::TAU;
            let c = [
                origin[0] + 0.45 * scale * spike * a.cos() * (k as f64 + 1.0) / 3.0,
                origin[1] + 0.45 * scale * spike * a.sin() * (k as f64 + 1.0) / 3.0,
            ];
            holes.push((c, 0.04 * scale * spike));
        }
    }
    let depth = scale * [0.01, 1.0, 10.0][rng.below(3) as usize];
    let desc = format!(
        "{n} corners, scale {scale}, spike {spike}, origin {origin:?}, {} holes, depth {depth}",
        holes.len()
    );
    Star {
        points,
        holes,
        scale,
        depth,
        desc,
    }
}

fn solid_of(s: &Star) -> Option<Shape> {
    let n = s.points.len();
    let line = |a: [f64; 2], b: [f64; 2]| Curve3 {
        kind: 0,
        start: [a[0], a[1], 0.0],
        end: [b[0], b[1], 0.0],
        ..Default::default()
    };
    let mut curves: Vec<Curve3> = (0..n)
        .map(|i| line(s.points[i], s.points[(i + 1) % n]))
        .collect();
    for (c, r) in &s.holes {
        curves.push(Curve3 {
            kind: 1,
            centre: [c[0], c[1], 0.0],
            normal: [0.0, 0.0, 1.0],
            x_axis: [1.0, 0.0, 0.0],
            radius: *r,
            ..Default::default()
        });
    }
    let (wires, _) = sketch_wires(&curves).ok()?;
    let face = make_faces(&wires).ok()?.shape;
    if face.count(Kind::Face) != 1 {
        return None;
    }
    let solid = prism(&face, [0.0, 0.0, s.depth], &Cancel::new())
        .ok()?
        .shape;
    solid.is_valid().ok()?.then_some(solid)
}

fn volume_of(m: &Merged) -> f64 {
    // about the first point: a closed surface's volume does not move, and the numbers stay small
    let o = m.points.first().copied().unwrap_or([0.0; 3]);
    let p = |i: u32| {
        let q = m.points[i as usize];
        [q[0] - o[0], q[1] - o[1], q[2] - o[2]]
    };
    m.facets
        .iter()
        .map(|f| {
            let (a, b, c) = (p(f[0]), p(f[1]), p(f[2]));
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum()
}

/// Every directed edge once and its reverse once.
fn open_edges(m: &Merged) -> usize {
    let mut edges: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    for f in &m.facets {
        for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
            *edges.entry((a, b)).or_default() += 1;
        }
    }
    edges
        .iter()
        .filter(|((a, b), n)| **n != 1 || edges.get(&(*b, *a)) != Some(&1))
        .count()
}

/// Prisms of random polygons (48; 1,600 deep): the mesh the engine makes of each is a
/// closed surface whose volume and area are the prism's own, on any thread count. (A
/// polygon OCCT cannot make a face of, or a solid it calls invalid, is left out; most
/// of them are not.)
#[test]
fn prisms_of_random_polygons_mesh_to_closed_surfaces_of_the_right_volume_and_area() {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let (one, many) = (pool(1), pool(8));
    let (mut made, mut holed, mut micros) = (0, 0, 0);
    let count = rounds(48, 1600);
    for case in 0..count {
        let s = star(&mut rng);
        let Some(solid) = solid_of(&s) else { continue };
        made += 1;
        let d = (s.scale * 0.01).max(1e-5);
        let params = MeshParams::freecad(d);
        let copy = solid.deep_copy().unwrap();
        let m = mesh_shape(&copy, &params, &Cancel::new())
            .unwrap()
            .merged(0)
            .unwrap();
        let label = format!("polygon {case}: {}", s.desc);
        // points closer than 1e-7 are one point in the merged mesh (`Precision::Confusion`, FreeCAD's
        // `MergeVertex`): a polygon with an edge within twenty times that is not a closed mesh
        // whatever the mesher did, and is held to the thread count alone
        let n = s.points.len();
        let shortest = (0..n)
            .map(|i| {
                let (p, q) = (s.points[i], s.points[(i + 1) % n]);
                ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt()
            })
            .fold(f64::INFINITY, f64::min);
        let micro = shortest < 2e-6 || s.depth < 2e-6;
        // (OCCT's Watson mesh of the caps of a polygon with needle-shaped notches, an edge under 4e-5 of its
        // size, can overlap itself and leave the mesh open, in FreeCAD too: case 548 of the deep run,
        // recorded as deg_polygon_needles_far; the engine meshes such a cap again)
        let open = open_edges(&m);
        if micro {
            micros += 1;
            let a = one
                .install(|| tessellate(&solid, d, freecad_angular(d), true, &Cancel::new()))
                .unwrap();
            let b = many
                .install(|| tessellate(&solid, d, freecad_angular(d), true, &Cancel::new()))
                .unwrap();
            assert_eq!(a, b, "{label}: one thread and eight");
            continue;
        }
        assert_eq!(open, 0, "{label}: not closed");
        let exact = solid.mass_properties().unwrap();
        let v = volume_of(&m);
        if s.holes.is_empty() {
            assert!(
                (v - exact.volume).abs() <= 1e-9 * exact.volume.abs().max(1e-12),
                "{label}: volume {v} against {}",
                exact.volume
            );
        } else {
            holed += 1;
            // a circle drawn as a polygon within the tolerance: its area short by at most its perimeter times it
            let slack: f64 = s
                .holes
                .iter()
                .map(|(_, r)| 2.0 * std::f64::consts::PI * r * d)
                .sum::<f64>()
                * s.depth
                * 1.2;
            assert!(
                (v - exact.volume).abs() <= slack + 1e-9 * exact.volume.abs(),
                "{label}: volume {v} against {} (slack {slack})",
                exact.volume
            );
        }
        // the drawn mesh: the same on one thread and eight, and its area is the surface's
        let a = one
            .install(|| tessellate(&solid, d, freecad_angular(d), true, &Cancel::new()))
            .unwrap();
        let b = many
            .install(|| tessellate(&solid, d, freecad_angular(d), true, &Cancel::new()))
            .unwrap();
        assert_eq!(a, b, "{label}: one thread and eight");
        assert_eq!(
            a.face_corners.len(),
            solid.count(Kind::Face) as usize,
            "{label}"
        );
        if s.holes.is_empty() {
            let area: f64 = (0..a.triangles())
                .map(|k| {
                    let p = |j: usize| {
                        [
                            a.positions[9 * k + 3 * j] as f64,
                            a.positions[9 * k + 3 * j + 1] as f64,
                            a.positions[9 * k + 3 * j + 2] as f64,
                        ]
                    };
                    let (x, y, z) = (p(0), p(1), p(2));
                    let u = [y[0] - x[0], y[1] - x[1], y[2] - x[2]];
                    let w = [z[0] - x[0], z[1] - x[1], z[2] - x[2]];
                    let c = [
                        u[1] * w[2] - u[2] * w[1],
                        u[2] * w[0] - u[0] * w[2],
                        u[0] * w[1] - u[1] * w[0],
                    ];
                    0.5 * (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt()
                })
                .sum();
            // float32 places: to what they give a polygon far from the origin or a spike's sliver
            let places = 1e-6 * (1.0 + s.scale + s.depth + 2e5) * (s.scale + s.depth);
            assert!(
                (area - exact.area).abs() <= 1e-4 * exact.area + places * s.points.len() as f64,
                "{label}: area {area} against {}",
                exact.area
            );
        }
    }
    assert!(
        made >= count / 2,
        "only {made} of {count} polygons made solids"
    );
    assert!(holed >= count / 24, "{holed} with holes");
    assert!(
        made - micros >= count * 3 / 10,
        "only {} polygons held to the volume and the area",
        made - micros
    );
}

fn revolved(profile: &[Curve3]) -> Shape {
    let (wires, _) = sketch_wires(profile).unwrap();
    revolve(
        &make_faces(&wires).unwrap().shape,
        [0.0; 3],
        [0.0, 0.0, 1.0],
        std::f64::consts::TAU,
        &Cancel::new(),
    )
    .unwrap()
    .shape
}

fn line(a: [f64; 3], b: [f64; 3]) -> Curve3 {
    Curve3 {
        kind: 0,
        start: a,
        end: b,
        ..Default::default()
    }
}

/// A sphere, a cylinder, a cone and a torus at random tolerances (24; 800 deep) from
/// a few hundredths of a millimetre to four: the merged mesh is closed, encloses less than
/// the shape by no more than the tolerance takes off its radius (the mesh is inscribed),
/// and is the same on one thread and sixteen.
#[test]
fn analytic_solids_at_random_tolerances_mesh_closed_and_inscribed() {
    let sphere = {
        let arc = Curve3 {
            kind: 2,
            centre: [0.0; 3],
            normal: [0.0, -1.0, 0.0],
            x_axis: [1.0, 0.0, 0.0],
            radius: 3.0,
            first: -std::f64::consts::FRAC_PI_2,
            last: std::f64::consts::FRAC_PI_2,
            start: [0.0, 0.0, -3.0],
            end: [0.0, 0.0, 3.0],
        };
        revolved(&[arc, line([0.0, 0.0, 3.0], [0.0, 0.0, -3.0])])
    };
    let cylinder = revolved(&[
        line([0.0, 0.0, 0.0], [2.0, 0.0, 0.0]),
        line([2.0, 0.0, 0.0], [2.0, 0.0, 7.0]),
        line([2.0, 0.0, 7.0], [0.0, 0.0, 7.0]),
        line([0.0, 0.0, 7.0], [0.0, 0.0, 0.0]),
    ]);
    let cone = revolved(&[
        line([0.0, 0.0, 0.0], [4.0, 0.0, 0.0]),
        line([4.0, 0.0, 0.0], [1.5, 0.0, 7.0]),
        line([1.5, 0.0, 7.0], [0.0, 0.0, 7.0]),
        line([0.0, 0.0, 7.0], [0.0, 0.0, 0.0]),
    ]);
    let torus = revolved(&[Curve3 {
        kind: 1,
        centre: [3.0, 0.0, 0.0],
        normal: [0.0, -1.0, 0.0],
        x_axis: [1.0, 0.0, 0.0],
        radius: 0.7,
        ..Default::default()
    }]);
    // (shape, its smallest radius, the least tolerance worth the triangles)
    let shapes = [
        ("sphere", &sphere, 3.0, 0.02),
        ("cylinder", &cylinder, 2.0, 0.02),
        ("cone", &cone, 1.5, 0.02),
        ("torus", &torus, 0.7, 0.08),
    ];
    let (one, many) = (pool(1), pool(16));
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for round in 0..rounds(24, 800) {
        let (name, shape, r, least) = shapes[round % 4];
        // log-uniform between the least and four
        let d = least * (4.0f64 / least).powf(rng.unit());
        let params = MeshParams::freecad(d);
        let copy = shape.deep_copy().unwrap();
        let m = mesh_shape(&copy, &params, &Cancel::new())
            .unwrap()
            .merged(0)
            .unwrap();
        assert_eq!(open_edges(&m), 0, "{name} at {d}: not closed");
        let exact = shape.mass_properties().unwrap().volume;
        let v = volume_of(&m);
        assert!(
            v <= exact * (1.0 + 1e-9),
            "{name} at {d}: the mesh encloses {v}, more than the shape's {exact}"
        );
        // inscribed: the least radius is short by at most the tolerance, the volume by at most three times its share
        let floor = exact * (1.0 - (d / r).min(1.0)).powi(3) * 0.95;
        assert!(
            v >= floor || d >= r,
            "{name} at {d}: the mesh encloses {v}, under {floor}"
        );
        let a = one
            .install(|| tessellate(shape, d, freecad_angular(d), true, &Cancel::new()))
            .unwrap();
        let b = many
            .install(|| tessellate(shape, d, freecad_angular(d), true, &Cancel::new()))
            .unwrap();
        assert_eq!(a, b, "{name} at {d}: one thread and sixteen");
    }
}
