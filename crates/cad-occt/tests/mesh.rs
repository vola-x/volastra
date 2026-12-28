//! The bridge's meshing against itself:
//! shapes of every kind of cost meshed on pools of one to sixteen threads, a
//! part's bodies in any order and a thousand of them, one large body among
//! hundreds of small, one shape from a dozen threads at once, a cancel at every
//! one of the checks OCCT makes, and what the door lets in: null shapes, empty
//! compounds, tolerances that are no tolerance, parts that do not exist. The
//! bytes are kept in `cad-baselines` (`mesh`); here every answer is held to the same shape meshed alone, on one thread.

use cad_occt::{
    Boolean, Cancel, Curve3, Kind, MeshParams, OcctError, Shape, Stages, Tessellation, boolean,
    fillet_radii, freecad_angular, keep_faces, make_faces, mesh_parts, mesh_shape, prism, revolve,
    sketch_wires, tessellate, tessellate_bodies,
};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

const TAU: f64 = std::f64::consts::TAU;

fn pool(threads: usize) -> rayon::ThreadPool {
    // every mesh by all of its stages: none takes a face from the one before
    keep_faces(false);
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .unwrap()
}

/// Fails the test, not the run, when `f` takes more than `seconds`.
fn watched<T: Send + 'static>(seconds: u64, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(Duration::from_secs(seconds))
        .unwrap_or_else(|_| panic!("no answer in {seconds} s: a deadlock"))
}

fn line(a: [f64; 3], b: [f64; 3]) -> Curve3 {
    Curve3 {
        kind: 0,
        start: a,
        end: b,
        ..Default::default()
    }
}

fn circle(centre: [f64; 3], normal: [f64; 3], r: f64) -> Curve3 {
    Curve3 {
        kind: 1,
        centre,
        normal,
        x_axis: [1.0, 0.0, 0.0],
        radius: r,
        ..Default::default()
    }
}

fn face_of(curves: &[Curve3]) -> Shape {
    let (wires, _) = sketch_wires(curves).unwrap();
    make_faces(&wires).unwrap().shape
}

fn block(w: f64, h: f64, d: f64) -> Shape {
    let c = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
    let lines: Vec<Curve3> = (0..4)
        .map(|i| {
            line(
                [c[i][0], c[i][1], 0.0],
                [c[(i + 1) % 4][0], c[(i + 1) % 4][1], 0.0],
            )
        })
        .collect();
    prism(&face_of(&lines), [0.0, 0.0, d], &Cancel::new())
        .unwrap()
        .shape
}

fn cylinder(at: [f64; 3], r: f64, h: f64) -> Shape {
    prism(
        &face_of(&[circle(at, [0.0, 0.0, 1.0], r)]),
        [0.0, 0.0, h],
        &Cancel::new(),
    )
    .unwrap()
    .shape
}

fn turned(profile: &[Curve3]) -> Shape {
    revolve(
        &face_of(profile),
        [0.0; 3],
        [0.0, 0.0, 1.0],
        TAU,
        &Cancel::new(),
    )
    .unwrap()
    .shape
}

fn sphere(r: f64) -> Shape {
    let arc = Curve3 {
        kind: 2,
        centre: [0.0; 3],
        normal: [0.0, -1.0, 0.0],
        x_axis: [1.0, 0.0, 0.0],
        radius: r,
        first: -std::f64::consts::FRAC_PI_2,
        last: std::f64::consts::FRAC_PI_2,
        start: [0.0, 0.0, -r],
        end: [0.0, 0.0, r],
    };
    turned(&[arc, line([0.0, 0.0, r], [0.0, 0.0, -r])])
}

fn torus(big: f64, small: f64) -> Shape {
    turned(&[circle([big, 0.0, 0.0], [0.0, -1.0, 0.0], small)])
}

fn cone(r1: f64, r2: f64, h: f64) -> Shape {
    turned(&[
        line([0.0, 0.0, 0.0], [r1, 0.0, 0.0]),
        line([r1, 0.0, 0.0], [r2, 0.0, h]),
        line([r2, 0.0, h], [0.0, 0.0, h]),
        line([0.0, 0.0, h], [0.0, 0.0, 0.0]),
    ])
}

/// A plate with a grid of holes through it.
fn plate(holes: usize) -> Shape {
    let p = block(40.0, 40.0, 3.0);
    let side = (holes as f64).sqrt().ceil() as usize;
    let tools: Vec<Shape> = (0..holes)
        .map(|k| {
            cylinder(
                [
                    4.0 + 5.0 * (k % side) as f64,
                    4.0 + 5.0 * (k / side) as f64,
                    -1.0,
                ],
                1.2,
                5.0,
            )
        })
        .collect();
    let refs: Vec<&Shape> = tools.iter().collect();
    boolean(Boolean::Cut, &[&p], &refs, &Cancel::new())
        .unwrap()
        .shape
}

fn rounded() -> Shape {
    let b = block(20.0, 14.0, 9.0);
    let edges: Vec<u32> = (1..=b.count(Kind::Edge)).collect();
    let radii = vec![1.5; edges.len()];
    fillet_radii(&b, &edges, &radii, &radii, &Cancel::new())
        .unwrap()
        .shape
}

/// Seven shapes of every cost: planar, one cylinder, a sphere's two poles, a
/// torus's two seams, a cone, a plate of holes, a block rounded all round.
fn zoo() -> Vec<(&'static str, Shape)> {
    vec![
        ("block", block(10.0, 6.0, 4.0)),
        ("cylinder", cylinder([0.0; 3], 4.0, 9.0)),
        ("sphere", sphere(2.0)),
        ("torus", torus(3.0, 0.7)),
        ("cone", cone(4.0, 1.5, 7.0)),
        ("plate", plate(9)),
        ("rounded", rounded()),
    ]
}

fn alone(shape: &Shape, d: f64) -> Tessellation {
    pool(1)
        .install(|| tessellate(shape, d, freecad_angular(d), true, &Cancel::new()))
        .unwrap()
}

fn on(threads: usize, shape: &Shape, d: f64) -> Tessellation {
    pool(threads)
        .install(|| tessellate(shape, d, freecad_angular(d), true, &Cancel::new()))
        .unwrap()
}

/// A mug's wall, a cone its handle's fillets meet on its seam: the piece of the
/// seam between them ends under a millionth off it, and OCCT gave each side of it the
/// points of the other, so triangles went straight across the mug, 37 mm off
/// its wall.
#[test]
fn a_cones_seam_that_ends_a_little_off_is_drawn_on_its_own_sides() {
    let wall = Shape::from_brep_text(include_str!("fixtures/mug-wall.brep")).unwrap();
    let mesh = alone(&wall, 0.05);
    let about = |p: [f64; 3]| (p[2], p[0].hypot(p[1]));
    // the cone by two of its corners, the lowest and the highest
    let corners = mesh
        .positions
        .chunks(3)
        .map(|p| about([0, 1, 2].map(|k| f64::from(p[k]))));
    let (low, high) = corners.fold(((f64::MAX, 0.0), (f64::MIN, 0.0)), |(low, high), p| {
        (
            if p.0 < low.0 { p } else { low },
            if p.0 > high.0 { p } else { high },
        )
    });
    let lean = (high.1 - low.1) / (high.0 - low.0);
    assert!(mesh.triangles() > 1000);
    for t in mesh.positions.chunks(9) {
        let (z, r) = about([0, 1, 2].map(|k| f64::from(t[k] + t[k + 3] + t[k + 6]) / 3.0));
        let off = (r - low.1 - lean * (z - low.0)).abs();
        assert!(off < 0.2, "a triangle {off} mm off the wall at {z}");
    }
}

/// The same bytes on a pool of one thread, two, three, eight and sixteen, and
/// serial, for every shape of the zoo at a coarse, an app and a fine tolerance.
#[test]
fn a_mesh_is_the_same_bytes_on_any_number_of_threads() {
    for (name, shape) in zoo() {
        for d in [0.3, 0.02] {
            let base = alone(&shape, d);
            assert!(base.triangles() > 0, "{name} at {d}");
            for threads in [2usize, 3, 8, 16] {
                assert_eq!(
                    on(threads, &shape, d),
                    base,
                    "{name} at {d} on {threads} threads"
                );
            }
            let serial = tessellate(&shape, d, freecad_angular(d), false, &Cancel::new()).unwrap();
            assert_eq!(serial, base, "{name} at {d}: not in parallel");
        }
    }
}

/// A part's bodies meshed together are each the mesh they are alone, whatever
/// order they come in and on whatever pool: the identity, the reverse, two
/// rotations, six shuffles of a seeded generator.
#[test]
fn bodies_meshed_together_are_each_the_mesh_they_are_alone_in_any_order() {
    let bodies = zoo();
    let d = 0.3;
    let want: Vec<Tessellation> = bodies.iter().map(|(_, s)| alone(s, d)).collect();
    let mut orders: Vec<Vec<usize>> = vec![(0..7).collect(), (0..7).rev().collect()];
    for r in [2usize, 5] {
        orders.push((0..7).map(|k| (k + r) % 7).collect());
    }
    let mut seed = 0x2545F4914F6CDD1Du64;
    for _ in 0..6 {
        let mut o: Vec<usize> = (0..7).collect();
        for k in (1..7).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            o.swap(k, (seed % (k as u64 + 1)) as usize);
        }
        orders.push(o);
    }
    for threads in [1usize, 16] {
        let p = pool(threads);
        for order in &orders {
            let refs: Vec<&Shape> = order.iter().map(|&k| &bodies[k].1).collect();
            let made =
                p.install(|| tessellate_bodies(&refs, &MeshParams::freecad(d), &Cancel::new()));
            for (slot, &k) in order.iter().enumerate() {
                assert_eq!(
                    made[slot].as_ref().unwrap(),
                    &want[k],
                    "{} in order {order:?} on {threads} threads",
                    bodies[k].0
                );
            }
        }
    }
}

/// One large body among hundreds of small ones, on pools too small for them
/// to each have a thread: every body is its mesh alone, and nothing waits for
/// ever (the case rayon's joins made one-after-another: a thread waiting for its
/// faces took up another whole body).
#[test]
fn one_large_body_among_hundreds_of_small_ones_meshes_whole_on_small_pools() {
    let big = sphere(9.0);
    let smalls: Vec<(f64, Shape)> = (0..300)
        .map(|k| {
            (
                k as f64,
                if k % 3 == 0 {
                    block(2.0 + k as f64 * 0.01, 3.0, 1.0)
                } else {
                    cylinder([0.0; 3], 1.0 + k as f64 * 0.003, 2.0)
                },
            )
        })
        .collect();
    let d = 0.02;
    let big_alone = alone(&big, d);
    assert!(big_alone.triangles() > 5000);
    let small_alone: Vec<Tessellation> = smalls.iter().map(|(_, s)| alone(s, d)).collect();
    let mut all: Vec<Shape> = smalls.iter().map(|(_, s)| s.clone()).collect();
    all.insert(120, big.clone());
    let all = Arc::new(all);
    for threads in [2usize, 3, 16] {
        let all = all.clone();
        let made = watched(120, move || {
            pool(threads).install(|| {
                let refs: Vec<&Shape> = all.iter().collect();
                tessellate_bodies(&refs, &MeshParams::freecad(d), &Cancel::new())
            })
        });
        assert_eq!(made.len(), 301);
        for (k, m) in made.iter().enumerate() {
            let want = match k.cmp(&120) {
                std::cmp::Ordering::Less => &small_alone[k],
                std::cmp::Ordering::Equal => &big_alone,
                std::cmp::Ordering::Greater => &small_alone[k - 1],
            };
            assert_eq!(m.as_ref().unwrap(), want, "body {k} on {threads} threads");
        }
    }
}

/// A thousand bodies, of a thousand sizes, meshed in one call: each is its own
/// mesh, the sum of their triangles is the sum of the singles'.
#[test]
fn a_thousand_bodies_mesh_each_as_alone() {
    let bodies: Vec<Shape> = (0..1000)
        .map(|k| match k % 5 {
            0 => block(1.0 + 0.01 * k as f64, 2.0, 3.0),
            1 => cylinder([0.0; 3], 0.5 + 0.001 * k as f64, 2.0),
            _ => block(5.0, 1.0 + 0.003 * k as f64, 1.0 + 0.001 * k as f64),
        })
        .collect();
    let d = 0.05;
    let singles: Vec<Tessellation> = bodies.iter().map(|s| alone(s, d)).collect();
    let refs: Vec<&Shape> = bodies.iter().collect();
    for threads in [1usize, 8] {
        let made = watched(120, {
            let bodies = bodies.clone();
            move || {
                let refs: Vec<&Shape> = bodies.iter().collect();
                pool(threads)
                    .install(|| tessellate_bodies(&refs, &MeshParams::freecad(d), &Cancel::new()))
            }
        });
        assert_eq!(made.len(), 1000);
        let mut total = 0;
        for (k, m) in made.iter().enumerate() {
            let m = m.as_ref().unwrap();
            assert_eq!(m, &singles[k], "body {k} on {threads} threads");
            total += m.triangles();
        }
        assert_eq!(
            total,
            singles.iter().map(Tessellation::triangles).sum::<usize>()
        );
    }
    // and one pipeline for all of them (an export's): each part its body's mesh
    let params = MeshParams::freecad(d);
    let all = pool(8)
        .install(|| mesh_parts(&refs, &params, &Cancel::new()))
        .unwrap();
    assert_eq!(all.parts(), 1000);
    for k in (0..1000).step_by(37) {
        let copy = bodies[k].deep_copy().unwrap();
        let single = mesh_shape(&copy, &params, &Cancel::new()).unwrap();
        assert_eq!(
            all.merged(k as u32).unwrap(),
            single.merged(0).unwrap(),
            "part {k}"
        );
        assert_eq!(all.faces(k as u32), bodies[k].count(Kind::Face));
    }
}

/// The checks OCCT makes of the cancel token as it works, one after another on
/// one thread: counted in a run that is not cancelled, then a cancel at each of
/// them. A cancel at the k-th is answered `Cancelled` for every k up to the last
/// (nothing is returned half made: the last check is after the last of the
/// work, and the answer is still no mesh); one past the last is the whole mesh.
/// After each, a fresh run is the mesh it always was.
#[test]
fn a_cancel_at_every_check_is_answered_cancelled_and_leaves_nothing_behind() {
    for (name, shape) in zoo()
        .into_iter()
        .filter(|(n, _)| !matches!(*n, "torus" | "cone"))
    {
        let d = 0.1;
        let counted = Cancel::new();
        let base = pool(1)
            .install(|| tessellate(&shape, d, freecad_angular(d), false, &counted))
            .unwrap();
        let checks = counted.checks();
        assert!(checks > 3, "{name}: {checks} checks");
        // every check for a small shape, forty spread over a large, and the ends
        let step = (checks / 40).max(1);
        let mut cancelled = 0;
        for k in (1..=checks + 2).step_by(step as usize).chain([
            checks - 1,
            checks,
            checks + 1,
            checks + 2,
        ]) {
            let cancel = Cancel::new();
            cancel.cancel_after(k.max(1));
            let answer =
                pool(1).install(|| tessellate(&shape, d, freecad_angular(d), false, &cancel));
            match answer {
                Err(OcctError::Cancelled) => cancelled += 1,
                Ok(t) => {
                    assert_eq!(
                        t, base,
                        "{name}: a cancel at check {k} of {checks} gave another mesh"
                    );
                    assert!(
                        k > checks,
                        "{name}: a cancel at check {k} of {checks} was not answered Cancelled"
                    );
                }
                Err(e) => panic!("{name}: a cancel at check {k} of {checks}: {e}"),
            }
        }
        assert!(cancelled >= 3, "{name}: {cancelled} cancelled");
        // nothing the cancelled runs did is left in the shape
        assert_eq!(alone(&shape, d), base, "{name}: after the cancels");
        assert_eq!(
            on(8, &shape, d),
            base,
            "{name}: after the cancels, on 8 threads"
        );
    }
}

/// The same on a pool of eight, where the checks come from many threads and
/// their count differs run to run: whatever the check, the answer is `Cancelled`
/// or the whole mesh, never another; and a part's bodies together: each body
/// `Cancelled` or its mesh.
#[test]
fn a_cancel_on_eight_threads_is_cancelled_or_the_whole_mesh_never_another() {
    let bodies = zoo();
    let d = 0.03;
    let base: Vec<Tessellation> = bodies.iter().map(|(_, s)| alone(s, d)).collect();
    for (k, (name, shape)) in bodies.iter().enumerate() {
        let counted = Cancel::new();
        pool(8)
            .install(|| tessellate(shape, d, freecad_angular(d), true, &counted))
            .unwrap();
        let checks = counted.checks().max(8);
        for at in [
            1,
            2,
            checks / 4,
            checks / 2,
            checks - 1,
            checks,
            checks + 5,
            4 * checks,
        ] {
            let cancel = Cancel::new();
            cancel.cancel_after(at.max(1));
            match pool(8).install(|| tessellate(shape, d, freecad_angular(d), true, &cancel)) {
                Err(OcctError::Cancelled) => {}
                Ok(t) => assert_eq!(t, base[k], "{name}: cancel at {at}"),
                Err(e) => panic!("{name}: cancel at {at}: {e}"),
            }
        }
    }
    let refs: Vec<&Shape> = bodies.iter().map(|b| &b.1).collect();
    let counted = Cancel::new();
    pool(8).install(|| tessellate_bodies(&refs, &MeshParams::freecad(d), &counted));
    let total = counted.checks();
    for at in [1, total / 8, total / 3, total / 2, total - 1, total + 3] {
        let cancel = Cancel::new();
        cancel.cancel_after(at.max(1));
        let made = pool(8).install(|| tessellate_bodies(&refs, &MeshParams::freecad(d), &cancel));
        assert_eq!(made.len(), 7);
        for (m, want) in made.iter().zip(&base) {
            match m {
                Err(OcctError::Cancelled) => {}
                Ok(t) => assert_eq!(t, want, "a body of a part cancelled at {at}"),
                Err(e) => panic!("cancel at {at}: {e}"),
            }
        }
    }
}

/// A cancel that is already made stops the work at its start: every body is
/// `Cancelled`, with next to no check asked, and the next run is whole.
#[test]
fn a_cancel_made_before_the_start_does_no_work() {
    let bodies = zoo();
    let refs: Vec<&Shape> = bodies.iter().map(|b| &b.1).collect();
    let cancel = Cancel::new();
    cancel.cancel();
    let made = tessellate_bodies(&refs, &MeshParams::freecad(0.01), &cancel);
    assert!(
        made.iter().all(|m| matches!(m, Err(OcctError::Cancelled))),
        "{made:?}"
    );
    assert!(
        cancel.checks() <= 40,
        "{} checks after a cancel",
        cancel.checks()
    );
    let one = tessellate(&bodies[2].1, 0.01, freecad_angular(0.01), true, &cancel);
    assert!(matches!(one, Err(OcctError::Cancelled)));
    let whole = tessellate_bodies(&refs, &MeshParams::freecad(0.01), &Cancel::new());
    assert!(whole.iter().all(Result::is_ok));
}

/// One shape, read by a dozen threads that each mesh it, again and again, at
/// three tolerances at once: every answer is the one made alone.
#[test]
fn one_shape_meshed_from_a_dozen_threads_at_once_gives_one_answer() {
    let shape = Arc::new(plate(9));
    let bases: Vec<Tessellation> = [0.2, 0.05, 0.01]
        .iter()
        .map(|&d| alone(&shape, d))
        .collect();
    let bases = Arc::new(bases);
    watched(120, move || {
        let handles: Vec<_> = (0..12)
            .map(|t| {
                let (shape, bases) = (shape.clone(), bases.clone());
                std::thread::spawn(move || {
                    for round in 0..3 {
                        for (k, d) in [0.2, 0.05, 0.01].into_iter().enumerate() {
                            let m = tessellate(
                                &shape,
                                d,
                                freecad_angular(d),
                                t % 2 == 0,
                                &Cancel::new(),
                            )
                            .unwrap();
                            assert_eq!(m, bases[k], "thread {t}, round {round}, tolerance {d}");
                        }
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
    });
}

/// What the door lets in. A null shape draws nothing and is no part of a part;
/// an empty compound draws nothing; a tolerance that is not above zero is
/// refused for each body in words; a part or a face or an edge that is not there is
/// an error, not a crash.
#[test]
fn null_and_empty_shapes_bad_tolerances_and_parts_that_are_not_there() {
    let null = Shape::null();
    let empty = Shape::compound([]).unwrap();
    let b = block(3.0, 3.0, 3.0);
    for s in [&null, &empty] {
        let t = tessellate(s, 0.05, freecad_angular(0.05), true, &Cancel::new()).unwrap();
        assert_eq!(t, Tessellation::default());
        assert!(t.bbox.is_none());
    }
    // among a part's bodies a null shape is an empty mesh and takes no one with it
    let made = tessellate_bodies(
        &[&null, &b, &empty, &b],
        &MeshParams::freecad(0.05),
        &Cancel::new(),
    );
    assert_eq!(made.len(), 4);
    assert_eq!(made[0].as_ref().unwrap(), &Tessellation::default());
    assert_eq!(made[2].as_ref().unwrap(), &Tessellation::default());
    assert_eq!(made[1].as_ref().unwrap(), made[3].as_ref().unwrap());
    assert_eq!(made[1].as_ref().unwrap().triangles(), 12);
    // a null shape cannot be a part of the one pipeline: the parts would not line up
    let err = mesh_parts(&[&b, &null], &MeshParams::freecad(0.05), &Cancel::new())
        .err()
        .expect("refused");
    assert!(err.to_string().contains("null"), "{err}");
    // an empty list of parts is no parts
    let none = mesh_parts(&[], &MeshParams::freecad(0.05), &Cancel::new()).unwrap();
    assert_eq!(none.parts(), 0);
    // tolerances that are not above zero
    for d in [0.0, -0.0, -1.0, f64::NAN, f64::NEG_INFINITY] {
        let err = tessellate(&b, d, 0.1, true, &Cancel::new()).expect_err("refused");
        assert!(
            err.to_string().contains("tolerance must be positive"),
            "{d}: {err}"
        );
        for m in tessellate_bodies(&[&b, &null], &MeshParams::freecad(d), &Cancel::new()) {
            assert!(m.is_err(), "{d}");
        }
        assert!(
            mesh_parts(&[&b], &MeshParams::freecad(d), &Cancel::new()).is_err(),
            "{d}"
        );
        assert!(
            mesh_shape(&b, &MeshParams::freecad(d), &Cancel::new()).is_err(),
            "{d}"
        );
    }
    // a part, a face, an edge that is not there
    let m = mesh_shape(&b, &MeshParams::freecad(0.05), &Cancel::new()).unwrap();
    assert_eq!((m.parts(), m.faces(0), m.edges(0)), (1, 6, 12));
    assert_eq!((m.faces(9), m.edges(9)), (0, 0));
    assert!(m.face(0, 6).is_err() && m.face(0, 99).is_err() && m.face(3, 0).is_err());
    assert!(m.edge(0, 12, 0.05).is_err() && m.edge(3, 0, 0.05).is_err());
    assert!(m.merged(1).is_err());
    assert!(m.vertices(5).is_empty());
    assert!(m.bbox(5).is_err());
    // the null shape meshed as a part of its own: no part at all
    let nothing = mesh_shape(&null, &MeshParams::freecad(0.05), &Cancel::new()).unwrap();
    assert_eq!(nothing.parts(), 0);
}

/// Meshing is of a private copy: the shape and its clones, which share its
/// geometry, are as they were, and what a shape reads (its topology, its mass,
/// its text) is the same after it has been meshed a hundred times.
#[test]
fn meshing_leaves_a_shape_and_its_clones_as_they_were() {
    for (name, shape) in zoo() {
        let before = (
            shape.describe().unwrap(),
            shape.mass_properties().unwrap(),
            shape.to_binary().unwrap(),
        );
        let clone = shape.clone();
        for d in [0.5, 0.05, 0.01, 0.05] {
            let _ = on(8, &shape, d);
        }
        let after = (
            clone.describe().unwrap(),
            clone.mass_properties().unwrap(),
            clone.to_binary().unwrap(),
        );
        assert_eq!(before.0, after.0, "{name}: its topology");
        assert_eq!(before.1, after.1, "{name}: its mass");
        assert_eq!(before.2, after.2, "{name}: its bytes");
        assert!(shape.is_same(&clone));
    }
}

/// The ways meshing can be scheduled (OCCT's own stages serial, on its pool, or
/// on its pool from a number of faces, which splits the zoo: four faces are
/// more than the cylinder, the sphere, the torus and the cone have; the faces
/// on rayon's pool or not; any number of threads) are all the same mesh: the
/// bytes of faces, edges, vertices and box. (`CAD_BASELINES_DEEP=1` adds
/// the other thresholds and thread counts.)
#[test]
fn every_way_of_scheduling_the_meshing_gives_the_same_mesh() {
    let deep = std::env::var_os("CAD_BASELINES_DEEP").is_some();
    let stages: &[Stages] = if deep {
        &[
            Stages::Serial,
            Stages::Parallel,
            Stages::From(1),
            Stages::From(2),
            Stages::From(4),
            Stages::From(64),
        ]
    } else {
        &[Stages::Serial, Stages::Parallel, Stages::From(4)]
    };
    let threads: &[usize] = if deep { &[1, 3, 16] } else { &[1, 8] };
    for (name, shape) in zoo() {
        let d = 1.0;
        let want = alone(&shape, d);
        for &stages in stages {
            for parallel in [false, true] {
                for &threads in threads {
                    let params = MeshParams {
                        stages,
                        parallel,
                        drawing: true,
                        ..MeshParams::freecad(d)
                    };
                    let made = pool(threads)
                        .install(|| tessellate_bodies(&[&shape], &params, &Cancel::new()));
                    assert_eq!(
                        made[0].as_ref().unwrap(),
                        &want,
                        "{name}: {stages:?}, parallel {parallel}, {threads} threads"
                    );
                }
            }
        }
        // the faces alone (what Part.meshFaces gives) are the same faces
        let faces = tessellate_bodies(&[&shape], &MeshParams::faces_only(d), &Cancel::new());
        let faces = faces[0].as_ref().unwrap();
        assert_eq!(
            (&faces.positions, &faces.normals, &faces.face_corners),
            (&want.positions, &want.normals, &want.face_corners),
            "{name}"
        );
        assert!(
            faces.edge_positions.is_empty()
                && faces.vertex_positions.is_empty()
                && faces.bbox.is_none(),
            "{name}: faces only"
        );
    }
}
