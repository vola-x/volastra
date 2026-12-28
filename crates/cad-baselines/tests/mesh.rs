//! What a mesh must be, on the shapes where that is hardest: the same whatever was
//! asked before and however many threads made it, drawable, and closed.

mod python;

use cad_baselines::mesh::{MeshCase, cases};
use cad_baselines::mesh_checks::case;
use cad_features::drawing_params;
use cad_occt::{Cancel, Kind, MeshParams, Shape, Tessellation, tessellate_bodies};

fn f32s(v: &[f32], k: usize) -> [f64; 3] {
    [v[3 * k] as f64, v[3 * k + 1] as f64, v[3 * k + 2] as f64]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Every corner's normal a unit vector on the side its triangle is wound
/// to, and no triangle with two corners on one place (what `drawnFace`
/// promises, patch 0006).
fn assert_drawable(name: &str, t: &Tessellation) {
    for tri in 0..t.triangles() {
        let (a, b, c) = (
            f32s(&t.positions, 3 * tri),
            f32s(&t.positions, 3 * tri + 1),
            f32s(&t.positions, 3 * tri + 2),
        );
        let wound = cross(sub(b, a), sub(c, a));
        for (p, q) in [(a, b), (b, c), (c, a)] {
            assert!(
                dot(sub(p, q), sub(p, q)) > 0.0,
                "{name}: triangle {tri} has two corners on one place"
            );
        }
        for k in 0..3 {
            let n = f32s(&t.normals, 3 * tri + k);
            assert!(
                (dot(n, n).sqrt() - 1.0).abs() < 1e-5,
                "{name}: triangle {tri}'s normal {n:?}"
            );
            // f32 places: a sliver's own normal can come out a rounding the
            // other way, never more
            let len = dot(wound, wound).sqrt();
            assert!(
                dot(n, wound) >= -1e-4 * len,
                "{name}: triangle {tri}'s normal {n:?} faces away"
            );
        }
    }
}

/// The merged mesh of a solid is closed: every edge between exactly two
/// triangles, once each way round.
fn assert_closed(name: &str, m: &cad_occt::Merged) {
    let mut edges = std::collections::BTreeMap::new();
    for f in &m.facets {
        for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
            *edges.entry((a, b)).or_insert(0usize) += 1;
        }
    }
    for (&(a, b), &n) in &edges {
        assert_eq!(n, 1, "{name}: edge {a}-{b} wound the same way {n} times");
        assert_eq!(
            edges.get(&(b, a)),
            Some(&1),
            "{name}: edge {a}-{b} has no triangle the other way"
        );
    }
}

fn drawn(shape: &Shape, d: f64) -> Tessellation {
    tessellate_bodies(&[shape], &drawing_params(d), &Cancel::new())
        .pop()
        .unwrap()
        .expect("meshed")
}

/// The shapes where a corner's normal is a limit (a sphere's poles, a cone's
/// apex, a spline with a row of poles one point, a profile revolved about an axis
/// it touches), where a face meets itself (a torus's two seams, a cylinder cut
/// across its seam), and faces reversed, mirrored, or shared by two solids under
/// two places. At every tolerance:
///
/// - meshed on one thread and on eight, and after the same shape was meshed at
///   the case's other tolerances, finer and coarser, they are the same bytes;
/// - every normal is a unit vector on the side its triangle is wound to, and no
///   triangle has two corners on one place;
/// - the faces' points merged (what STL and 3MF write) close every solid: each
///   edge between two triangles, once each way.
#[test]
fn poles_apexes_and_seams_mesh_the_same_however_many_threads() {
    const HARD: [&str; 9] = [
        "sphere",
        "cone_apex",
        "bspline_pole",
        "revolution",
        "torus",
        "seam_cut",
        "cylinder_reversed",
        "holed_box_mirrored",
        "shared_compound",
    ];
    let pool = |n| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(n)
            .build()
            .unwrap()
    };
    let (one, eight) = (pool(1), pool(8));
    for name in HARD {
        let c = case(name);
        let shape = c.shape();
        for &d in &c.deflections {
            let label = format!("{name} at {d}");
            let alone = one.install(|| drawn(&shape, d));
            let many = eight.install(|| drawn(&shape, d));
            assert_eq!(alone, many, "{label}: one thread and eight differ");
            for &other in c.deflections.iter().filter(|&&o| o != d) {
                drawn(&shape, other);
                let again = eight.install(|| drawn(&shape, d));
                assert_eq!(again, many, "{label}: a mesh at {other} before changed it");
            }
            assert_drawable(&label, &many);
            assert_eq!(
                many.face_corners.len(),
                shape.count(Kind::Face) as usize,
                "{label}: a face a range"
            );
            if c.solid {
                let copy = shape.deep_copy().unwrap();
                let meshed =
                    cad_occt::mesh_shape(&copy, &MeshParams::freecad(d), &Cancel::new()).unwrap();
                assert_closed(&label, &meshed.merged(0).unwrap());
            }
        }
    }
}

/// A shape keeps the finest mesh it was given, and the engine meshes a copy: a
/// body meshed at 0.01 and then asked at 0.05 is meshed at 0.05.
#[test]
fn a_mesh_is_what_was_asked_never_what_was_meshed_before() {
    let slice = case("slice").shape();
    let coarse = drawn(&slice, 0.05);
    let fine = drawn(&slice, 0.01);
    assert!(fine.triangles() > coarse.triangles());
    assert_eq!(drawn(&slice, 0.05), coarse);
}

/// Each case's shape is what its line says, and the plain ones get no coarser as
/// the tolerance gets finer.
#[test]
fn every_case_is_what_it_says() {
    assert!(cases().len() >= 160);
    let plain = |c: &&MeshCase| c.family.is_none();
    for c in cases() {
        let shape = c.shape();
        assert_eq!(shape.count(Kind::Face) as usize, c.faces, "{}", c.name);
        assert!(!c.solid || !c.exports.is_empty(), "{}: written too", c.name);
    }
    for c in cases().iter().filter(plain) {
        let shape = c.shape();
        let mut at = c.deflections.clone();
        at.sort_by(|a, b| b.total_cmp(a));
        let counts: Vec<usize> = at.iter().map(|&d| drawn(&shape, d).triangles()).collect();
        assert!(
            counts.is_sorted() && counts[0] > 0,
            "{}: {counts:?}",
            c.name
        );
    }
}

/// A 3MF's numbers are Python's `%.6f`: the exact binary value rounded, ties to
/// even, a negative zero signed, never an exponent.
#[test]
fn three_mf_writes_numbers_as_python_does() {
    let formats = &python::tables().formats;
    assert!(formats.len() >= 20);
    for (hex, text) in formats {
        let x = python::parse_hex_float(hex);
        assert_eq!(&format!("{x:.6}"), text, "{hex}");
    }
}

/// A binary BRep reads, and what is not one is refused.
#[test]
fn a_binary_brep_reads_and_damage_is_refused() {
    let hex = &case("holed_box_moved").brep;
    let bytes: Vec<u8> = (0..hex.len() / 2)
        .map(|k| u8::from_str_radix(&hex[2 * k..2 * k + 2], 16).unwrap())
        .collect();
    let s = Shape::from_freecad_binary(&bytes).unwrap();
    assert!(s.is_valid().unwrap());
    assert!(Shape::from_freecad_binary(&bytes[..bytes.len() / 2]).is_err());
    assert!(Shape::from_freecad_binary(&[]).is_err());
    assert!(Shape::from_freecad_binary(b"not a shape").is_err());
}
