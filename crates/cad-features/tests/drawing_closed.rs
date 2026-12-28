//! The engine's drawing closes where Velarium's faces meet the others: each edge between a face
//! Velarium meshes and the face beside it has the same points on both sides, to the bit, so the
//! drawn triangles welded by place leave no gap. Held on a generated loft of closed profiles (its
//! side one B-spline face of many spans between two planes) and on a cylinder cut by it (the
//! groove's wall one face across where the loft's surface began, between the cylinder's faces), at
//! two tolerances; and the same drawn without shared edges, leaves the gaps the test is for. The
//! loft offset into a solid (its side an offset of the B-spline, a Thicken's or an Offset Surface's
//! face) is drawn by Velarium too, on its true surface.

use cad_features::drawing_params;
use cad_occt::{
    Boolean, Cancel, Kind, MeshParams, Shape, Tessellation, boolean, refine, surfaces::offset,
    tessellate_bodies,
};
use std::collections::HashMap;

/// A cylinder and a loft of closed profiles that cuts a groove in it
/// (cad-occt's fixture, generated).
const LOFT_IN_SIDE: &str = include_str!("../../cad-occt/tests/fixtures/loft-in-side.brep");

type Key = [u32; 3];

fn key(p: &[f32]) -> Key {
    [p[0], p[1], p[2]].map(|x| (x + 0.0).to_bits())
}

/// The drawn triangles' edges, welded by place, that are not one
/// triangle's one way and another's the other way.
fn unpaired(t: &Tessellation) -> usize {
    let mut uses: HashMap<(Key, Key), u32> = HashMap::new();
    for tri in t.positions.chunks_exact(9) {
        let c = [key(&tri[0..3]), key(&tri[3..6]), key(&tri[6..9])];
        for i in 0..3 {
            let (a, b) = (c[i], c[(i + 1) % 3]);
            if a != b {
                *uses.entry((a, b)).or_default() += 1;
            }
        }
    }
    uses.iter()
        .filter(|&(&(a, b), &n)| n != 1 || uses.get(&(b, a)) != Some(&1))
        .count()
}

fn drawn(shape: &Shape, params: &MeshParams) -> Tessellation {
    tessellate_bodies(&[shape], params, &Cancel::new())
        .pop()
        .expect("one shape, one mesh")
        .expect("meshed")
}

#[test]
fn faces_velarium_draws_meet_the_faces_beside_them_with_no_gap() {
    let both = Shape::from_brep_text(LOFT_IN_SIDE).unwrap();
    let parts = both.children().unwrap();
    let (cylinder, loft) = (&parts[0], &parts[1]);
    let cut = boolean(Boolean::Cut, &[cylinder], &[loft], &Cancel::new())
        .unwrap()
        .shape;
    let groove = refine(&cut).unwrap().shape;
    for (name, shape) in [("loft", loft), ("groove", &groove)] {
        for d in [0.1, 0.02] {
            let t = drawn(shape, &drawing_params(d));
            assert!(
                !t.splined.is_empty(),
                "{name} at {d}: Velarium draws a face"
            );
            assert!(!t.stitched.is_empty(), "{name} at {d}: stitched");
            assert_eq!(unpaired(&t), 0, "{name} at {d}: the drawing closes");
            for (tri, nor) in t.positions.chunks_exact(9).zip(t.normals.chunks_exact(9)) {
                let p: Vec<[f64; 3]> = tri
                    .chunks_exact(3)
                    .map(|c| [c[0] as f64, c[1] as f64, c[2] as f64])
                    .collect();
                let (u, v) = (
                    [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]],
                    [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]],
                );
                let flat = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                for n in nor.chunks_exact(3) {
                    let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                    assert!((length - 1.0).abs() < 1e-4, "{name} at {d}: a unit normal");
                    let side =
                        flat[0] * n[0] as f64 + flat[1] * n[1] as f64 + flat[2] * n[2] as f64;
                    assert!(
                        side >= 0.0,
                        "{name} at {d}: each normal on its triangle's side"
                    );
                }
            }
            // each face its own points
            // along its edges, and gaps between
            let apart = drawn(
                shape,
                &MeshParams {
                    shared_edges: false,
                    ..drawing_params(d)
                },
            );
            assert!(apart.stitched.is_empty());
            assert!(unpaired(&apart) > 0, "{name} at {d}: apart, gaps");
        }
    }
}

/// An offset of a B-spline (a Thicken's, an Offset Surface's)
/// is Velarium's to draw, as the B-spline is: each corner on the offset
/// surface, each triangle within the tolerance of it, and the drawing closed
/// where it meets the faces beside it. Without it, BRepMesh drew it.
#[test]
fn an_offset_of_a_faces_velarium_draws_is_drawn_by_it_on_its_surface() {
    let both = Shape::from_brep_text(LOFT_IN_SIDE).unwrap();
    let loft = &both.children().unwrap()[1];
    let thick = offset(loft, 1.5, false, &Cancel::new()).unwrap().shape;
    for d in [0.1, 0.02] {
        let before = drawn(
            &thick,
            &MeshParams {
                offsets: false,
                ..drawing_params(d)
            },
        );
        let t = drawn(&thick, &drawing_params(d));
        assert!(
            t.splined.len() > before.splined.len(),
            "at {d}: the offset side is Velarium's ({:?} against {:?})",
            t.splined,
            before.splined
        );
        assert_eq!(unpaired(&t), 0, "at {d}: the drawing closes");
        // each face it drew now: its corners and its triangles' middles,
        // every seventh, against the face alone
        let mut at = 0usize;
        let mut faces = 0;
        for (face, &n) in t.face_corners.iter().enumerate() {
            let range = at..at + n as usize;
            at += n as usize;
            if !t.splined.contains(&(face as u32)) || before.splined.contains(&(face as u32)) {
                continue;
            }
            faces += 1;
            let (mut corners, mut middles) = (vec![], vec![]);
            for tri in t.positions[3 * range.start..3 * range.end]
                .chunks_exact(9)
                .step_by(7)
            {
                let p: Vec<[f64; 3]> = tri
                    .chunks_exact(3)
                    .map(|c| [c[0] as f64, c[1] as f64, c[2] as f64])
                    .collect();
                corners.extend(p.iter().copied());
                middles.push(std::array::from_fn::<f64, 3, _>(|i| {
                    (p[0][i] + p[1][i] + p[2][i]) / 3.0
                }));
            }
            let on = thick.sub_shape(Kind::Face, face as u32 + 1).unwrap();
            let mut off = on.distances_of(&corners).unwrap();
            off.sort_by(f64::total_cmp);
            // the grid's corners on the surface (f32, a few hundred mm from
            // the origin); those on the trim between an edge's points on the
            // straight line between them, within the tolerance
            assert!(
                off[off.len() / 2] < 1e-4,
                "at {d}: corners {} off",
                off[off.len() / 2]
            );
            assert!(
                off[off.len() - 1] <= d,
                "at {d}: a corner {} off",
                off[off.len() - 1]
            );
            let worst = on
                .distances_of(&middles)
                .unwrap()
                .into_iter()
                .fold(0.0, f64::max);
            assert!(worst <= d, "at {d}: a triangle {worst} off");
        }
        assert!(faces > 0, "at {d}: a face drawn");
    }
}
