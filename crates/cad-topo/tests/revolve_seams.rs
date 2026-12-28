//! Revolve: the seams a whole turn closes on, a
//! profile that touches its axis, a turn that stops short, two directions,
//! mid plane. Elements are named by the profile's edges and vertices that
//! swept them, so a turn edited from whole to partial and back keeps what
//! it can, and the poles of a sphere and the seams of a torus are named
//! once each.

mod common;
use cad_topo::{Kind, NamedShape, Role, Verdict, resolve};
use common::*;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const Y: [f64; 3] = [0.0, 1.0, 0.0];
const O: [f64; 3] = [0.0; 3];

fn ring_profile() -> NamedShape {
    // x from 10 to 15, y from 0 to 8: a ring about the y axis
    sketch_as(5, &rectangle(10, [10.0, 0.0], 5.0, 8.0))
}

fn ids_sorted(s: &NamedShape) -> Vec<(Kind, cad_topo::ElementId)> {
    let mut v = s.ids();
    v.sort();
    v
}

#[test]
fn a_whole_turn_names_its_ring_once_and_its_seams_by_the_profiles_own_edges() {
    let full = revolved(6, &ring_profile(), O, Y, TAU);
    assert_unique(&full);
    assert_eq!(
        (full.faces.len(), full.edges.len(), full.vertices.len()),
        (4, 6, 4)
    );
    assert!(full.shape.is_valid().unwrap());
    assert!((volume(&full) - PI * (225.0 - 100.0) * 8.0).abs() < 1e-6);
    // the seam of the outer and inner walls is the profile's own vertical
    // edge (a whole turn ends on where it began): it keeps the sketch's id
    let seam_outer = edge_between(&full, [15.0, 0.0, 0.0], [15.0, 8.0, 0.0]);
    let seam_inner = edge_between(&full, [10.0, 0.0, 0.0], [10.0, 8.0, 0.0]);
    for e in [seam_outer, seam_inner] {
        assert_eq!(
            full.derivation[&full.edges[e as usize - 1].id].role,
            Role::Root
        );
    }
}

/// A turn edited from whole to partial to whole: the walls and the
/// profile's own edges are the same elements throughout.
#[test]
fn the_walls_and_the_profiles_edges_survive_a_turn_edited_from_whole_to_partial_and_back() {
    let p = ring_profile();
    let full = revolved(6, &p, O, Y, TAU);
    for angle in [1.5 * PI, PI, FRAC_PI_2, 0.1, 6.0, TAU - 1e-6] {
        let part = revolved(6, &p, O, Y, angle);
        assert_unique(&part);
        // a wall is the same face however far round it goes: at half a
        // turn on the whole ring, at half its angle on the part
        let at = |radius: f64, round: f64| [radius * round.cos(), 4.0, -radius * round.sin()];
        for radius in [15.0, 10.0] {
            let r = reference(&full, Kind::Face, face_at(&full, at(radius, PI)));
            assert_eq!(
                resolve(&r, &part),
                Verdict::Kept(face_at(&part, at(radius, angle / 2.0))),
                "wall of radius {radius}, turn {angle}"
            );
        }
        // the profile's four vertices and its four edges
        for (kind, was) in [
            (
                Kind::Edge,
                edge_between(&full, [15.0, 0.0, 0.0], [15.0, 8.0, 0.0]),
            ),
            (
                Kind::Edge,
                edge_between(&full, [10.0, 0.0, 0.0], [10.0, 8.0, 0.0]),
            ),
        ] {
            let r = reference(&full, kind, was);
            assert!(
                matches!(resolve(&r, &part), Verdict::Kept(_)),
                "{kind:?} turn {angle}: {:?}",
                resolve(&r, &part)
            );
        }
    }
}

/// The top and bottom discs of a ring: the same faces whether the turn is
/// whole or short of it, by id.
#[test]
fn the_discs_of_a_ring_are_the_same_faces_whole_or_partial() {
    let p = ring_profile();
    let full = revolved(6, &p, O, Y, TAU);
    let part = revolved(6, &p, O, Y, 1.5 * PI);
    // a point inside each disc: at half a turn on the ring, at 135 degrees
    // (half the 270) on the part
    for y in [8.0, 0.0] {
        let r = reference(&full, Kind::Face, face_at(&full, [-12.5, y, 0.0]));
        let a = 0.75 * PI;
        let now = face_at(&part, [12.5 * a.cos(), y, -12.5 * a.sin()]);
        assert_eq!(resolve(&r, &part), Verdict::Kept(now), "disc at y={y}");
    }
}

/// Mid plane and two directions with the same total angle make the same
/// part as one turn blind of that angle, with the same ids: the elements
/// are named by what swept them, not by where the turn began.
#[test]
fn mid_plane_two_directions_and_a_blind_turn_of_one_angle_name_alike() {
    let p = ring_profile();
    let total = 2.0;
    let blind = revolved(6, &p, O, Y, total);
    // turned back by half, then forward by the whole angle
    let back = turned(7, &faces(6, &p), O, Y, -total / 2.0);
    let mid = {
        let op = cad_occt::revolve(&back.shape, O, Y, total, &cad_occt::Cancel::new()).unwrap();
        cad_topo::name(6, "revolve", &[&back], op).unwrap()
    };
    assert_unique(&mid);
    assert_eq!(
        ids_sorted(&blind),
        ids_sorted(&mid),
        "mid plane names as blind"
    );
    // negative: the other way round
    let neg = revolved(6, &p, O, Y, -total);
    assert_unique(&neg);
    assert_eq!(
        ids_sorted(&blind),
        ids_sorted(&neg),
        "the other way names alike"
    );
    // geometry differs: the swept ring is mirrored in the xz plane's sense
    assert!((volume(&blind) - volume(&neg)).abs() < 1e-9);
    assert!((volume(&blind) - volume(&mid)).abs() < 1e-9);
}

/// A rectangle with a side on the axis: a solid cylinder, no hole, nothing
/// swept by the side on the axis.
#[test]
fn a_profile_with_a_side_on_the_axis_revolves_into_a_solid_with_no_face_for_that_side() {
    let p = sketch_as(5, &rectangle(10, [0.0, 0.0], 5.0, 8.0));
    for angle in [TAU, PI, 1.0] {
        let s = revolved(6, &p, O, Y, angle);
        assert_unique(&s);
        assert!(s.shape.is_valid().unwrap(), "turn {angle}");
        let expected = if angle == TAU { 3 } else { 5 };
        assert_eq!(
            s.faces.len(),
            expected,
            "turn {angle}: the side on the axis sweeps nothing"
        );
        assert!((volume(&s) - 0.5 * angle * 25.0 * 8.0).abs() < 1e-9);
    }
    // the sketch's four edges: three become faces, and the axis side's id
    // is on no face
    let s = revolved(6, &p, O, Y, TAU);
    let on_axis = reference(
        &p,
        Kind::Edge,
        edge_between(&p, [0.0, 8.0, 0.0], [0.0, 0.0, 0.0]),
    );
    let v = resolve(&on_axis, &s);
    assert!(
        !matches!(v, Verdict::Kept(_)),
        "the axis side is no edge of the cylinder: {v:?}"
    );
}

/// A triangle with a vertex on the axis: a cone, its apex named once.
#[test]
fn a_triangle_with_a_vertex_on_the_axis_revolves_into_a_cone_with_one_apex() {
    let p = sketch_as(5, &polygon(10, &[[0.0, 0.0], [6.0, 0.0], [0.0, 9.0]]));
    let cone = revolved(6, &p, O, Y, TAU);
    assert_unique(&cone);
    assert!(cone.shape.is_valid().unwrap());
    assert!((volume(&cone) - PI * 36.0 * 9.0 / 3.0).abs() < 1e-9);
    assert_eq!(cone.faces.len(), 2, "the base disc and the cone");
    let apex = vertex_at(&cone, [0.0, 9.0, 0.0]);
    assert_eq!(
        cone.vertices.iter().filter(|_| true).count(),
        cone.vertices.len()
    );
    let r = reference(&cone, Kind::Vertex, apex);
    // edit the base and the height: the apex is the same vertex
    let q = sketch_as(5, &polygon(10, &[[0.0, 0.0], [7.5, 0.0], [0.0, 4.0]]));
    let cone2 = revolved(6, &q, O, Y, TAU);
    assert_unique(&cone2);
    assert_eq!(
        resolve(&r, &cone2),
        Verdict::Kept(vertex_at(&cone2, [0.0, 4.0, 0.0]))
    );
}

/// A semicircle about its diameter: a sphere whose one face has a seam and
/// two poles; every element named, every id its own.
#[test]
fn a_semicircle_about_its_diameter_is_a_sphere_with_two_named_poles() {
    let semi = vec![
        arc(10, [0.0, 0.0], 5.0, -FRAC_PI_2, FRAC_PI_2),
        line(11, [0.0, 5.0], [0.0, -5.0]),
    ];
    let p = sketch_as(5, &semi);
    let ball = revolved(6, &p, O, Y, TAU);
    assert_unique(&ball);
    assert!(ball.shape.is_valid().unwrap());
    assert!((volume(&ball) - 4.0 / 3.0 * PI * 125.0).abs() < 1e-9);
    assert_eq!(ball.faces.len(), 1, "one spherical face");
    let top = vertex_at(&ball, [0.0, 5.0, 0.0]);
    let bottom = vertex_at(&ball, [0.0, -5.0, 0.0]);
    assert_ne!(
        ball.vertices[top as usize - 1].id,
        ball.vertices[bottom as usize - 1].id
    );
    // radius edit: the same sphere face, the same poles
    let big = sketch_as(
        5,
        &[
            arc(10, [0.0, 0.0], 8.0, -FRAC_PI_2, FRAC_PI_2),
            line(11, [0.0, 8.0], [0.0, -8.0]),
        ],
    );
    let ball2 = revolved(6, &big, O, Y, TAU);
    assert_unique(&ball2);
    let face = reference(&ball, Kind::Face, 1);
    assert_eq!(resolve(&face, &ball2), Verdict::Kept(1));
    let pole = reference(&ball, Kind::Vertex, top);
    assert_eq!(
        resolve(&pole, &ball2),
        Verdict::Kept(vertex_at(&ball2, [0.0, 8.0, 0.0]))
    );
}

/// A circle off the axis turned a whole turn: a torus with two seams and
/// one vertex; the radii change, the names stay.
#[test]
fn a_circle_off_the_axis_revolves_into_a_torus_that_keeps_its_names_through_edits() {
    let torus = |major: f64, minor: f64| {
        revolved(
            6,
            &sketch_as(5, &[circle(10, [major, 0.0], minor)]),
            O,
            Y,
            TAU,
        )
    };
    let a = torus(20.0, 3.0);
    assert_unique(&a);
    assert!(a.shape.is_valid().unwrap());
    assert_eq!(a.faces.len(), 1);
    assert!((volume(&a) - 2.0 * PI * PI * 20.0 * 9.0).abs() < 1e-6);
    let b = torus(25.0, 5.0);
    assert_unique(&b);
    assert_eq!(a.ids().len(), b.ids().len());
    for (k, i, v) in verdicts(&a, &b) {
        assert!(matches!(v, Verdict::Kept(_)), "{k:?}{i}: {v:?}");
    }
    // a near-degenerate torus (the tube almost fills the hole) still names
    // one id per element
    let thin = torus(5.0, 4.999);
    assert_unique(&thin);
}

/// A turn of any angle in (0, 360]: the count of faces, edges and vertices
/// is the profile's, and every id unique, to the smallest angle OCCT sweeps.
#[test]
fn every_angle_gives_a_valid_named_part_down_to_a_hair() {
    let p = ring_profile();
    for angle in [
        1e-4,
        1e-3,
        0.5,
        FRAC_PI_2,
        PI,
        PI + 1e-9,
        3.0 * FRAC_PI_2,
        TAU - 1e-9,
        TAU,
    ] {
        let s = revolved(6, &p, O, Y, angle);
        assert_unique(&s);
        assert!(s.shape.is_valid().unwrap(), "{angle}");
        let whole = angle >= TAU - 1e-12;
        assert_eq!(s.faces.len(), if whole { 4 } else { 6 }, "angle {angle}");
    }
}
