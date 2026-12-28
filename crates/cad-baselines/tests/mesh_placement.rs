//! Placement and orientation: shapes that
//! stand under locations nested and shared, mirrored, scaled one way and
//! sheared into B-splines, a million millimetres from the origin, turned
//! inside out, with faces of one shell reversed (`place_*`).
//! Each mesh is what the placement says: a move moves
//! the mesh, a reversal turns the triangles over and the normals with them.

use cad_baselines::mesh::{MeshCase, cases};
use cad_baselines::mesh_checks::*;
use cad_occt::{Cancel, Kind, mirror_matrix, solids::moved, transform, translation};
use rayon::prelude::*;

fn checks(c: &MeshCase) -> Checks {
    let mut k = Checks::default();
    if c.name == "place_far" {
        // float32 places a million out are 0.06 apart: the box's small
        // facets of a cylinder fall together
        k.corners = false;
        k.truth = false;
    }
    k
}

#[test]
fn placed_mirrored_scaled_and_reversed_shapes_mesh_the_same_on_any_thread_count() {
    let problems = check_family_with("place", checks);
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// A shape moved by a rigid motion (its location changed, nothing copied)
/// meshes to the faces it had, moved: within a tenth the same triangle
/// counts on its plane, cylinder, cone and torus faces, the same nodes where
/// the counts are the same, where the motion puts them, the normals turned, its edges' polylines and vertices exactly; on a
/// free-form face the counts stay within half and the area within two
/// percent (OCCT places a free-form face's nodes from places the move rounds
/// differently). Two motions, one near and one far, every case but
/// the degenerate ones (their features are smaller than float32 spaces its
/// places a few metres out).
#[test]
fn a_moved_shape_meshes_to_the_same_faces_moved_with_it() {
    let motions = [
        motion([5.0, -3.0, 8.0], [1.0, 2.0, 3.0], 0.64, [13.7, -4.2, 55.5]),
        motion(
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            1.0,
            [1.0e4, -2.0e4, 3.0e3],
        ),
    ];
    let problems: Vec<String> = cases()
        .par_iter()
        .filter(|c| !matches!(c.family.as_deref(), Some("deg" | "tol")) && c.name != "place_far")
        .filter(|c| deep() || !c.long)
        .flat_map(|c| {
            // the tolerance it has the fewest triangles at
            let shape = c.shape();
            let d = (c.deflections.iter().copied())
                .min_by_key(|&d| triangles(&shape, d))
                .unwrap_or(0.05);
            motions
                .iter()
                .flat_map(|m| rigid_motion(c, d, m))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// A shape a million millimetres out meshes as the same shape at the origin,
/// to what float32 spaces its places there (0.06 mm at 1e6, 0.25 at 2e6).
#[test]
fn a_shape_far_from_the_origin_meshes_as_one_at_the_origin_to_float32() {
    let far = case("place_far").shape();
    let back = translation([-1.0e6, 2.0e6, -3.0e5]);
    let home = moved(&far, back).unwrap();
    for d in [0.05, 0.005] {
        let (a, b) = (mesh_on(8, &far, d).unwrap(), mesh_on(8, &home, d).unwrap());
        // the same triangles: the nodes' places are the doubles' to the float
        assert_eq!(a.face_corners.len(), b.face_corners.len());
        let mut worst = 0.0f32;
        let pairs = a.vertex_positions.iter().zip(&b.vertex_positions);
        for (k, (x, y)) in pairs.enumerate() {
            let shift = [1.0e6, -2.0e6, 3.0e5][k % 3];
            worst = worst.max((x - (y + shift as f32)).abs());
        }
        // the vertices are exact doubles cast to float32: a rounding off at most
        assert!(
            worst <= 0.25,
            "{d}: a vertex is {worst} from where the move puts it"
        );
        // and what float32 cannot tell apart is kept apart by the doubles: facets
        // that are tiny at the origin are points a million out
        assert!(a.triangles() > 0 && b.triangles() > 0, "{d}");
    }
}

/// The same faces, turned over: a compound reversed draws every triangle
/// with its first two corners swapped and every normal the other way, the
/// nodes as they were; and the files wind it outward all the same.
#[test]
fn a_compound_turned_inside_out_draws_every_triangle_the_other_way_round() {
    let (forward, reversed) = (
        case("place_compound_forward").shape(),
        case("place_compound_reversed").shape(),
    );
    let (a, b) = (
        mesh_on(8, &forward, 0.05).unwrap(),
        mesh_on(8, &reversed, 0.05).unwrap(),
    );
    assert_eq!(a.face_corners, b.face_corners);
    assert!(
        a.triangles() > 400,
        "a box and a cylinder: {}",
        a.triangles()
    );
    for t in 0..a.triangles() {
        let corner = |m: &cad_occt::Tessellation, k: usize| -> ([f32; 3], [f32; 3]) {
            let i = 3 * t + k;
            (
                [
                    m.positions[3 * i],
                    m.positions[3 * i + 1],
                    m.positions[3 * i + 2],
                ],
                [m.normals[3 * i], m.normals[3 * i + 1], m.normals[3 * i + 2]],
            )
        };
        // corner 0 and 1 trade places; corner 2 stays
        for (k, j) in [(0, 1), (1, 0), (2, 2)] {
            let (pa, na) = corner(&a, k);
            let (pb, nb) = corner(&b, j);
            assert_eq!(
                pa, pb,
                "triangle {t}: corner {k} of the forward one is corner {j} of the reversed"
            );
            assert_eq!(
                na.map(|x| -x),
                nb,
                "triangle {t}: its normal is the other way"
            );
        }
    }
    // the file's mesh is wound outward whichever way the shape faces
    let outward = |s: &cad_occt::Shape| {
        let m = cad_features::export::export_mesh(s, 0.05, &Cancel::new()).unwrap();
        signed_volume(&m.points, &m.triangles)
    };
    let (v, w) = (outward(&forward), outward(&reversed));
    assert!(
        v > 0.0 && (v - w).abs() < 1e-9 * v,
        "the file winds both outward: {v} and {w}"
    );
}

/// A shell of a box's six faces with every second face reversed draws those
/// three faces the other way round and the others as they were.
#[test]
fn reversed_faces_of_a_shell_are_drawn_the_other_way_round_alone() {
    let (forward, mixed) = (
        case("place_shell_forward").shape(),
        case("place_shell_mixed_orientation").shape(),
    );
    let (a, b) = (
        mesh_on(8, &forward, 0.05).unwrap(),
        mesh_on(8, &mixed, 0.05).unwrap(),
    );
    assert_eq!(a.face_corners, vec![6; 6]);
    assert_eq!(b.face_corners, a.face_corners);
    for face in 0..6 {
        let flipped = face % 2 == 1;
        for t in 0..2 {
            let base = 6 * face + 3 * t;
            let get = |m: &cad_occt::Tessellation, i: usize| {
                let v = |s: &[f32]| [s[3 * i], s[3 * i + 1], s[3 * i + 2]];
                (v(&m.positions), v(&m.normals))
            };
            for (k, j) in if flipped {
                [(0, 1), (1, 0), (2, 2)]
            } else {
                [(0, 0), (1, 1), (2, 2)]
            } {
                let (pa, na) = get(&a, base + k);
                let (pb, nb) = get(&b, base + j);
                assert_eq!(pa, pb, "face {face} triangle {t}");
                let want = if flipped { na.map(|x| -x) } else { na };
                assert_eq!(nb, want, "face {face} triangle {t}: the normal");
            }
        }
    }
}

/// The mirror image of a body (its geometry copied, its frames left-handed)
/// meshes to a mirror image: as many triangles on each face, the nodes
/// reflected, the normals reflected, so that the outward side stays outward;
/// and the file winds it outward.
#[test]
fn a_mirror_image_meshes_to_the_images_of_the_nodes_with_the_outward_side_outward() {
    let original = case("holed_box").shape();
    let m = mirror_matrix([3.0, 0.0, 0.0], [1.0, 1.0, 0.0]).unwrap();
    let image = transform(&original, m, true).unwrap().shape;
    for d in [0.05, 0.01] {
        let (a, b) = (
            mesh_on(8, &original, d).unwrap(),
            mesh_on(8, &image, d).unwrap(),
        );
        assert_eq!(
            a.face_corners, b.face_corners,
            "{d}: as many triangles on each face"
        );
        let reflect = |p: [f64; 3]| {
            let n = [1.0 / 2f64.sqrt(), 1.0 / 2f64.sqrt(), 0.0];
            let s = (p[0] - 3.0) * n[0] + p[1] * n[1] + p[2] * n[2];
            [
                p[0] - 2.0 * s * n[0],
                p[1] - 2.0 * s * n[1],
                p[2] - 2.0 * s * n[2],
            ]
        };
        let reflect_dir = |v: [f64; 3]| {
            let n = [1.0 / 2f64.sqrt(), 1.0 / 2f64.sqrt(), 0.0];
            let s = v[0] * n[0] + v[1] * n[1] + v[2] * n[2];
            [
                v[0] - 2.0 * s * n[0],
                v[1] - 2.0 * s * n[1],
                v[2] - 2.0 * s * n[2],
            ]
        };
        // every node of the image is the reflection of a node of the original
        // (the sets, not the triangles: either diagonal of four cocircular nodes)
        let nodes = |t: &cad_occt::Tessellation| -> Vec<([i64; 3], [f64; 3])> {
            let mut v: Vec<([i64; 3], [f64; 3])> = (0..t.positions.len() / 3)
                .map(|i| {
                    let p = [
                        t.positions[3 * i] as f64,
                        t.positions[3 * i + 1] as f64,
                        t.positions[3 * i + 2] as f64,
                    ];
                    let n = [
                        t.normals[3 * i] as f64,
                        t.normals[3 * i + 1] as f64,
                        t.normals[3 * i + 2] as f64,
                    ];
                    (
                        [
                            (p[0] * 1e3).round() as i64,
                            (p[1] * 1e3).round() as i64,
                            (p[2] * 1e3).round() as i64,
                        ],
                        n,
                    )
                })
                .collect();
            v.sort_by_key(|x| x.0);
            v.dedup_by_key(|x| x.0);
            v
        };
        let before: Vec<([i64; 3], [f64; 3])> = (0..a.positions.len() / 3)
            .map(|i| {
                let p = reflect([
                    a.positions[3 * i] as f64,
                    a.positions[3 * i + 1] as f64,
                    a.positions[3 * i + 2] as f64,
                ]);
                let n = reflect_dir([
                    a.normals[3 * i] as f64,
                    a.normals[3 * i + 1] as f64,
                    a.normals[3 * i + 2] as f64,
                ]);
                (
                    [
                        (p[0] * 1e3).round() as i64,
                        (p[1] * 1e3).round() as i64,
                        (p[2] * 1e3).round() as i64,
                    ],
                    n,
                )
            })
            .collect();
        let mut keys: Vec<[i64; 3]> = before.iter().map(|x| x.0).collect();
        keys.sort();
        keys.dedup();
        let after = nodes(&b);
        let strangers = after
            .iter()
            .filter(|(k, _)| keys.binary_search(k).is_err())
            .count();
        // the millimetre grid can split a node across a rounding edge: allow a few
        assert!(
            strangers * 50 < after.len().max(50),
            "{d}: {strangers} of {} nodes are nowhere in the original's reflection",
            after.len()
        );
        // the outward normal of the image is the reflection of the original's
        let mut checked = 0;
        for (k, n) in &after {
            if let Some((_, want)) = before.iter().find(|(bk, _)| bk == k) {
                let off = ((n[0] - want[0]).powi(2)
                    + (n[1] - want[1]).powi(2)
                    + (n[2] - want[2]).powi(2))
                .sqrt();
                assert!(
                    off < 2e-4,
                    "{d}: the normal at {k:?} is {n:?}, the reflection's {want:?}"
                );
                checked += 1;
            }
        }
        assert!(checked > 100, "{d}: {checked} normals compared");
    }
    // and in the file it is wound outward, with the volume the original has
    let volume = |s: &cad_occt::Shape| {
        let e = cad_features::export::export_mesh(s, 0.02, &Cancel::new()).unwrap();
        signed_volume(&e.points, &e.triangles)
    };
    let (v, w) = (volume(&original), volume(&image));
    assert!(
        v > 0.0 && w > 0.0 && (v - w).abs() < 1e-3 * v,
        "{v} and {w}"
    );
    assert_eq!(image.count(Kind::Face), original.count(Kind::Face));
}
