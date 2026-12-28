//! The engine's booleans on the app's OCCT (occt/README.md): what its
//! patches fix, on generated shapes.

use cad_occt::{
    Boolean, Cancel, Shape, State, boolean, fillet_radii, refine, rotation_matrix, solids::moved,
    spline_faces, unsound,
};

/// A solid of revolution whose side is a very shallow arc (radius 50 at its
/// middle and 49.98 at its ends, 240 tall: a radius of 360 m, so the side's
/// parameter, an angle, is short for its length), a cylinder of radius 50
/// and 240 tall, both with their seams on +X, and a capsule of radius 10
/// across +X at mid height, sunk 6 into them: OCCT's own, written as BRep.
const GROOVE_ACROSS_SEAM: &str = include_str!("fixtures/groove-across-seam.brep");

/// A cone (radius 60 to 40, 240 tall) and a box sunk into its side, whose
/// rim OCCT rounds into a solid its own checker refuses.
const POCKET_IN_CONE: &str = include_str!("fixtures/pocket-in-cone.brep");

/// `solid` less `tool` turned about Z and refined as a Combine refines, with
/// the edges where the cut meets the side, the solid's biggest face.
fn cut_with_rim(solid: &Shape, tool: &Shape, degrees: f64) -> (Shape, Vec<u32>) {
    let turn = rotation_matrix([0.0; 3], [0.0, 0.0, 1.0], degrees.to_radians()).unwrap();
    let tool = moved(tool, turn).unwrap();
    let cut = boolean(Boolean::Cut, &[solid], &[&tool], &Cancel::new())
        .unwrap()
        .shape;
    let cut = refine(&cut).unwrap().shape;
    let t = cut.describe().unwrap();
    let area = |f: u32| cut.face_props(f).unwrap().0;
    let side = (1..=t.faces.len() as u32)
        .max_by(|a, b| area(*a).total_cmp(&area(*b)))
        .unwrap();
    // the ends lie at the solid's bottom and top
    let inside = |f: u32| (1.0..239.0).contains(&cut.face_props(f).unwrap().1[2]);
    let mut rim: Vec<u32> = t
        .edges_of_face(side)
        .iter()
        .copied()
        .filter(|&e| {
            let beside = t.faces_of_edge(e);
            beside.len() == 2 && beside.iter().all(|&f| inside(f))
        })
        .collect();
    rim.sort_unstable();
    rim.dedup();
    assert!(!rim.is_empty(), "the cut has a rim");
    (cut, rim)
}

fn area_of(shape: &Shape) -> f64 {
    (1..=shape.describe().unwrap().faces.len() as u32)
        .map(|f| shape.face_props(f).unwrap().0)
        .sum()
}

/// How much area rounding the rim from `edge` takes off `shape`: it must
/// build, and OCCT's checker pass it.
fn area_rounded_off(shape: &Shape, edge: u32, radius: f64) -> f64 {
    let made = fillet_radii(shape, &[edge], &[radius], &[radius], &Cancel::new())
        .unwrap_or_else(|e| panic!("from edge {edge}: {e}"))
        .shape;
    assert!(made.is_valid_parallel().unwrap(), "from edge {edge}");
    area_of(shape) - area_of(&made)
}

/// occt/patches/0002: a rim the seam of a closed surface runs
/// into could not be filleted where the surface's parameter along the seam
/// is short for its length, as a revolve of a big arc's is: the fillet's
/// edge crossing the seam a few millimetres from the rim was taken for the
/// seam's end. The groove must round the same across the seam as away from
/// it, from whichever edge of its rim, the seam splitting it or not.
#[test]
fn a_rim_across_a_seam_rounds_as_it_does_elsewhere() {
    let parts = Shape::from_brep_text(GROOVE_ACROSS_SEAM)
        .unwrap()
        .children()
        .unwrap();
    let (revolve, tool) = (&parts[0], &parts[2]);
    let (far, far_rim) = cut_with_rim(revolve, tool, 40.0);
    let want = area_rounded_off(&far, far_rim[0], 2.0);
    assert!(want > 0.0);
    for degrees in [0.0, 2.0, 5.0, -5.0] {
        let (cut, rim) = cut_with_rim(revolve, tool, degrees);
        assert!(
            rim.len() > far_rim.len(),
            "{degrees}: the seam ends on the rim"
        );
        for edge in rim {
            let got = area_rounded_off(&cut, edge, 2.0);
            assert!(
                (got - want).abs() < 0.01 * want,
                "{degrees}, from edge {edge}: {got} of {want}"
            );
        }
    }
}

/// OCCT must end a seam at a vertex, so a rim a seam crosses is
/// more edges than the same rim away from it. Those read as one: however many
/// the seam makes of a rim, it reads as what the rim is elsewhere, and a pick
/// of any of them is a pick of that one.
#[test]
fn a_rim_a_seam_splits_reads_as_it_does_elsewhere() {
    let parts = Shape::from_brep_text(GROOVE_ACROSS_SEAM)
        .unwrap()
        .children()
        .unwrap();
    let tool = &parts[2];
    let read_as = |cut: &Shape, rim: &[u32]| {
        let reads = cad_occt::sketch::seam_split_edges(cut).unwrap();
        let mut read: Vec<u32> = rim.iter().map(|&e| reads[e as usize - 1]).collect();
        read.sort_unstable();
        read.dedup();
        read
    };
    for solid in [&parts[0], &parts[1]] {
        let (far, far_rim) = cut_with_rim(solid, tool, 40.0);
        let elsewhere = read_as(&far, &far_rim).len();
        for degrees in [0.0, 2.0, 5.0, -5.0] {
            let (cut, rim) = cut_with_rim(solid, tool, degrees);
            assert!(
                rim.len() > far_rim.len(),
                "{degrees}: the seam ends on the rim"
            );
            let read = read_as(&cut, &rim);
            assert_eq!(read.len(), elsewhere, "{degrees}: {rim:?} read as {read:?}");
            // every edge of a rim the seam split brings the rest of it
            let total: usize = read
                .iter()
                .map(|&e| cad_occt::sketch::rim_of(&cut, e).len())
                .sum();
            assert_eq!(total, rim.len(), "{degrees}");
        }
    }
}

/// occt/patches/0002: where a groove's wall meets its spherical end, both
/// ends of the edge between them lie on the rim. OCCT took the wrong one by
/// chance, and on this symmetric rim the fillet came out invalid or not at
/// all, at about half the turns of the groove round a cylinder, seam or no
/// seam, and depending on the edge picked.
#[test]
fn a_groove_rounds_from_any_edge_wherever_it_lies() {
    let parts = Shape::from_brep_text(GROOVE_ACROSS_SEAM)
        .unwrap()
        .children()
        .unwrap();
    let (cylinder, tool) = (&parts[1], &parts[2]);
    for degrees in [0.0, 7.0, 40.0, 95.0, 200.0] {
        let (cut, rim) = cut_with_rim(cylinder, tool, degrees);
        for edge in rim {
            assert!(area_rounded_off(&cut, edge, 2.0) > 0.0, "{degrees}");
        }
    }
}

/// A result OCCT's own checker refuses is refused, in place of a broken
/// body and everything after it building on it. This pocket's corners are
/// the case OCCT still gets wrong: if it stops, find another, or drop this.
#[test]
fn a_fillet_that_comes_out_broken_is_refused() {
    let parts = Shape::from_brep_text(POCKET_IN_CONE)
        .unwrap()
        .children()
        .unwrap();
    let (cut, rim) = cut_with_rim(&parts[0], &parts[1], 0.0);
    let radii = vec![1.5; rim.len()];
    let refused = fillet_radii(&cut, &rim, &radii, &radii, &Cancel::new())
        .map(|_| ())
        .unwrap_err();
    assert!(
        refused.to_string().contains("not a valid solid"),
        "{refused}"
    );
}

/// A solid of revolution whose side is a circular arc (radius 60 at the
/// bottom, 57 halfway and 50 at the top of 1000: a surface of revolution),
/// and a sphere of radius 10 sunk halfway into that side at height 400, its
/// seam meridian facing the solid's axis. Both made by OCCT itself
/// (BRepPrimAPI_MakeRevol, BRepPrimAPI_MakeSphere) and written as BRep: the
/// fault needs the face a primitive sphere has, and a sphere the engine
/// revolves from a half disc lays its face out otherwise.
const SPHERE_IN_SIDE: &str = include_str!("fixtures/sphere-in-revolved-side.brep");

/// Where the side is at height 400 on +X: the sphere's centre.
const SIDE_AT: f64 = 57.919970512652;

/// occt/patches/0001: OCCT intersected the sphere and the
/// surface of revolution by its analytic algorithm, and 23 of these 24
/// cuts came out invalid, their edges loose (on a real part a pattern of
/// sphere-ended tools cut nothing at some turns). Each must be valid,
/// remove what the sphere holds and keep the solid beside it.
#[test]
fn a_sphere_cuts_a_curved_side_at_every_turn() {
    let both = Shape::from_brep_text(SPHERE_IN_SIDE).unwrap();
    let parts = both.children().unwrap();
    let (solid, sphere) = (&parts[0], &parts[1]);
    for k in 0..24 {
        let angle = std::f64::consts::TAU * k as f64 / 24.0;
        let turn = rotation_matrix([0.0; 3], [0.0, 0.0, 1.0], angle).unwrap();
        let tool = moved(sphere, turn).unwrap();
        let cut = boolean(Boolean::Cut, &[solid], &[&tool], &Cancel::new())
            .unwrap()
            .shape;
        assert!(cut.is_valid_parallel().unwrap(), "turn {k}: invalid");
        let (s, c) = angle.sin_cos();
        let at = |x: f64| [c * x, s * x, 400.0];
        assert_eq!(
            cut.classify(at(SIDE_AT - 5.0), 1e-6).unwrap(),
            State::Out,
            "turn {k}: the sphere's inside kept"
        );
        assert_eq!(
            cut.classify(at(SIDE_AT - 15.0), 1e-6).unwrap(),
            State::In,
            "turn {k}: the solid beside it lost"
        );
    }
}

/// A sphere of radius 25 at the origin and a box whose near side, y = 0,
/// passes through its poles: OCCT's own, written as BRep.
const SPHERE_BY_A_BOX: &str = include_str!("fixtures/sphere-by-a-box.brep");

/// Where a cut's side passes a sphere's pole by a hair, OCCT
/// could return the sphere uncut or nothing at all, and its checker pass it.
/// With the sphere a hair off the box's side, at any turn of its seam, the cut
/// is the sphere's cap, and what it shares with the box the rest.
#[test]
fn a_cut_passing_by_a_pole_keeps_the_right_side() {
    use std::f64::consts::PI;
    let both = Shape::from_brep_text(SPHERE_BY_A_BOX).unwrap();
    let parts = both.children().unwrap();
    let (sphere, side) = (&parts[0], &parts[1]);
    let r = 25.0f64;
    for degrees in [0.0f64, 1e-4, 1.0, 30.0, 90.0, 180.0] {
        for off in [
            0.0f64, 2.5e-8, 2.5e-7, 2.5e-6, 2.5e-5, 2.5e-4, 2.5e-3, 2.5e-2, 0.25,
        ] {
            let turn = rotation_matrix([0.0; 3], [0.0, 0.0, 1.0], degrees.to_radians()).unwrap();
            let turned = moved(sphere, turn).unwrap();
            let at = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, off, 0.0, 0.0, 1.0, 0.0];
            let tool = moved(&turned, at).unwrap();
            // the sphere's part on the far side of y = 0 from the box
            let h = r - off;
            let cap = PI * h * h * (3.0 * r - h) / 3.0;
            let whole = 4.0 / 3.0 * PI * r * r * r;
            for (op, want, name) in [
                (Boolean::Cut, cap, "cut"),
                (Boolean::Common, whole - cap, "common"),
            ] {
                let made = boolean(op, &[&tool], &[side], &Cancel::new())
                    .unwrap_or_else(|e| panic!("{name} at {degrees} and {off}: {e}"))
                    .shape;
                let got = made.volume().unwrap();
                assert!(
                    (got - want).abs() < 0.005 * want,
                    "{name} at {degrees} and {off}: {got} where {want}"
                );
                assert!(
                    made.is_valid_parallel().unwrap(),
                    "{name} at {degrees} and {off}: invalid"
                );
            }
        }
    }
}

/// A cylinder of radius 60 and a loft through three circles centred on
/// its side (radii 10, 8 and 12 over a height of 1000), each circle
/// starting on the side facing the cylinder's axis, so the loft's seam
/// runs inside the cylinder. OCCT's own loft (BRepOffsetAPI_ThruSections),
/// written as BRep: its side a B-spline closed round the circles, not
/// periodic.
const LOFT_IN_SIDE: &str = include_str!("fixtures/loft-in-side.brep");

/// The cylinder less the loft, refined.
fn groove() -> Shape {
    let both = Shape::from_brep_text(LOFT_IN_SIDE).unwrap();
    let parts = both.children().unwrap();
    let (cylinder, loft) = (&parts[0], &parts[1]);
    let cut = boolean(Boolean::Cut, &[cylinder], &[loft], &Cancel::new())
        .unwrap()
        .shape;
    refine(&cut).unwrap().shape
}

/// A cut keeping the part of a closed surface across its
/// seam made two faces there, one each side of the seam, which the refine
/// left apart (a loft of closed profiles cut from a body: each groove's
/// wall two faces). A seam is no edge of what a body is made of: the
/// groove's wall is one face of the loft's surface.
#[test]
fn a_groove_across_a_lofts_seam_is_one_face() {
    let refined = groove();
    assert!(refined.is_valid_parallel().unwrap());
    // OCCT's GeomAbs_BSplineSurface
    let walls = refined
        .describe()
        .unwrap()
        .faces
        .iter()
        .filter(|f| f.surface == 6)
        .count();
    assert_eq!(walls, 1, "the groove's wall split at the loft's seam");
}

/// The groove's wall, one face across where its surface's period began,
/// is handed to Velarium for drawing inside its surface's span: it lay
/// half outside, and Velarium left that half unmeshed, holes in the
/// groove beside where the seam was.
#[test]
fn a_groove_across_a_lofts_seam_is_drawn_whole() {
    let walls = spline_faces(&groove(), 0.2);
    assert_eq!(walls.len(), 1, "the wall, Velarium's to mesh");
    let wall = &walls[0];
    for (axis, knots, degree) in [
        (0, &wall.knots_u, wall.degree[0]),
        (1, &wall.knots_v, wall.degree[1]),
    ] {
        let (from, to) = (knots[degree], knots[knots.len() - degree - 1]);
        let near = 1e-9 * (to - from);
        for p in wall.loops.iter().flatten() {
            assert!(
                from - near <= p[axis] && p[axis] <= to + near,
                "the trim at {} outside its surface's {from}..{to}",
                p[axis]
            );
        }
    }
}

/// A tube of diameter 20 swept along a curve in space, and a post of the same
/// diameter it starts on, the tube's start on the post's axis: generated, as
/// BRep.
const TUBE_ON_POST: &str = include_str!("fixtures/tube-on-post.brep");

/// OCCT's add of the two kept the post and lost the tube, its
/// cut and what they share were as wrong, and its checker passed each. They are
/// refused for what they lost, and an answer that is taken keeps what it must.
#[test]
fn a_boolean_that_loses_a_body_is_refused() {
    let p = Shape::from_brep_text(TUBE_ON_POST)
        .unwrap()
        .children()
        .unwrap();
    let (tube, post) = (&p[0], &p[1]);
    let (t, q) = (tube.volume().unwrap(), post.volume().unwrap());
    for op in [Boolean::Fuse, Boolean::Cut, Boolean::Common] {
        match boolean(op, &[tube], &[post], &Cancel::new()) {
            Ok(made) => {
                let v = made.shape.volume().unwrap();
                let fits = match op {
                    Boolean::Fuse => v >= t.max(q) && v <= t + q,
                    Boolean::Cut => v <= t && v >= t - q,
                    Boolean::Common => v <= t.min(q),
                };
                assert!(fits, "{op:?}: {v} of {t} and {q}");
            }
            Err(e) => assert!(unsound(&e), "{op:?}: {e}"),
        }
    }
}
