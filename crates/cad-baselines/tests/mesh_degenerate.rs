//! Degenerate geometry: slivers and needles
//! a million times longer than they are wide, specks and hairs smaller than
//! the tolerance, a face of no area, splines whose rows of poles collapse into
//! a point, and faces closer to one another than `Precision::Confusion()`
//! (1e-7), whose corners are merged with a comparison that is
//! not an order (`deg_*`).

use cad_baselines::mesh::MeshCase;
use cad_baselines::mesh_checks::*;
use cad_occt::{Cancel, Kind, MeshParams, mesh_shape};

/// What is special about a shape: a hair of a cylinder is meshed to a square
/// because the tolerance is five hundred times its width, a speck a million
/// millimetres out has float32 places that fall together.
fn checks(c: &MeshCase) -> Checks {
    let mut k = Checks::default();
    match c.name.as_str() {
        // float32 spaces places 0.06 apart a million out: the speck is one place
        "deg_speck_far" => {
            k.corners = false;
            k.truth = false;
        }
        // meshes coarser than the shape is thick: the square is the tolerance's
        "deg_hair_cylinder" | "deg_hair_torus" | "deg_needle_cone" => k.truth = false,
        // two micro-millimetres wide, in float32 places a micrometre apart
        "deg_ring_2e6" | "deg_tiny_hole" | "deg_needle_prism" | "deg_sliver_vertices" => {
            k.truth = false
        }
        // thinner than the tolerance: a plate's sides get no triangle, its caps lie on one another
        "deg_thin_plate_2e7" | "deg_thin_plate_1e6" => {
            k.closed = false;
            k.truth = false;
        }
        _ => {}
    }
    k
}

#[test]
fn degenerate_shapes_mesh_the_same_on_any_thread_count() {
    let problems = check_family_with("deg", checks);
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// A face of no area is a face OCCT calls valid: it has no triangle, and the
/// face beside it is meshed whole. The box is none for the one alone.
#[test]
fn a_face_of_no_area_has_no_triangles_and_leaves_its_neighbour_whole() {
    let alone = case("deg_zero_area_face").shape();
    let t = mesh_on(8, &alone, 0.05).unwrap();
    assert_eq!(t.face_corners, [0]);
    assert!(t.positions.is_empty());
    assert_eq!(t.edge_points.len(), 2, "its two edges go out and back");
    let beside = case("deg_zero_area_beside_good").shape();
    let t = mesh_on(8, &beside, 0.05).unwrap();
    assert_eq!(t.face_corners.len(), 2);
    let drawn: Vec<u32> = t.face_corners.iter().copied().filter(|&c| c > 0).collect();
    assert_eq!(
        drawn,
        [6],
        "the square is two triangles, the other none: {:?}",
        t.face_corners
    );
}

/// A polygon with needle-shaped notches (an edge 0.4 mm long in a polygon 20 m
/// across, extruded 200 m) meshes to a closed surface: the caps' triangles fill
/// the polygon once and meet the sides'. OCCT's Watson mesh of the caps overlaps
/// itself and leaves 8 edges open at every tolerance; the engine meshes
/// such a plane again with OCCT's Delabella: the app wants a mesh it can print.
#[test]
fn a_polygon_with_needle_notches_meshes_to_a_closed_surface() {
    let shape = case("deg_polygon_needles_far").shape();
    for d in [800.0, 200.0, 50.0] {
        let copy = shape.deep_copy().unwrap();
        let merged = mesh_shape(&copy, &MeshParams::freecad(d), &Cancel::new())
            .unwrap()
            .merged(0)
            .unwrap();
        let open = closed(&format!("needles at {d}"), &merged);
        assert!(open.is_empty(), "{open:?}");
    }
}

/// The raw corners of a chain of planes are the shape's vertices; the merged
/// mesh keeps some of them, each exactly as it was (no point is made up), and
/// every one it drops is within 1e-7 in every axis of one it keeps.
#[test]
fn faces_closer_than_a_tolerance_merge_into_points_that_were_there() {
    let mut chains = 0;
    for c in family("deg")
        .into_iter()
        .filter(|c| c.name.starts_with("deg_chain"))
    {
        let shape = c.shape();
        let faces = shape.count(Kind::Face) as usize;
        let vertices = shape.describe().unwrap().vertices;
        assert_eq!(
            vertices.len(),
            4 * faces,
            "{}: four corners a plane",
            c.name
        );
        for &d in &c.merged {
            let copy = shape.deep_copy().unwrap();
            let merged = mesh_shape(&copy, &MeshParams::freecad(d), &Cancel::new())
                .unwrap()
                .merged(0)
                .unwrap();
            let label = format!("{} at {}", c.name, d);
            // two triangles a face, none lost (merging never drops a facet)
            assert_eq!(merged.facets.len(), 2 * faces, "{label}");
            assert!(
                merged
                    .facets
                    .iter()
                    .flatten()
                    .all(|&i| (i as usize) < merged.points.len()),
                "{label}"
            );
            // every kept point is one of the corners, to the bit
            for p in &merged.points {
                assert!(
                    vertices.contains(p),
                    "{label}: {p:?} is no corner of any face"
                );
            }
            // every corner is a kept point or within the tolerance of one
            let near = |a: &[f64; 3], b: &[f64; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-7);
            for v in &vertices {
                assert!(
                    merged.points.iter().any(|p| near(p, v)),
                    "{label}: corner {v:?} has no point near it"
                );
            }
            assert!(
                merged.points.len() <= vertices.len() && merged.points.len() >= 4,
                "{label}"
            );
        }
        chains += 1;
    }
    assert!(chains >= 17, "{chains} chains");
}

/// Faces 1e-6 apart are faces: nothing merges, a chain of five is twenty points;
/// at 0.6e-7 apart they do, and the unmerged meshes (what the screen draws)
/// keep every face's own six corners either way.
#[test]
fn a_gap_of_a_micron_is_a_gap_and_a_gap_of_sixty_nanometres_is_not() {
    let points = |name: &str| {
        let c = case(name);
        let shape = c.shape();
        let copy = shape.deep_copy().unwrap();
        let merged = mesh_shape(&copy, &MeshParams::freecad(0.05), &Cancel::new())
            .unwrap()
            .merged(0)
            .unwrap();
        let drawn = mesh_on(8, &shape, 0.05).unwrap();
        assert!(
            drawn.face_corners.iter().all(|&n| n == 6),
            "{name}: every face two triangles, kept apart"
        );
        merged.points.len()
    };
    for axis in ["z", "x"] {
        assert_eq!(
            points(&format!("deg_chain_loose_{axis}")),
            20,
            "1e-6 apart along {axis}"
        );
        assert!(
            points(&format!("deg_chain_5_{axis}")) < 20,
            "6e-8 apart along {axis}: merged"
        );
        assert!(points(&format!("deg_chain_5_{axis}")) >= 4);
    }
    assert_eq!(
        points("deg_chain_past_tolerance_z"),
        16,
        "1.2e-7 apart along z"
    );
}

/// Which corner stands for a cluster of points within the tolerance of one
/// another depends on the order the faces come in (the sort's), so a compound
/// of the same faces in another order merges to other points.
#[test]
fn the_order_the_faces_come_in_decides_which_points_stand_for_a_cluster() {
    let merged = |name: &str| {
        let shape = case(name).shape();
        let copy = shape.deep_copy().unwrap();
        mesh_shape(&copy, &MeshParams::freecad(0.05), &Cancel::new())
            .unwrap()
            .merged(0)
            .unwrap()
    };
    let (a, b) = (merged("deg_chain_shuffled"), merged("deg_chain_reversed"));
    assert_eq!(a.facets.len(), b.facets.len());
    assert_ne!(
        (a.points.len(), &a.points),
        (b.points.len(), &b.points),
        "the same seven planes in two orders merged alike: the case shows nothing"
    );
}
