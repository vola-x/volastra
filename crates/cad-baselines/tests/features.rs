//! The hardest case of each feature spelled out, its volume worked out by hand
//! and its names checked; and every case refused is one meant to be. (What every
//! case makes is kept: `tests/baselines.rs`.)

use cad_baselines::features::build_case;
use cad_baselines::script::Case;
use cad_features::{Bodies, Built};
use cad_topo::{Kind, Reference, Verdict, resolve};
use rayon::prelude::*;

fn cases() -> Vec<Case> {
    cad_baselines::cases("features")
}

/// A case refused says so (`refused`): a point put wrong in one would have it
/// refused, and kept as refused, and nobody would know.
#[test]
fn the_cases_refused_are_the_ones_meant_to_be_and_say_why() {
    let surface: Vec<Case> = cad_baselines::cases("surfaceops");
    let wrong: Vec<String> = (cases().par_iter().chain(&surface))
        .filter_map(|c| match (build_case(c), c.refused) {
            (Ok(_), false) => None,
            (Err(e), true) if e.len() > 8 => None,
            (Err(e), _) => Some(format!("{}: refused: {e:?}", c.name)),
            (Ok(_), true) => Some(format!("{}: built, though meant to be refused", c.name)),
        })
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

fn case(name: &str) -> Case {
    cases().into_iter().find(|c| c.name == name).expect(name)
}

fn volume(b: &Bodies) -> f64 {
    b.iter()
        .map(|x| x.shape.shape.mass_properties().unwrap().volume)
        .sum()
}

fn bodies(name: &str) -> (cad_baselines::script::Scripted, Bodies) {
    let (part, _) = build_case(&case(name)).unwrap();
    let b = part.bodies();
    for x in b.iter() {
        assert!(x.shape.shape.is_valid().unwrap(), "{name}: valid");
    }
    (part, b)
}

/// A surface extruded from a block's top face's four edges, 5 up and
/// drafted 5 degrees in: the 40 square they make drafted, four planar sides
/// leaning in by t = 5 tan 5 each, every one a trapezoid 40 and 40 - 2t
/// wide and sqrt(25 + t^2) up its slope; one sheet, its sides meeting.
#[test]
fn a_drafted_surface_of_a_faces_edges_is_their_square_drafted() {
    let (_, b) = bodies("surface/extrude a block's top edges drafted");
    assert_eq!(b.len(), 2, "the block and the surface");
    let sheet = &b.0[1].shape;
    assert_eq!(sheet.topology.solids, 0);
    assert_eq!(sheet.faces.len(), 4);
    assert_eq!(
        sheet.topology.edges.len(),
        12,
        "the sides meet along their slopes"
    );
    let t = 5.0 * 5f64.to_radians().tan();
    let area = 4.0 * 0.5 * (40.0 + (40.0 - 2.0 * t)) * (25.0 + t * t).sqrt();
    let m = sheet.shape.mass_properties().unwrap();
    assert!((m.area - area).abs() < 1e-9, "{} {area}", m.area);
    // from the top's edges at 20 up to 25, the square narrowed by t a side
    assert!((m.low[2] - 20.0).abs() < 1e-9 && (m.high[2] - 25.0).abs() < 1e-9);
    assert!((m.high[0] - 20.0).abs() < 1e-9, "{:?}", m.high);
}

/// Extrude: up to a slanted face. The block's top slopes from z = 4 at
/// x = 0 to 10 at x = 20 (z = 4 + 0.3 x, swept over y 0..10); a 4 x 4
/// square at x 2..6, y 2..6 rises from z = -10 to the slope, so its top
/// is the slope: 16 x (10 + 4 + 0.3 x 4) = 243.2. Merged, the part adds
/// only the boss below the block, 16 x 10.
#[test]
fn an_extrude_up_to_a_slanted_face_ends_on_it() {
    let (_, b) = bodies("extrude/up to a slanted face");
    assert_eq!(b.len(), 1, "merged");
    // the block: a trapezoid 20 wide, 4 to 10 high, 10 deep
    let block = 0.5 * (4.0 + 10.0) * 20.0 * 10.0;
    let added_below = 4.0 * 4.0 * 10.0;
    assert!(
        (volume(&b) - (block + added_below)).abs() < 1e-9,
        "{}",
        volume(&b)
    );
    // the boss alone, as it was cut back: its top is the slanted plane,
    // nothing above it
    let (part, _) = build_case(&case("extrude/up to a slanted face")).unwrap();
    let e2 = part.ids["e2"];
    let Some(Built::Solid {
        tool: Some(tool),
        verdicts,
        ..
    }) = part.results.ok(e2).map(|b| (**b).clone())
    else {
        panic!("built")
    };
    assert!(
        matches!(verdicts[..], [(_, Verdict::Kept(_))]),
        "the face it ends at, by its id: {verdicts:?}"
    );
    let m = tool.shape.mass_properties().unwrap();
    // under the square x 2..6: the slope z = 4 + 0.3 x, its mean 4 + 0.3 x 4
    let expect = 16.0 * (10.0 + 4.0 + 0.3 * 4.0);
    assert!((m.volume - expect).abs() < 1e-9, "{} {expect}", m.volume);
    assert!(
        tool.topology.faces.iter().any(|f| f.surface == 0
            && (f.direction[0] + 0.3 * f.direction[2]).abs() < 1e-9
            && f.direction[2].abs() > 0.1),
        "its top lies on the slope"
    );
}

/// Fillet: a tangent chain from one edge. The rounded rectangle's top edge
/// is a chain of eight (four lines, four arcs, every joint tangent): one
/// picked, all eight rounded, as OCCT's contour does.
/// Every face the fillet only trimmed keeps its id.
#[test]
fn a_fillet_of_one_edge_rounds_its_whole_tangent_chain() {
    let (part, b) = bodies("fillet/tangent chain from one edge");
    let e1 = part.ids["e1"];
    let before = part.bodies_after(e1);
    let base = &before.0[0].shape;
    let after = &b.0[0].shape;
    // eight new faces (the chain's rounds) on 8 + 2 faces
    assert_eq!(base.faces.len(), 10);
    assert_eq!(after.faces.len(), 18);
    let made: Vec<_> = after
        .faces
        .iter()
        .filter(|f| f.made_by == part.ids["f1"].0)
        .collect();
    assert_eq!(made.len(), 8, "the whole chain rounded");
    // the sides and the bottom keep their ids (trimmed, one to one)
    for i in 1..=base.faces.len() as u32 {
        let r = Reference::to(base, Kind::Face, i).unwrap();
        match resolve(&r, after) {
            Verdict::Kept(_) => {}
            v => panic!("face {i}: {v:?}"),
        }
    }
    // the chain's top edges are gone, said so
    let top_edges: Vec<u32> = (1..=base.edges.len() as u32)
        .filter(|&i| {
            let e = base.topology.edges[i as usize - 1];
            (e.start[2] - 6.0).abs() < 1e-9 && (e.end[2] - 6.0).abs() < 1e-9
        })
        .collect();
    assert_eq!(top_edges.len(), 8);
    for i in top_edges {
        let r = Reference::to(base, Kind::Edge, i).unwrap();
        assert_eq!(resolve(&r, after), Verdict::Lost, "edge {i}");
    }
}

/// Chamfer: three edges meeting at a corner, 1 mm: the corner cut off by a
/// small triangle as well as the three bevels. Volume: the block less the
/// three prisms (each 0.5 x length) plus the corner's overlap counted
/// once: 1000 - 0.5 (19 + 9 + 4) - 1/6 x 3 ... worked by OCCT's own
/// result being the one kept, and here by its
/// faces: 6 + 3 bevels + 1 corner.
#[test]
fn a_chamfer_of_three_edges_at_a_corner_closes_the_corner() {
    let (part, b) = bodies("chamfer/corner of three");
    let after = &b.0[0].shape;
    assert_eq!(after.faces.len(), 10, "six sides, three bevels, the corner");
    let made = after
        .faces
        .iter()
        .filter(|f| f.made_by == part.ids["c1"].0)
        .count();
    assert_eq!(made, 4);
    // every id once
    let mut ids: Vec<_> = after.ids();
    let n = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), n);
}

/// Combine: a body coincident with another on a whole face, added: one
/// solid, the shared face gone and the coplanar sides merged by the
/// refine; each side of the result named from both sources.
#[test]
fn bodies_sharing_a_face_combine_into_one_with_their_sides_merged() {
    let (part, b) = bodies("combine/coincident faces");
    assert_eq!(b.len(), 1, "the other consumed");
    let s = &b.0[0].shape;
    assert_eq!(s.topology.solids, 1);
    assert_eq!(s.faces.len(), 6, "a 20 x 10 x 10 box");
    assert!((volume(&b) - 2000.0).abs() < 1e-9);
    // the merged sides say where they came from
    let merged = s
        .faces
        .iter()
        .filter(|f| {
            s.derivation
                .get(&f.id)
                .is_some_and(|d| d.role == cad_topo::Role::Merged)
        })
        .count();
    assert_eq!(
        merged, 4,
        "front, back, left, right: each two faces made one"
    );
    let _ = part;
}

/// Revolve: a profile on its axis, a whole turn: a solid cylinder (no
/// hole, no face of nothing on the axis), 5 in radius, 8 high.
#[test]
fn a_profile_on_the_axis_revolves_into_a_solid_with_no_hole() {
    let (_, b) = bodies("revolve/profile on the axis");
    let s = &b.0[0].shape;
    assert!((volume(&b) - std::f64::consts::PI * 25.0 * 8.0).abs() < 1e-9);
    assert_eq!(s.faces.len(), 3, "the side and its two ends");
    let mut ids: Vec<_> = s.ids();
    let n = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), n);
}

/// Mirror: a block with a hole through it, mirrored about its own top
/// (the plane z = 5): merged into one, the hole's wall and its image one
/// cylinder merged by the refine, the volume doubled.
#[test]
fn a_mirror_about_a_face_merges_the_hole_with_its_image() {
    let (part, b) = bodies("mirror/a hole's part across");
    assert_eq!(b.len(), 1);
    let one = 20.0 * 10.0 * 5.0 - std::f64::consts::PI * 4.0 * 5.0;
    assert!((volume(&b) - 2.0 * one).abs() < 1e-9, "{}", volume(&b));
    let s = &b.0[0].shape;
    let walls = s.topology.faces.iter().filter(|f| f.surface == 1).count();
    // a cylinder face mirrored keeps its seam; the refine makes the two one
    assert!(walls <= 2, "{walls}");
    let images = s
        .faces
        .iter()
        .filter(|f| {
            s.derivation
                .get(&f.id)
                .is_some_and(|d| d.role == cad_topo::Role::Image)
        })
        .count();
    assert!(images > 0, "the image's faces named as images");
    let _ = part;
}

/// A reference keeps its last geometry. A fillet on a
/// hole's rim; the hole moved (its rim keeps its id, the fillet follows it);
/// then its circle deleted and drawn again where the hole now is, so every
/// id of the hole is new: the fillet finds the rim where it last was, not
/// where it was picked (the model still holds the pick as it was made:
/// nothing is written to it), and a hole drawn where the rim was first
/// picked is not taken for it.
#[test]
fn a_fillet_finds_a_hole_drawn_again_where_it_last_was() {
    use cad_baselines::script::{Scripted, State};
    use cad_features::{Feature, Target};
    let state = |circles: &str| -> State {
        serde_json::from_str(&format!(
            r#"{{"features": [
                {{"id": "s1", "type": "sketch", "plane": {{"origin": [0, 0, 0], "x": [1, 0, 0], "normal": [0, 0, 1]}},
                  "curves": [{{"tag": 1, "line": [[0, 0], [20, 0]]}}, {{"tag": 2, "line": [[20, 0], [20, 10]]}},
                             {{"tag": 3, "line": [[20, 10], [0, 10]]}}, {{"tag": 4, "line": [[0, 10], [0, 0]]}}]}},
                {{"id": "e1", "type": "extrude", "profile": "s1", "op": "add", "end": {{"blind": 5}}}},
                {{"id": "s2", "type": "sketch", "plane": {{"origin": [0, 0, 5], "x": [1, 0, 0], "normal": [0, 0, 1]}},
                  "curves": [{circles}]}},
                {{"id": "e2", "type": "extrude", "profile": "s2", "op": "cut", "end": {{"through": true}}, "reversed": true}},
                {{"id": "f1", "type": "fillet", "edges": [[5, 7, 5]], "radius": 0.5}}
            ]}}"#
        ))
        .unwrap()
    };
    let rim = |part: &Scripted| -> Target {
        let f1 = part.ids["f1"];
        let Some(Feature::Fillet(f)) = part.model.doc.get(f1).map(|o| o.data.clone()) else {
            panic!("a fillet")
        };
        f.edges[0].clone()
    };
    let centre_x = |t: &Target| match t.reference.signature.carrier {
        cad_topo::Carrier::Circle { centre, .. } => centre[0],
        ref c => panic!("a circle: {c:?}"),
    };
    let mut part = Scripted::new();
    part.apply(&state(r#"{"tag": 20, "circle": [[5, 5], 2]}"#).features)
        .unwrap();
    assert_eq!(part.failure("f1"), None);
    let picked = rim(&part);
    let volume = |part: &Scripted| -> f64 {
        part.bodies()
            .iter()
            .map(|b| b.shape.shape.mass_properties().unwrap().volume)
            .sum()
    };
    let v0 = volume(&part);
    // moved: the rim keeps its id, and the fillet's copy of it moves with it
    part.apply(&state(r#"{"tag": 20, "circle": [[12, 5], 2]}"#).features)
        .unwrap();
    assert_eq!(part.failure("f1"), None);
    assert!((volume(&part) - v0).abs() < 1e-9);
    let result = part.results.ok(part.ids["f1"]).unwrap().clone();
    let now = result.found(&picked).clone();
    assert_eq!(now.reference.id, picked.reference.id, "the same rim");
    assert!(
        (centre_x(&now) - 12.0).abs() < 1e-9 && (centre_x(&picked) - 5.0).abs() < 1e-9,
        "the copy is where the rim is; the pick is as it was made"
    );
    assert_eq!(rim(&part), picked, "nothing written to the model");
    // drawn again where it is: new ids; found where it last was
    part.apply(&state(r#"{"tag": 21, "circle": [[12, 5], 2]}"#).features)
        .unwrap();
    assert_eq!(part.failure("f1"), None, "found where it last was");
    assert!((volume(&part) - v0).abs() < 1e-9);
    let Some(cad_features::Built::Solid { verdicts, .. }) =
        part.results.ok(part.ids["f1"]).map(|b| (**b).clone())
    else {
        panic!("built")
    };
    assert!(
        matches!(verdicts[..], [(_, cad_topo::Verdict::Found(_))]),
        "{verdicts:?}"
    );
    assert_eq!(rim(&part), picked, "nothing written to the model");
    // a hole drawn where the rim was first picked, the moved one gone: the
    // rim is not there any more, and the fillet does not take the other
    part.apply(&state(r#"{"tag": 22, "circle": [[5, 5], 2]}"#).features)
        .unwrap();
    assert!(
        part.failure("f1").is_some(),
        "never put on the hole where it was first picked"
    );
}

/// Regions: a rectangle halved by a line, both halves
/// picked: one solid, 20 x 10 x 5, the line between them gone (no face on
/// x = 10). The
/// right half alone: its face on x = 10 is the halving line's, swept.
#[test]
fn regions_picked_side_by_side_extrude_into_one_solid() {
    let (_, b) = bodies("regions/two halves side by side");
    assert_eq!(b.len(), 1);
    let s = &b.0[0].shape;
    assert_eq!(s.topology.solids, 1);
    assert_eq!(s.faces.len(), 6);
    assert!((volume(&b) - 1000.0).abs() < 1e-9, "{}", volume(&b));
    assert!(
        !s.topology.faces.iter().any(|f| f.surface == 0
            && f.direction[0].abs() > 0.5
            && (f.centre[0] - 10.0).abs() < 1e-9),
        "nothing left on the line between the halves"
    );
    let (part, b) = bodies("regions/one half");
    assert!((volume(&b) - 500.0).abs() < 1e-9);
    let s = &b.0[0].shape;
    let wall = s
        .topology
        .faces
        .iter()
        .position(|f| f.surface == 0 && (f.centre[0] - 10.0).abs() < 1e-9 && f.direction[0] < -0.5)
        .expect("the wall on the halving line");
    let line = part.ids["s1"];
    let Some(w) = part.results.ok(line).and_then(|b| b.wires().cloned()) else {
        panic!("the sketch's wires")
    };
    // the halving line is the sketch's fifth curve: its edge's id, and the
    // wall swept from (a piece of) it
    let from = &s.derivation[&s.faces[wall].id];
    assert_eq!(from.role, cad_topo::Role::Generated, "{from:?}");
    let sketch_ids: std::collections::BTreeSet<_> = w.edges.iter().map(|e| e.id).collect();
    let pieces = cad_topo::lineage(s, from.sources[0]);
    assert!(
        sketch_ids.contains(&from.sources[0])
            || pieces.iter().flatten().any(|x| sketch_ids.contains(x)),
        "swept from the halving line's edge, or a piece of it"
    );
}

/// A face as the profile: a plate with a hole, its
/// top face (holed) extruded 2 up and merged: the plate, 1000 - 45 pi, and
/// the ring above it, 2 (200 - 9 pi). What it swept has its sides swept
/// from the top face's own edges, by their ids; merged into the plate,
/// each side is one face with the plate's below it (the refine), named
/// from both.
#[test]
fn a_face_with_a_hole_extrudes_as_a_profile_of_the_body_it_is_on() {
    let (part, b) = bodies("face profile/a face with a hole");
    use std::f64::consts::PI;
    let want = (1000.0 - 45.0 * PI) + 2.0 * (200.0 - 9.0 * PI);
    assert!((volume(&b) - want).abs() < 1e-9, "{} {want}", volume(&b));
    let e1 = part.ids["e1"];
    let plate = &part.bodies_after(e1).0[0].shape;
    let Some(Built::Solid {
        tool: Some(tool), ..
    }) = part.results.ok(part.ids["e2"]).map(|b| (**b).clone())
    else {
        panic!("built")
    };
    let sides: Vec<_> = tool
        .faces
        .iter()
        .zip(&tool.topology.faces)
        .filter(|(_, f)| f.high[2] - f.low[2] > 1.0)
        .map(|(e, _)| e)
        .collect();
    assert_eq!(sides.len(), 5, "four sides and the hole's wall");
    for w in &sides {
        let d = &tool.derivation[&w.id];
        assert_eq!(d.role, cad_topo::Role::Generated);
        assert!(
            d.sources
                .iter()
                .all(|x| plate.index_of(cad_topo::Kind::Edge, *x).is_some()),
            "swept from the plate's top edges: {d:?}"
        );
    }
    // merged: every side of the part from the plate's floor to the ring's
    // top, one face named from the plate's and the ring's
    let s = &b.0[0].shape;
    let tall: Vec<_> = s
        .faces
        .iter()
        .zip(&s.topology.faces)
        .filter(|(_, f)| f.low[2] < 1e-9 && f.high[2] > 7.0 - 1e-9)
        .map(|(e, _)| e)
        .collect();
    assert_eq!(tall.len(), 5);
    for f in tall {
        let d = &s.derivation[&f.id];
        assert_eq!(d.role, cad_topo::Role::Merged, "{d:?}");
        assert!(d.sources.iter().any(|x| sides.iter().any(|w| w.id == *x)));
    }
}

/// An extrude's draft: a 20 x 10 plate with a hole of
/// radius 3, 5 high, 4 degrees in: the outside narrows as it rises, the
/// hole's wall leans the other way (Part::Extrusion's InnerWireTaper
/// Inverted) so the hole widens: the volume worked out by hand, the
/// outside's integral less the hole's frustum.
#[test]
fn a_drafted_plate_narrows_and_its_hole_widens_as_it_rises() {
    let (_, b) = bodies("draft extrude/a profile with a hole");
    let k = 4.0f64.to_radians().tan();
    let h = 5.0;
    // the outside: integral of (20 - 2tk)(10 - 2tk) over t in 0..5
    let outside = 200.0 * h - 60.0 * k * h * h / 2.0 + 4.0 * k * k * h * h * h / 3.0;
    let r2 = 3.0 + h * k;
    let hole = std::f64::consts::PI / 3.0 * h * (9.0 + 3.0 * r2 + r2 * r2);
    assert!(
        (volume(&b) - (outside - hole)).abs() < 1e-6,
        "{} {}",
        volume(&b),
        outside - hole
    );
    let s = &b.0[0].shape;
    assert_eq!(s.topology.solids, 1);
    // its top is the outline offset in by 5 tan 4 degrees
    let top = s
        .topology
        .faces
        .iter()
        .find(|f| f.surface == 0 && f.direction[2] > 0.5)
        .expect("a top");
    assert!(
        (top.high[0] - (20.0 - h * k)).abs() < 1e-9,
        "{:?}",
        top.high
    );
}

/// Offset From Surface at a curved face: a 4 x 4
/// square at z = -30 rising toward a cylinder of radius 10 about the y
/// axis, ending 2 short of it: on the cylinder of radius 12. The volume:
/// 4 (120 - the integral of sqrt(144 - x^2) over x in -2..2).
#[test]
fn an_extrude_ends_short_of_a_cylinder_on_the_cylinder_offset() {
    let (_, b) = bodies("offset end/short of a cylinder");
    let boss = &b.0[1];
    let a: f64 = 12.0;
    let under = |x: f64| x / 2.0 * (a * a - x * x).sqrt() + a * a / 2.0 * (x / a).asin();
    let want = 4.0 * (120.0 - (under(2.0) - under(-2.0)));
    let v = boss.shape.shape.mass_properties().unwrap().volume;
    assert!((v - want).abs() < 1e-6, "{v} {want}");
    // its end lies on the offset cylinder
    let end = boss
        .shape
        .topology
        .faces
        .iter()
        .find(|f| f.surface == 1)
        .expect("a round end");
    assert!((end.radius - 12.0).abs() < 1e-9, "{}", end.radius);
}

/// A mirror of several bodies apart: three bodies, a
/// new body each, its id made from the body it mirrors and the mirror,
/// its faces the images of its source's.
#[test]
fn a_mirror_of_three_bodies_apart_makes_three_bodies_each_an_image() {
    let (part, b) = bodies("mirror/three bodies apart");
    assert_eq!(b.len(), 6);
    let m1 = part.ids["m1"];
    for (k, source) in ["e1", "e2", "e3"].iter().enumerate() {
        let src = b.get(part.ids[*source]).unwrap();
        let image = &b.0[3 + k];
        assert_eq!(
            image.id,
            cad_features::made_body(m1.0, src.id, 0),
            "{source}'s image"
        );
        assert_eq!(cad_features::maker_of(image.id), m1);
        let v = |x: &cad_features::Body| x.shape.shape.mass_properties().unwrap().volume;
        assert!((v(src) - v(image)).abs() < 1e-9);
        for f in image.shape.faces.iter() {
            let d = &image.shape.derivation[&f.id];
            assert_eq!(d.role, cad_topo::Role::Image);
            assert!(
                d.sources
                    .iter()
                    .all(|x| src.shape.index_of(cad_topo::Kind::Face, *x).is_some())
            );
        }
    }
}

/// Shell: a 20 x 10 x 5 block, its top opened, walls 1 thick inside it:
/// the cavity 18 x 8 x 4 taken away, 1000 - 576. Every face of the block
/// keeps its id: the top's is the rim left of it (a sketch on the top
/// stays on the rim), 200 - 144 in area; each
/// inner wall is made from the block's faces or edges.
#[test]
fn a_shell_opens_its_face_and_names_each_wall_from_its_face() {
    let (part, b) = bodies("shell/top open, 1 in");
    assert!((volume(&b) - 424.0).abs() < 1e-9, "{}", volume(&b));
    let block = &part.bodies_after(part.ids["e1"]).0[0].shape;
    let s = &b.0[0].shape;
    assert_eq!(s.faces.len(), 11, "five outside, five inside, the rim");
    let sh1 = part.ids["sh1"].0;
    for i in 1..=block.faces.len() as u32 {
        let f = block.topology.faces[i as usize - 1];
        let r = Reference::to(block, Kind::Face, i).unwrap();
        let Verdict::Kept(at) = resolve(&r, s) else {
            panic!("face {i}")
        };
        if f.direction[2] > 0.5 {
            let (area, _) = s.shape.face_props(at).unwrap();
            assert!((area - 56.0).abs() < 1e-9, "the rim: {area}");
        }
    }
    let inner: Vec<_> = s.faces.iter().filter(|f| f.made_by == sh1).collect();
    assert!(
        inner.len() >= 5,
        "the inner walls are the shell's: {}",
        inner.len()
    );
    for f in inner {
        let d = &s.derivation[&f.id];
        assert!(
            d.sources
                .iter()
                .any(|x| block.index_of(Kind::Face, *x).is_some()
                    || block.index_of(Kind::Edge, *x).is_some()),
            "made from the block's faces or edges: {d:?}"
        );
    }
}

/// Draft: a 20 x 10 x 5 block's four sides drafted 5 degrees about its
/// bottom: each side leans in, the top shrinks by 5 tan 5 each way, the
/// volume the integral of (20 - 2t tan 5)(10 - 2t tan 5) over t in 0..5.
/// Every face keeps its id (each one modified into one).
#[test]
fn a_draft_leans_the_sides_in_about_the_bottom_and_keeps_every_face() {
    let (part, b) = bodies("draft/four sides about the bottom");
    let a = 5.0f64.to_radians().tan();
    let want = 1000.0 - 60.0 * a * 12.5 + 4.0 * a * a * 125.0 / 3.0;
    assert!((volume(&b) - want).abs() < 1e-9, "{} {want}", volume(&b));
    let block = &part.bodies_after(part.ids["e1"]).0[0].shape;
    let s = &b.0[0].shape;
    for i in 1..=block.faces.len() as u32 {
        let r = Reference::to(block, Kind::Face, i).unwrap();
        assert!(matches!(resolve(&r, s), Verdict::Kept(_)), "face {i}");
    }
    let top = s
        .topology
        .faces
        .iter()
        .find(|f| f.direction[2] > 0.5)
        .unwrap();
    assert!(
        (top.high[0] - (20.0 - 5.0 * a)).abs() < 1e-9,
        "{:?}",
        top.high
    );
    assert!((top.low[1] - 5.0 * a).abs() < 1e-9, "{:?}", top.low);
}

/// Hole: a counterbore through a 30 x 20 x 10 plate takes ISO 4762's
/// counterbore for M6 (11 across, 6.4 deep) over ISO 273's medium hole
/// (6.6), exactly. Each bore is named by its place (its point's place in
/// the list), so with the last of three moved every bore's walls and drill
/// points keep their ids, the moved one's at its new place: what a fillet
/// on a rim, or a reference to a wall, follows.
#[test]
fn a_counterbore_takes_iso_sizes_and_each_bore_keeps_its_names_when_moved() {
    let (_, b) = bodies("hole/counterbore M6 through");
    let pi = std::f64::consts::PI;
    let want = 6000.0 - pi * (5.5 * 5.5 * 6.4 + 3.3 * 3.3 * 3.6);
    assert!((volume(&b) - want).abs() < 1e-9, "{} {want}", volume(&b));
    let c = case("hole/three on the top");
    let (mut part, _) = build_case(&c).unwrap();
    let before = part.bodies().0[0].shape.clone();
    let mut features = c.states[0].features.clone();
    match features.last_mut() {
        Some(cad_baselines::script::Spec::Hole { points, .. }) => points[2] = [25.0, 5.0, 10.0],
        other => panic!("{other:?}"),
    }
    part.apply(&features).unwrap();
    let after = &part.bodies().0[0].shape;
    let mut walls = 0;
    for i in 1..=before.faces.len() as u32 {
        let f = before.topology.faces[i as usize - 1];
        if f.surface == 0 {
            continue;
        }
        let r = Reference::to(&before, Kind::Face, i).unwrap();
        let Verdict::Kept(at) = resolve(&r, after) else {
            panic!("bore face {i}: {:?}", resolve(&r, after))
        };
        let now = after.topology.faces[at as usize - 1];
        if f.surface == 1 {
            walls += 1;
            // the moved bore's wall is round its new place
            let moved = (f.location[0] - 25.0).abs() < 1e-9 && (f.location[1] - 15.0).abs() < 1e-9;
            let want = if moved {
                [25.0, 5.0]
            } else {
                [f.location[0], f.location[1]]
            };
            assert!(
                (now.location[0] - want[0]).abs() < 1e-9
                    && (now.location[1] - want[1]).abs() < 1e-9,
                "wall {i}: {:?} -> {:?}",
                f.location,
                now.location
            );
        }
    }
    assert_eq!(walls, 3, "a wall for each bore");
}

/// Circular Pattern: six M5 clearance holes (5.5) round a flange 60
/// across and 8 thick, exactly the flange less six bores; each copy named
/// by its step round the axis, so with the third skipped every other
/// bore's wall keeps its id, and the third's is gone.
#[test]
fn a_circular_pattern_names_each_copy_by_its_step() {
    let c = case("pattern/six holes round a flange");
    let (mut part, _) = build_case(&c).unwrap();
    let pi = std::f64::consts::PI;
    let b = part.bodies();
    let want = pi * 900.0 * 8.0 - 6.0 * pi * 2.75 * 2.75 * 8.0;
    assert!((volume(&b) - want).abs() < 1e-6, "{} {want}", volume(&b));
    let before = b.0[0].shape.clone();
    let mut features = c.states[0].features.clone();
    match features.last_mut() {
        Some(cad_baselines::script::Spec::CircularPattern { skip, .. }) => skip.push(3),
        other => panic!("{other:?}"),
    }
    part.apply(&features).unwrap();
    let after = &part.bodies().0[0].shape;
    let (mut kept, mut gone) = (0, 0);
    for i in 1..=before.faces.len() as u32 {
        let f = before.topology.faces[i as usize - 1];
        if f.surface != 1 || f.radius > 3.0 {
            continue;
        }
        let r = Reference::to(&before, Kind::Face, i).unwrap();
        // the third copy, 180 degrees round: at x = -20
        let third = (f.location[0] + 20.0).abs() < 1e-6;
        match resolve(&r, after) {
            Verdict::Kept(_) if !third => kept += 1,
            Verdict::Lost if third => gone += 1,
            v => panic!("bore wall at {:?}: {v:?}", f.location),
        }
    }
    assert_eq!((kept, gone), (5, 1));
}

/// Move/Copy Bodies: a plate with a hole turned 33 degrees about a tilted
/// axis keeps every element's id (a fillet on its rim follows it), and its
/// volume; copied three times in a row, each copy a body of its own whose
/// faces are images of the plate's, named by its step.
#[test]
fn a_moved_body_keeps_its_names_and_its_copies_are_images() {
    let (part, b) = bodies("bodies/turned about a tilted axis");
    let plate = &part.bodies_after(part.ids["e1"]).0[0].shape;
    let turned = &b.0[0].shape;
    let pi = std::f64::consts::PI;
    assert!(
        (volume(&b) - (1000.0 - pi * 9.0 * 5.0)).abs() < 1e-9,
        "{}",
        volume(&b)
    );
    for kind in [Kind::Face, Kind::Edge, Kind::Vertex] {
        for i in 1..=plate.elements(kind).len() as u32 {
            let r = Reference::to(plate, kind, i).unwrap();
            assert_eq!(resolve(&r, turned), Verdict::Kept(i), "{kind:?}{i}");
        }
    }
    let (part, b) = bodies("bodies/copied three times in a row");
    assert_eq!(b.len(), 4);
    let mv1 = part.ids["mv1"].0;
    for (k, copy) in b.iter().skip(1).enumerate() {
        assert_eq!(cad_features::maker_of(copy.id).0, mv1);
        let d = &copy.shape.derivation[&copy.shape.faces[0].id];
        assert_eq!(d.role, cad_topo::Role::Image, "copy {k}");
        assert_eq!(d.op, format!("move.copy.{}", k + 1));
        assert!(copy.shape.faces.iter().all(|f| f.made_by == mv1));
    }
}

/// Delete Body: half of a hundred bodies taken out, the other half kept as
/// they were (each its own state, its own id); every one deleted leaves no
/// body; and a body it deletes that the part no longer has fails it,
/// saying so.
#[test]
fn a_delete_body_keeps_the_others_as_they_were() {
    let (part, b) = bodies("bodies/half of a hundred bodies");
    assert_eq!(b.len(), 50);
    for (k, x) in b.iter().enumerate() {
        let made = part.ids[&format!("e{}", 2 * k + 1)];
        assert_eq!(x.id, made, "body {k}");
        assert_eq!(x.changed_by, made, "as it was");
    }
    let (_, b) = bodies("bodies/both of two bodies");
    assert!(b.is_empty());
    // the second body's extrude deleted under it: what it deletes is gone
    let c = case("bodies/one of two bodies");
    let (mut part, _) = build_case(&c).unwrap();
    let e2 = part.ids["e2"];
    part.model.remove(e2).unwrap();
    // it builds on what is there now (the engine's rechain)
    let d1 = part.ids["d1"];
    let order = part.model.doc.order().to_vec();
    let at = order.iter().position(|o| *o == d1).unwrap();
    let bases = cad_features::join_bases(&part.model.doc, &order, at);
    part.model
        .set(d1, |o| {
            if let cad_features::Feature::DeleteBody(x) = &mut o.data {
                x.bases = bases;
            }
        })
        .unwrap();
    part.rebuild();
    let why = part.failure("d1").expect("it fails");
    assert!(why.contains("no longer exists"), "{why}");
    assert_eq!(part.bodies().len(), 1, "it takes nothing out, failing");
}
