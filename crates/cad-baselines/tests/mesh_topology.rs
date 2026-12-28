//! Topology: shells open, a face with two
//! hundred holes, faces two solids share (merged twice), solids with a cavity and a ball floating in it, wires, edges and
//! vertices with no face, compounds of all of them and compounds of nothing
//! (`topo_*`). The merged meshes say what the topology
//! says: where a shell is open, which side a cavity faces.

use cad_baselines::mesh::MeshCase;
use cad_baselines::mesh_checks::*;
use cad_occt::{Cancel, Kind, Merged, MeshParams, mesh_shape};
use std::collections::{BTreeMap, BTreeSet};

fn checks(c: &MeshCase) -> Checks {
    let mut k = Checks::default();
    if matches!(
        c.name.as_str(),
        "topo_shared_face"
            | "topo_shared_face_three"
            | "topo_shared_cylinder_on_box"
            | "topo_compsolid"
    ) {
        // a face two solids share is one face in the shape's map and two in
        // the explorer `Shape.tessellate` walks: the drawn mesh has it once
        // and the merged mesh twice, neither the exact area nor a closed surface
        k.closed = false;
        k.exact_area = false;
    }
    k
}

#[test]
fn every_topology_meshes_the_same_on_any_thread_count() {
    let problems = check_family_with("topo", checks);
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

fn merged_of(shape: &cad_occt::Shape, d: f64) -> Merged {
    let copy = shape.deep_copy().unwrap();
    mesh_shape(&copy, &MeshParams::freecad(d), &Cancel::new())
        .unwrap()
        .merged(0)
        .unwrap()
}

/// The edges that only one triangle has: a mesh with none is closed.
fn boundary(m: &Merged) -> Vec<(u32, u32)> {
    let mut edges = BTreeSet::new();
    for f in &m.facets {
        for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
            edges.insert((a, b));
        }
    }
    edges
        .iter()
        .filter(|(a, b)| !edges.contains(&(*b, *a)))
        .copied()
        .collect()
}

/// Triangles joined by an edge, as groups of facet numbers.
fn components(m: &Merged) -> Vec<Vec<usize>> {
    let mut parent: Vec<usize> = (0..m.points.len()).collect();
    fn find(p: &mut [usize], x: usize) -> usize {
        let mut r = x;
        while p[r] != r {
            r = p[r];
        }
        let mut y = x;
        while p[y] != r {
            let next = p[y];
            p[y] = r;
            y = next;
        }
        r
    }
    for f in &m.facets {
        for k in 1..3 {
            let (a, b) = (
                find(&mut parent, f[0] as usize),
                find(&mut parent, f[k] as usize),
            );
            parent[a] = b;
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, f) in m.facets.iter().enumerate() {
        let r = find(&mut parent, f[0] as usize);
        groups.entry(r).or_default().push(i);
    }
    groups.into_values().collect()
}

fn volume_of(m: &Merged, facets: &[usize]) -> f64 {
    let fs: Vec<[u32; 3]> = facets.iter().map(|&i| m.facets[i]).collect();
    signed_volume(&m.points, &fs)
}

/// A shell with a face missing is open exactly where the face was: the
/// merged mesh has boundary edges and they are the missing face's rim.
#[test]
fn an_open_shell_is_open_at_the_missing_face_and_nowhere_else() {
    // a box without a face: the four edges of its rim, in one plane, a loop
    let m = merged_of(&case("topo_open_box").shape(), 0.05);
    let rim = boundary(&m);
    assert_eq!(rim.len(), 4, "{rim:?}");
    let planes: BTreeSet<i64> = rim
        .iter()
        .flat_map(|e| [e.0, e.1])
        .map(|p| (m.points[p as usize][2] * 1e6) as i64)
        .collect();
    assert_eq!(planes.len(), 1, "the rim lies in one plane: {planes:?}");
    let mut ends: BTreeMap<u32, usize> = BTreeMap::new();
    for e in &rim {
        *ends.entry(e.0).or_default() += 1;
        *ends.entry(e.1).or_default() += 1;
    }
    assert!(
        ends.values().all(|&n| n == 2),
        "a loop: every rim point has two rim edges"
    );
    // a cup (a cylinder's side and one end): the open end's circle, in a plane
    for d in [0.05, 0.005] {
        let m = merged_of(&case("topo_open_cylinder").shape(), d);
        let rim = boundary(&m);
        assert!(rim.len() > 100, "{d}: a circle of {} segments", rim.len());
        let z: BTreeSet<i64> = rim
            .iter()
            .flat_map(|e| [e.0, e.1])
            .map(|p| (m.points[p as usize][2] * 1e6).round() as i64)
            .collect();
        assert!(
            z.len() == 1 && (z.contains(&0) || z.contains(&9_000_000)),
            "{d}: the rim at an end of the cylinder: {z:?}"
        );
    }
    // a bowl of a sphere: its rim a circle at one height
    let m = merged_of(&case("topo_open_sphere").shape(), 0.05);
    let z: BTreeSet<i64> = boundary(&m)
        .iter()
        .flat_map(|e| [e.0, e.1])
        .map(|p| (m.points[p as usize][2] * 1e3).round() as i64)
        .collect();
    assert_eq!(z.len(), 1, "the bowl's rim: {z:?}");
}

/// A block with a closed cavity is a solid of two shells; the cavity's
/// wall is wound the other way, into the cavity and out of the material. The
/// ball in the cavity is a third closed surface wound outward.
#[test]
fn a_cavity_is_a_closed_surface_wound_inward_and_a_ball_in_it_one_wound_outward() {
    let m = merged_of(&case("topo_cavity").shape(), 0.05);
    assert!(boundary(&m).is_empty(), "closed");
    let parts = components(&m);
    assert_eq!(parts.len(), 2, "the block and its cavity");
    let mut volumes: Vec<f64> = parts.iter().map(|p| volume_of(&m, p)).collect();
    volumes.sort_by(f64::total_cmp);
    assert!(
        (volumes[0] + 512.0).abs() < 1e-6,
        "the cavity, 8 x 8 x 8, wound inward: {volumes:?}"
    );
    assert!((volumes[1] - 8000.0).abs() < 1e-6, "the block: {volumes:?}");
    // the material is the difference, as the exact volume says
    let exact = case("topo_cavity")
        .shape()
        .mass_properties()
        .unwrap()
        .volume;
    assert!(
        (volumes[0] + volumes[1] - exact).abs() < 1e-6,
        "{volumes:?} against {exact}"
    );

    let ball = case("topo_ball_in_cavity").shape();
    for d in [0.05, 0.01] {
        let m = merged_of(&ball, d);
        assert!(boundary(&m).is_empty(), "{d}: closed");
        let parts = components(&m);
        assert_eq!(parts.len(), 3, "{d}: block, cavity, ball");
        let mut v: Vec<f64> = parts.iter().map(|p| volume_of(&m, p)).collect();
        v.sort_by(f64::total_cmp);
        let sphere = 4.0 / 3.0 * std::f64::consts::PI * 27.0;
        assert!((v[0] + 512.0).abs() < 1e-6, "{d}: {v:?}");
        assert!(
            v[1] > 0.97 * sphere && v[1] < sphere,
            "{d}: the ball {} of {sphere}",
            v[1]
        );
        assert!((v[2] - 8000.0).abs() < 1e-6, "{d}: {v:?}");
    }
}

/// A face two solids share: one face of the shape (drawn once), two faces
/// to the explorer `Shape.tessellate` walks (written twice, wound opposite
/// ways), so that each solid is closed alone and the files hold both.
#[test]
fn a_face_two_solids_share_is_drawn_once_and_written_twice_the_opposite_ways_round() {
    for (name, solids, shared) in [
        ("topo_shared_face", 2usize, 1usize),
        ("topo_shared_face_three", 3, 2),
    ] {
        let c = case(name);
        let shape = c.shape();
        // 6 faces a box, a shared one counted once
        assert_eq!(
            shape.count(Kind::Face) as usize,
            6 * solids - shared,
            "{name}"
        );
        let drawn = mesh_on(8, &shape, 0.05).unwrap();
        assert_eq!(
            drawn.triangles(),
            2 * (6 * solids - shared),
            "{name}: each face of the shape once"
        );
        let merged = merged_of(&shape, 0.05);
        assert_eq!(
            merged.facets.len(),
            2 * 6 * solids,
            "{name}: each face the explorer meets, the shared ones twice"
        );
        // the shared faces' triangles come twice, wound opposite ways
        let mut seen: BTreeMap<[u32; 3], Vec<[u32; 3]>> = BTreeMap::new();
        for f in &merged.facets {
            let mut key = *f;
            key.sort();
            seen.entry(key).or_default().push(*f);
        }
        let twice: Vec<_> = seen.values().filter(|v| v.len() == 2).collect();
        assert_eq!(
            twice.len(),
            2 * shared,
            "{name}: two triangles to a shared square"
        );
        for pair in &twice {
            let (a, b) = (pair[0], pair[1]);
            // the same three points, in the opposite cyclic order
            let reverse = [b[0], b[2], b[1]];
            assert!(
                (0..3).any(|r| (0..3).all(|k| a[k] == reverse[(k + r) % 3])),
                "{name}: {a:?} and {b:?}"
            );
        }
        // each solid alone is closed and 10 x 10 x 10; together they hold both
        let parts = shape.children().unwrap();
        assert_eq!(parts.len(), solids, "{name}");
        let mut total = 0.0;
        for (i, s) in parts.iter().enumerate() {
            let m = merged_of(s, 0.05);
            assert!(boundary(&m).is_empty(), "{name}: solid {i} closed");
            let v = signed_volume(&m.points, &m.facets);
            assert!((v - 1000.0).abs() < 1e-6, "{name}: solid {i} holds {v}");
            total += v;
        }
        let both = signed_volume(&merged.points, &merged.facets);
        assert!(
            (both - total).abs() < 1e-6,
            "{name}: {both} against {total}"
        );
    }
}

/// A plate with two hundred holes is one face of two hundred and one wires:
/// its mesh leaves every hole open (no triangle's middle inside one), keeps
/// every hole's rim, and has the area of the plate less the holes.
#[test]
fn a_face_with_two_hundred_holes_leaves_every_hole_open() {
    let c = case("topo_holes_200");
    let shape = c.shape();
    assert_eq!(shape.count(Kind::Face), 1);
    let t = shape.describe().unwrap();
    assert_eq!(
        (t.edges.len(), t.vertices.len(), t.wires),
        (204, 204, 201),
        "an outline of four lines and 200 circles of one edge"
    );
    for d in [1.0] {
        let m = mesh_on(8, &shape, d).unwrap();
        assert_eq!(m.edge_points.len(), t.edges.len());
        // no triangle's middle is inside a hole (r = 0.35 at (0.5 + i, 0.5 + j)): its chord polygon is
        // inside the circle by its apothem, which no mesh of 8 or more sides takes under 0.92 r
        for k in 0..m.triangles() {
            let mut mid = [0.0f64; 2];
            for j in 0..3 {
                mid[0] += m.positions[9 * k + 3 * j] as f64 / 3.0;
                mid[1] += m.positions[9 * k + 3 * j + 1] as f64 / 3.0;
            }
            let (ci, cj) = (
                (mid[0] - 0.5).round().clamp(0.0, 9.0),
                (mid[1] - 0.5).round().clamp(0.0, 19.0),
            );
            let r = ((mid[0] - 0.5 - ci).powi(2) + (mid[1] - 0.5 - cj).powi(2)).sqrt();
            assert!(
                r > 0.25,
                "{d}: triangle {k}'s middle {mid:?} is {r} from a hole's centre"
            );
        }
        // 200 x 200 mm less 200 discs, to what the polygon of a rim is
        let plate = 10.0 * 20.0 - 200.0 * std::f64::consts::PI * 0.35 * 0.35;
        let area = mesh_area(&m);
        assert!(
            (area - plate).abs() < 0.05 * plate,
            "{d}: area {area} of {plate}"
        );
    }
}

/// Wires, edges and vertices alone have no triangle: their box is their
/// polygons' (a free edge's three-dimensional polygon) or their points, and
/// a compound of all kinds holds each in its box.
#[test]
fn edges_and_vertices_with_no_face_are_a_box_and_no_triangle() {
    let one = mesh_on(8, &case("topo_vertex_alone").shape(), 0.05).unwrap();
    assert_eq!(one.bbox, Some([[1.0, 2.0, 3.0], [1.0, 2.0, 3.0]]));
    assert_eq!(one.vertex_positions, [1.0, 2.0, 3.0]);
    assert!(
        one.positions.is_empty() && one.edge_positions.is_empty() && one.face_corners.is_empty()
    );
    let three = mesh_on(8, &case("topo_vertices_alone").shape(), 0.05).unwrap();
    assert_eq!(three.bbox, Some([[0.0, 0.0, 0.0], [5.0, 5.0, 5.0]]));
    assert_eq!(three.vertex_positions.len(), 9);
    let wire = mesh_on(8, &case("topo_wire_alone").shape(), 0.05).unwrap();
    assert_eq!(wire.bbox, Some([[0.0, 0.0, 0.0], [8.0, 6.0, 0.0]]));
    assert_eq!(
        wire.edge_points,
        [2, 2, 2, 2],
        "four straight edges, two points each"
    );
    // a free arc and a spline: the box is the polygons', inside the curves' own
    let arcs = mesh_on(8, &case("topo_edges_alone").shape(), 0.05).unwrap();
    let [lo, hi] = arcs.bbox.expect("a box");
    assert!(
        lo[2] >= 0.0 && hi[2] <= 5.0 && lo[0] >= -3.0 && hi[0] <= 9.0,
        "{lo:?} {hi:?}"
    );
    // a compound of a solid, a shell, a face, two edges and a vertex
    let mixed = mesh_on(8, &case("topo_mixed_compound").shape(), 0.05).unwrap();
    let [lo, hi] = mixed.bbox.expect("a box");
    assert!(
        hi[2] >= 12.0 - 1e-5 && hi[0] >= 12.0 - 1e-5 && hi[1] >= 12.0 - 1e-5,
        "the free edges are in the box: {lo:?} {hi:?}"
    );
    for p in mixed.vertex_positions.chunks(3) {
        assert!(
            (0..3).all(|k| p[k] as f64 >= lo[k] - 1e-5 && p[k] as f64 <= hi[k] + 1e-5),
            "vertex {p:?} outside {lo:?} {hi:?}"
        );
    }
    // nothing at all: no box, no anything
    for name in ["topo_empty_compound", "topo_compound_of_empties"] {
        let t = mesh_on(8, &case(name).shape(), 0.05).unwrap();
        assert_eq!(t, cad_occt::Tessellation::default(), "{name}");
        assert!(t.bbox.is_none());
    }
}
