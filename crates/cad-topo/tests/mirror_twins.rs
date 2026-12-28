//! Mirror images and symmetric twins: an image
//! apart from its original has ids of its own, one merged with it follows
//! both, two holes that are each other's reflection stay apart whatever
//! moves, and shapes with no history at all (an import) tell their
//! symmetric faces apart without OCCT's order.

mod common;
use cad_topo::{Kind, NamedShape, Role, Verdict, resolve};
use common::*;

const W: f64 = 20.0;
const D: f64 = 10.0;
const H: f64 = 5.0;

fn lump() -> NamedShape {
    // an L, so that no face is its own reflection
    let s = sketch(&polygon(
        10,
        &[
            [0.0, 0.0],
            [W, 0.0],
            [W, 4.0],
            [8.0, 4.0],
            [8.0, D],
            [0.0, D],
        ],
    ));
    extrude(EXTRUDE, &s, H)
}

#[test]
fn an_image_apart_has_ids_of_its_own_and_leaves_the_original_alone() {
    let a = lump();
    let img = mirrored(7, &a, [-5.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    assert_unique(&img);
    assert_eq!(img.faces.len(), a.faces.len());
    let (x, y) = (a.ids(), img.ids());
    assert!(
        x.iter().all(|k| !y.contains(k)),
        "no id is shared with the original"
    );
    // every element of the image is its source's image
    for kind in Kind::ALL {
        for e in img.elements(kind) {
            let d = &img.derivation[&e.id];
            assert_eq!(d.role, Role::Image, "{kind:?}");
            assert_eq!(d.sources.len(), 1);
        }
    }
    // the original's own references do not find the image, nor are lost
    // in it by geometry: nothing of it is where the original was
    for r in all_references(&a) {
        assert_eq!(resolve(&r, &img), Verdict::Lost, "{:?}", r.kind);
    }
    // the image is where the reflection puts it: x -> -10 - x
    let top = face_at(&a, [4.0, 2.0, H]);
    let top_now = face_at(&img, [-14.0, 2.0, H]);
    let t = &img.topology.faces[top_now as usize - 1];
    assert!((t.centre[0] + 10.0 + a.topology.faces[top as usize - 1].centre[0]).abs() < 1e-9);
}

/// Mirrored twice about one plane the part is where it was, with ids twice
/// removed: found by where it is, never by an id of the original.
#[test]
fn an_image_of_an_image_is_the_original_place_with_ids_neither_has() {
    let a = lump();
    let once = mirrored(7, &a, [-5.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    let twice = mirrored(8, &once, [-5.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    assert_unique(&twice);
    let (x, y, z) = (a.ids(), once.ids(), twice.ids());
    assert!(z.iter().all(|k| !x.contains(k) && !y.contains(k)));
    for e in twice.faces.iter() {
        assert_eq!(twice.derivation[&e.id].role, Role::Image);
    }
    // the original's references find the double image by geometry, one each
    for r in all_references(&a) {
        match resolve(&r, &twice) {
            Verdict::Found(_) | Verdict::Ambiguous(_) => {}
            other => panic!("{:?}: {other:?}", r.kind),
        }
    }
    // a face of the original is found as its image of an image, not as
    // another: where it is
    let top = face_at(&a, [4.0, 2.0, H]);
    let r = reference(&a, Kind::Face, top);
    assert_eq!(
        resolve(&r, &twice),
        Verdict::Found(face_at(&twice, [4.0, 2.0, H]))
    );
}

/// A body touching the plane: the original and its image fuse, their
/// coplanar faces merge, and each of both is followed to the one face.
#[test]
fn an_image_merged_with_its_original_follows_each_into_the_whole() {
    let a = lump();
    let img = mirrored(7, &a, [0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    // the L reaches x=0 along its whole left side: they share that face
    let both = fuse(8, &a, &img);
    assert_unique(&both);
    assert_eq!(both.shape.solids(), 1);
    assert!((volume(&both) - 2.0 * volume(&a)).abs() < 1e-9);
    // the top of the original and its image are one face now
    let (p, q) = ([4.0, 2.0, H], [-4.0, 2.0, H]);
    let now = face_at(&both, p);
    assert_eq!(face_at(&both, q), now);
    assert_eq!(
        resolve(&reference(&a, Kind::Face, face_at(&a, p)), &both),
        Verdict::Followed(vec![now])
    );
    assert_eq!(
        resolve(&reference(&img, Kind::Face, face_at(&img, q)), &both),
        Verdict::Followed(vec![now])
    );
    // the shared face at x=0 is inside, gone, from both
    let wall = [0.0, 5.0, 2.5];
    assert_eq!(
        resolve(&reference(&a, Kind::Face, face_at(&a, wall)), &both),
        Verdict::Lost
    );
    assert_eq!(
        resolve(&reference(&img, Kind::Face, face_at(&img, wall)), &both),
        Verdict::Lost
    );
    // a face on one side only (the reflection of the L's outer end) stays
    // a face of its source
    let end = [W, 2.0, 2.5];
    assert!(matches!(
        resolve(&reference(&a, Kind::Face, face_at(&a, end)), &both),
        Verdict::Kept(_)
    ));
    let end_img = [-W, 2.0, 2.5];
    assert!(matches!(
        resolve(&reference(&img, Kind::Face, face_at(&img, end_img)), &both),
        Verdict::Kept(_)
    ));
}

/// A plane tilted across the part: the image is a copy in the reflection
/// of the plane; every id is unique, original and image apart.
#[test]
fn a_slanted_mirror_names_a_valid_image_apart() {
    let a = lump();
    for (normal, origin) in [
        ([1.0, 1.0, 0.0], [40.0, 0.0, 0.0]),
        ([1.0, 2.0, 3.0], [-30.0, 20.0, 10.0]),
        ([0.0, 0.3, 1.0], [0.0, 0.0, -9.0]),
    ] {
        let img = mirrored(7, &a, origin, normal);
        assert_unique(&img);
        assert!(img.shape.is_valid().unwrap(), "{normal:?}");
        assert!((volume(&img) - volume(&a)).abs() < 1e-9, "{normal:?}");
        // its faces are reflections, one for one in count and in kind
        assert_eq!(img.faces.len(), a.faces.len());
        assert_eq!(img.edges.len(), a.edges.len());
        assert_eq!(img.vertices.len(), a.vertices.len());
        let (x, y) = (a.ids(), img.ids());
        assert!(x.iter().all(|k| !y.contains(k)));
    }
}

/// A cylinder mirrored: the image's cylinder, its seam and its caps are
/// its source's, one for one.
#[test]
fn a_mirrored_cylinder_keeps_one_face_per_face_and_one_seam() {
    let a = extrude(2, &sketch(&[circle(9, [0.0, 0.0], 5.0)]), 10.0);
    assert_eq!((a.faces.len(), a.edges.len(), a.vertices.len()), (3, 3, 2));
    let img = mirrored(7, &a, [12.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    assert_unique(&img);
    assert_eq!(
        (img.faces.len(), img.edges.len(), img.vertices.len()),
        (3, 3, 2)
    );
    for kind in Kind::ALL {
        for (i, e) in img.elements(kind).iter().enumerate() {
            let d = &img.derivation[&e.id];
            assert_eq!(d.role, Role::Image);
            // its source is an element of the original
            assert!(
                a.index_of(kind, d.sources[0]).is_some(),
                "{kind:?}{} is an image of nothing",
                i + 1
            );
        }
    }
}

/// Two holes that are each other's reflection (tags 50 and 60): they are
/// told apart by their curves, not by where they are, so swapping their
/// places swaps nothing: A's wall is A's wall wherever A is.
#[test]
fn symmetric_holes_keep_their_identities_when_their_places_are_swapped() {
    let plate = |xa: f64, xb: f64| {
        let b = block(10, 40.0, 20.0, 6.0);
        let tool = |tag: u64, f: u64, x: f64| {
            let c = lifted(&[circle(tag, [x, 10.0], 3.0)], 7.0);
            extrude_by(f, &sketch_as(f - 1, &c), [0.0, 0.0, -8.0])
        };
        let b = cut(30, &b, &tool(50, 31, xa));
        cut(32, &b, &tool(60, 33, xb))
    };
    let (before, after) = (plate(10.0, 30.0), plate(30.0, 10.0));
    assert_unique(&before);
    assert_unique(&after);
    // the same set of faces: two holes are two holes
    let (mut x, mut y) = (before.ids(), after.ids());
    x.sort();
    y.sort();
    assert_eq!(x, y);
    // A's wall was at x=10 (its far side, y=13) and is at x=30 now
    let wall_a = reference(&before, Kind::Face, face_at(&before, [10.0, 13.0, 3.0]));
    let wall_b = reference(&before, Kind::Face, face_at(&before, [30.0, 13.0, 3.0]));
    assert_eq!(
        resolve(&wall_a, &after),
        Verdict::Kept(face_at(&after, [30.0, 13.0, 3.0]))
    );
    assert_eq!(
        resolve(&wall_b, &after),
        Verdict::Kept(face_at(&after, [10.0, 13.0, 3.0]))
    );
    // and their rims, each its own
    for (p, q) in [
        ([10.0, 13.0, 6.0], [30.0, 13.0, 6.0]),
        ([30.0, 13.0, 6.0], [10.0, 13.0, 6.0]),
    ] {
        let r = reference(&before, Kind::Edge, edge_at(&before, p));
        assert_eq!(resolve(&r, &after), Verdict::Kept(edge_at(&after, q)));
    }
}

/// An imported cube: all six faces alike, told apart only by where they
/// are, so each says it is ambiguous; the same cube read again is named
/// the same, moved or resized too, and a face is found only where it is.
#[test]
fn an_imported_cube_tells_its_alike_faces_apart_by_where_they_are() {
    let cube = block(10, 10.0, 10.0, 10.0);
    let imported = NamedShape::roots(77, cube.shape.clone()).unwrap();
    assert_unique(&imported);
    assert!(imported.faces.iter().all(|f| f.ambiguous), "all six alike");
    assert!(
        imported.edges.iter().all(|f| f.ambiguous),
        "all twelve alike"
    );
    assert!(
        imported.vertices.iter().all(|f| f.ambiguous),
        "all eight alike"
    );
    // read again: the same ids; another file: other ids
    let again = NamedShape::roots(77, cube.shape.clone()).unwrap();
    assert_eq!(imported.ids(), again.ids());
    assert_ne!(
        imported.ids(),
        NamedShape::roots(78, cube.shape.clone()).unwrap().ids()
    );
    // bigger: ids of alike elements are believed where the geometry agrees,
    // so what did not move (the corner at the origin, the three faces on
    // the axes' planes) is kept, what moved is lost, and nothing is put on
    // another corner or face
    let big = block(10, 25.0, 25.0, 25.0);
    let bigger = NamedShape::roots(77, big.shape.clone()).unwrap();
    let mut kept = 0;
    for (k, i, v) in verdicts(&imported, &bigger) {
        let r = reference(&imported, k, i);
        match v {
            Verdict::Kept(j) | Verdict::Found(j) => {
                kept += 1;
                // the cubes are built alike, so the same element is the
                // one of the same number
                assert_eq!(j, i, "{k:?}{i} of the small cube put on another: {v:?}");
                let _ = &r;
            }
            Verdict::Lost | Verdict::Ambiguous(_) => {}
            other => panic!("{k:?}{i}: {other:?}"),
        }
    }
    assert!(
        kept >= 7,
        "the origin's corner, its three edges and three faces: {kept}"
    );
    let r = reference(&imported, Kind::Face, face_at(&imported, [10.0, 5.0, 5.0]));
    // turned a quarter about Z, the face that was at +x is now at +y: the
    // reference to the +x face finds the face now at +x (the cube is its
    // own image), by id or by geometry, and never the one that was it
    let turned_cube = turned(
        5,
        &cube,
        [5.0, 5.0, 5.0],
        [0.0, 0.0, 1.0],
        std::f64::consts::FRAC_PI_2,
    );
    let t = NamedShape::roots(77, turned_cube.shape.clone()).unwrap();
    let v = resolve(&r, &t);
    assert!(
        matches!(v, Verdict::Kept(i) | Verdict::Found(i) if i == face_at(&t, [10.0, 5.0, 5.0])),
        "{v:?}"
    );
}

/// A regular hexagonal prism, imported: six side faces alike, all told
/// apart; turned by a sixth of a turn it is the same prism.
#[test]
fn a_hexagonal_prism_imported_names_its_six_sides_and_survives_a_sixth_of_a_turn() {
    let hex = |turn: f64| {
        let pts: Vec<[f64; 2]> = (0..6)
            .map(|k| {
                let a = turn + k as f64 * std::f64::consts::FRAC_PI_3;
                [10.0 * a.cos(), 10.0 * a.sin()]
            })
            .collect();
        let s = extrude(2, &sketch(&polygon(10, &pts)), 4.0);
        NamedShape::roots(5, s.shape.clone()).unwrap()
    };
    let a = hex(0.0);
    assert_unique(&a);
    let b = hex(std::f64::consts::FRAC_PI_3);
    assert_unique(&b);
    for (k, i, v) in verdicts(&a, &b) {
        assert!(
            matches!(v, Verdict::Kept(_) | Verdict::Found(_)),
            "{k:?}{i} of the hexagon: {v:?}"
        );
    }
    // by a twelfth of a turn the sides are between the old ones: the
    // reference to a side is ambiguous or found, never put on the wrong
    // side: its plane does not match another's
    let c = hex(std::f64::consts::FRAC_PI_6);
    for r in all_references(&a)
        .into_iter()
        .filter(|r| r.kind == Kind::Face)
    {
        match resolve(&r, &c) {
            Verdict::Kept(i) | Verdict::Found(i) => {
                // only the caps can be the same plane
                let s = cad_topo::signature(&c, Kind::Face, i).unwrap();
                assert!(
                    matches!(s.carrier, cad_topo::Carrier::Plane { normal, .. } if normal[2].abs() > 0.99),
                    "a side resolved to {i}: {s:?}"
                );
            }
            Verdict::Lost | Verdict::Ambiguous(_) | Verdict::Changed(_) | Verdict::Followed(_) => {}
        }
    }
}
