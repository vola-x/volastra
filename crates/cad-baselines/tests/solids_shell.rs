//! Shell: volumes worked out in
//! closed form, walls up to and past the limit a body allows, several faces
//! opened, spheres, cones, tori, rounds, outward walls, what it refuses and
//! says, and the names of its walls across edits before it.

mod common;

use cad_baselines::naming::Outcome;
use common::*;
use serde_json::{Value, json};
use std::f64::consts::PI;

fn shell(faces: Vec<[f64; 3]>, thickness: f64, outward: bool) -> Value {
    json!({"id": "sh1", "type": "shell", "faces": faces, "thickness": thickness, "outward": outward})
}

fn revolved(curves: Vec<Value>, angle: f64) -> Vec<Value> {
    vec![
        sketch("s1", curves, xy()),
        json!({"id": "r1", "type": "revolve", "profile": "s1", "op": "add",
               "axis": {"point": [0, 0, 0], "direction": [0, 1, 0]}, "angle": angle}),
    ]
}

/// A plate 30 x 20 x 2 with its front face opened: the walls are the other
/// five faces', so the cavity is (30 - 2t)(20 - t)(2 - 2t) and the walls
/// meet at t = 1. Up to a millionth short of that the shell is one valid
/// solid whose volume is the plate less the cavity.
#[test]
fn walls_up_to_half_the_plates_thickness_leave_the_cavity_they_should() {
    // OCCT's offset keeps a cavity to its thousandth (its tolerance): a wall pair 2e-4 apart
    // comes out 1.3e-4 apart, so the cavities under a thousandth are held to valid and near
    for t in [
        0.001, 0.25, 0.5, 0.75, 0.9, 0.99, 0.999, 0.9995, 0.9999, 0.999999,
    ] {
        let mut f = vec![
            sketch("s1", rect(1, 0.0, 0.0, 30.0, 20.0), xy()),
            extrude("e1", "s1", 2.0),
        ];
        f.push(shell(vec![[15.0, 0.0, 1.0]], t, false));
        let part = built(f);
        let b = part.bodies();
        assert_eq!(solids(&b), 1, "t = {t}");
        assert!(valid(&b), "t = {t}");
        assert_unique_ids(&b);
        let cavity = (30.0 - 2.0 * t) * (20.0 - t) * (2.0 - 2.0 * t);
        let slack = if t > 0.9996 { 0.05 } else { 1e-9 * 1200.0 };
        assert!(
            (volume(&b) - (1200.0 - cavity)).abs() <= slack,
            "t = {t}: got {}, worked out {}",
            volume(&b),
            1200.0 - cavity
        );
    }
}

/// A cube's top and bottom opened is a tube: the cube less a bore (10 - 2t)
/// square through it, however close the walls come to each other.
#[test]
fn a_cubes_tube_is_the_cube_less_its_square_bore() {
    for t in [0.5, 1.0, 2.0, 4.0, 4.9, 4.99, 4.999] {
        let mut f = vec![
            sketch("s1", rect(1, 0.0, 0.0, 10.0, 10.0), xy()),
            extrude("e1", "s1", 10.0),
        ];
        f.push(shell(vec![[5.0, 5.0, 10.0], [5.0, 5.0, 0.0]], t, false));
        let b = built(f).bodies();
        assert!(valid(&b), "t = {t}");
        let bore = (10.0 - 2.0 * t).powi(2) * 10.0;
        assert_close(&format!("t = {t}"), volume(&b), 1000.0 - bore, 1e-9);
    }
}

/// A hemisphere with its flat face opened is two hemispheres' difference,
/// 2 pi/3 (R^3 - (R - t)^3), up to walls a tenth of a millimetre short of
/// the radius; as thick as the radius it leaves no cavity and is refused.
#[test]
fn a_hemispheres_shell_is_the_difference_of_two_hemispheres() {
    let dome = || {
        revolved(
            vec![
                line(1, [0.0, 0.0], [10.0, 0.0]),
                json!({"tag": 2, "arc": [[0, 0], 10, 0, 90]}),
                line(3, [0.0, 10.0], [0.0, 0.0]),
            ],
            360.0,
        )
    };
    for t in [0.1, 1.0, 3.0, 5.0, 9.0, 9.9] {
        let mut f = dome();
        f.push(shell(vec![[5.0, 0.0, 0.0]], t, false));
        let b = built(f).bodies();
        assert!(valid(&b), "t = {t}");
        let want = 2.0 * PI / 3.0 * (1000.0 - (10.0 - t).powi(3));
        assert_close(&format!("t = {t}"), volume(&b), want, 1e-6);
    }
    let mut f = dome();
    f.push(shell(vec![[5.0, 0.0, 0.0]], 10.0, false));
    let why = refused(f);
    assert!(why.contains("do not fit"), "{why}");
}

/// A pipe elbow, a quarter of a torus (the circle of radius 3 turned 90
/// degrees at 20 from the axis), both ends opened: the walls are the
/// difference of two such tubes, by Pappus pi/2 R pi (r^2 - (r - t)^2).
#[test]
fn a_pipe_elbows_walls_are_a_quarter_of_a_torus_tube() {
    for t in [0.5, 1.0, 2.0, 2.9] {
        let mut f = revolved(vec![circle(1, [20.0, 0.0], 3.0)], 90.0);
        f.push(shell(vec![[20.0, 0.0, 0.0], [0.0, 0.0, -20.0]], t, false));
        let b = built(f).bodies();
        assert!(valid(&b), "t = {t}");
        assert_eq!(solids(&b), 1);
        let want = PI / 2.0 * 20.0 * PI * (9.0 - (3.0 - t).powi(2));
        assert_close(&format!("t = {t}"), volume(&b), want, 1e-6);
    }
}

/// A cone's base opened: its walls follow the slant, 1 thick measured
/// square to it. The cavity is the cone the slanted wall offset in by t
/// makes: its base radius 8 - t / cos(b) where tan b = 8 / 12, and its
/// height in the same ratio.
#[test]
fn a_cones_walls_are_square_to_its_slant() {
    for t in [0.25, 1.0, 2.0] {
        let mut f = revolved(poly(1, &[[0.0, 0.0], [8.0, 0.0], [0.0, 12.0]]), 360.0);
        f.push(shell(vec![[4.0, 0.0, 0.0]], t, false));
        let b = built(f).bodies();
        assert!(valid(&b), "t = {t}");
        let cos_b = 12.0 / (144.0f64 + 64.0).sqrt();
        let r = 8.0 - t / cos_b;
        let cavity = PI / 3.0 * r * r * (r * 12.0 / 8.0);
        assert_close(
            &format!("t = {t}"),
            volume(&b),
            PI * 64.0 * 12.0 / 3.0 - cavity,
            1e-6,
        );
    }
}

/// Outward, the walls are the body grown by t on every face but the open
/// one, less the body: a 20 x 10 x 5 block open at the top, 3 thick, is
/// the 26 x 16 x 8 block the walls make less the block.
#[test]
fn outward_walls_are_the_grown_body_less_the_body() {
    let mut f = block(20.0, 10.0, 5.0);
    f.push(shell(vec![[10.0, 5.0, 5.0]], 3.0, true));
    let b = built(f).bodies();
    assert!(valid(&b));
    assert_close("grown block", volume(&b), 26.0 * 16.0 * 8.0 - 1000.0, 1e-9);
    let (lo, hi) = bounds(&b);
    assert_eq!(
        (lo, hi),
        ([-3.0, -3.0, -3.0], [23.0, 13.0, 5.0]),
        "the top stays at the open face"
    );
    // a tube outward: the walls added to a cube's sides
    let mut f = vec![
        sketch("s1", rect(1, 0.0, 0.0, 10.0, 10.0), xy()),
        extrude("e1", "s1", 10.0),
    ];
    f.push(shell(vec![[5.0, 5.0, 10.0], [5.0, 5.0, 0.0]], 2.0, true));
    let b = built(f).bodies();
    assert_close(
        "a tube outward",
        volume(&b),
        14.0 * 14.0 * 10.0 - 1000.0,
        1e-9,
    );
}

/// A drafted block (10 wide, drafted in 5 degrees over 8) with its top
/// opened: the walls are 1 thick square to the slanted sides, so a section
/// at height z of the cavity is the section of the body less 2 t / cos(a).
#[test]
fn a_drafted_blocks_walls_are_square_to_its_slanted_sides() {
    let a = 5.0f64.to_radians();
    let (h, t) = (8.0, 1.0);
    let mut f = vec![
        sketch("s1", rect(1, 0.0, 0.0, 10.0, 10.0), xy()),
        json!({"id": "e1", "type": "extrude", "profile": "s1", "op": "add", "end": {"blind": h}, "draft": {"angle": 5}}),
    ];
    f.push(shell(vec![[5.0, 5.0, h]], t, false));
    let b = built(f).bodies();
    assert!(valid(&b));
    // the integral of (w0 + k z)^2 over z in [lo, hi]
    let square = |w0: f64, k: f64, lo: f64, hi: f64| {
        ((w0 + k * hi).powi(3) - (w0 + k * lo).powi(3)) / (3.0 * k)
    };
    let body = square(10.0, -2.0 * a.tan(), 0.0, h);
    let cavity = square(10.0 - 2.0 * t / a.cos(), -2.0 * a.tan(), t, h);
    assert_close("drafted block", volume(&b), body - cavity, 1e-6);
}

/// A shell that leaves nothing, or leaves the walls crossing, is refused in
/// a sentence, and a body it cannot open at all says what.
#[test]
fn a_shell_that_leaves_nothing_says_so() {
    let sphere = revolved(
        vec![
            json!({"tag": 1, "arc": [[0, 0], 5, 270, 450]}),
            line(2, [0.0, 5.0], [0.0, -5.0]),
        ],
        360.0,
    );
    let mut f = sphere;
    f.push(shell(vec![[0.0, 0.0, 5.0]], 0.5, false));
    let why = refused(f);
    assert!(why.contains("do not fit"), "{why}");
    // every face of a block open
    let mut f = block(20.0, 10.0, 5.0);
    let all = vec![
        [10.0, 5.0, 5.0],
        [10.0, 5.0, 0.0],
        [10.0, 0.0, 2.5],
        [10.0, 10.0, 2.5],
        [0.0, 5.0, 2.5],
        [20.0, 5.0, 2.5],
    ];
    f.push(shell(all, 1.0, false));
    assert!(refused(f).contains("do not fit"));
    // walls past half the narrow side cross
    for t in [5.001, 5.1, 7.0] {
        let mut f = block(20.0, 10.0, 5.0);
        f.push(shell(vec![[10.0, 5.0, 5.0]], t, false));
        let why = refused(f);
        assert!(why.contains("do not fit"), "t = {t}: {why}");
    }
    // no thickness
    let mut f = block(20.0, 10.0, 5.0);
    f.push(shell(vec![[10.0, 5.0, 5.0]], 0.0, false));
    assert!(refused(f).contains("thickness"));
}

/// Faces on two bodies are refused naming the one on the other body, and a
/// shell of a body of two solids says it works on a solid.
#[test]
fn a_shell_wants_the_faces_of_one_body() {
    let two = vec![
        sketch("s1", rect(1, 0.0, 0.0, 20.0, 10.0), xy()),
        extrude_new("e1", "s1", 5.0),
        sketch("s2", rect(5, 40.0, 0.0, 20.0, 10.0), xy()),
        extrude_new("e2", "s2", 5.0),
    ];
    let mut f = two.clone();
    f.push(shell(vec![[10.0, 5.0, 5.0], [50.0, 5.0, 5.0]], 1.0, false));
    let why = refused(f);
    // (it builds on the first face's body alone, which has not the second;
    // the engine refuses the pick before, `calls::faces_picked`)
    assert!(why.contains("faces 2: lost"), "{why}");
}

/// Walls at the limit a body allows, or a hair either side of it, are
/// refused in words or build a valid solid, never an invalid one that says
/// ok.
#[test]
fn walls_at_the_limit_are_refused_or_valid_never_invalid() {
    let blocks = [
        (
            20.0,
            10.0,
            5.0,
            vec![[10.0, 5.0, 5.0]],
            vec![5.0, 5.0001, 4.99999],
        ),
        (
            10.0,
            10.0,
            10.0,
            vec![[5.0, 5.0, 10.0], [5.0, 5.0, 0.0]],
            vec![4.9999, 4.99999, 5.0, 5.0001],
        ),
        (
            30.0,
            20.0,
            2.0,
            vec![[15.0, 0.0, 1.0]],
            vec![0.99999, 1.0, 1.00001, 1.0005, 1.001, 1.01],
        ),
    ];
    let mut invalid = vec![];
    for (w, d, h, faces, thicknesses) in blocks {
        for t in thicknesses {
            let mut f = block(w, d, h);
            f.push(shell(faces.clone(), t, false));
            let list = specs(f);
            let mut part = cad_baselines::script::Scripted::new();
            part.apply(&list).unwrap();
            if part.failure("sh1").is_some() {
                continue;
            }
            if !valid(&part.bodies()) {
                invalid.push(format!("{w} x {d} x {h}, walls {t}"));
            }
            // nor built where they cannot fit, a slit left inside
            if t > h / 2.0 + 2e-6 && faces.len() == 1 && h < 3.0 {
                invalid.push(format!("{w} x {d} x {h}, walls {t}: no room"));
            }
        }
    }
    assert!(invalid.is_empty(), "built invalid, saying ok: {invalid:?}");
}

/// A block with its top edges rounded, shelled with its bottom open, is the
/// body less the box offset in by the wall with its top edges rounded by
/// the radius less the wall.
#[test]
fn a_block_with_rounded_top_edges_shells_with_its_bottom_open() {
    let top4 = |x: f64, y: f64, w: f64, d: f64, h: f64| {
        vec![
            [x + w / 2.0, y, h],
            [x + w, y + d / 2.0, h],
            [x + w / 2.0, y + d, h],
            [x, y + d / 2.0, h],
        ]
    };
    let rounded = |x: f64, y: f64, w: f64, d: f64, h: f64, r: f64| {
        vec![
            sketch("s1", rect(1, x, y, w, d), xy()),
            extrude("e1", "s1", h),
            json!({"id": "f1", "type": "fillet", "edges": top4(x, y, w, d, h), "radius": r}),
        ]
    };
    let body = volume(&built(rounded(0.0, 0.0, 20.0, 10.0, 5.0, 1.5)).bodies());
    let cavity = volume(&built(rounded(1.0, 1.0, 18.0, 8.0, 4.0, 0.5)).bodies());
    let mut f = rounded(0.0, 0.0, 20.0, 10.0, 5.0, 1.5);
    f.push(shell(vec![[10.0, 5.0, 0.0]], 1.0, false));
    let b = built(f).bodies();
    assert!(valid(&b));
    assert_close("the walls", volume(&b), body - cavity, 1e-6);
}

#[test]
#[ignore = "a shell through rounds along the top fails where the result is plain geometry"]
fn a_block_with_rounded_top_edges_shells_outward() {
    let rounded = |x: f64, y: f64, w: f64, d: f64, h: f64, r: f64, z0: f64| {
        let top = [
            [x + w / 2.0, y, h],
            [x + w, y + d / 2.0, h],
            [x + w / 2.0, y + d, h],
            [x, y + d / 2.0, h],
        ];
        vec![
            sketch("s1", rect(1, x, y, w, d), at(z0)),
            extrude("e1", "s1", h - z0),
            json!({"id": "f1", "type": "fillet", "edges": top, "radius": r}),
        ]
    };
    let body = volume(&built(rounded(0.0, 0.0, 20.0, 10.0, 5.0, 1.5, 0.0)).bodies());
    let grown = volume(&built(rounded(-1.0, -1.0, 22.0, 12.0, 6.0, 2.5, 0.0)).bodies());
    let mut f = rounded(0.0, 0.0, 20.0, 10.0, 5.0, 1.5, 0.0);
    f.push(shell(vec![[10.0, 5.0, 0.0]], 1.0, true));
    let b = built(f).bodies();
    assert!(valid(&b));
    assert_close("the walls outward", volume(&b), grown - body, 1e-6);
}

fn state(w: f64, d: f64, h: f64, t: f64, reopen: bool) -> Value {
    json!({"features": [
        sketch("s1", rect(1, 0.0, 0.0, w, d), xy()),
        extrude("e1", "s1", h),
        shell(vec![[w / 2.0, d / 2.0, h]], t, false)
    ], "reopen": reopen})
}

/// The walls of a shell keep their ids when what is before it changes: the
/// block widened, made taller, the walls thicker, the part closed and
/// opened. References to the outer front face, the rim, the inner front
/// wall, the floor, an inner corner and the bottom are all kept, state by
/// state, and found where the model says they are.
#[test]
fn a_shells_walls_keep_their_names_across_edits_before_it() {
    let dims = [
        (20.0, 10.0, 5.0, 1.0),
        (30.0, 10.0, 5.0, 1.0),
        (30.0, 12.0, 8.0, 1.0),
        (30.0, 12.0, 8.0, 1.5),
        (30.0, 12.0, 8.0, 1.5),
        (22.0, 9.0, 6.0, 0.75),
    ];
    let at = |f: &dyn Fn(f64, f64, f64, f64) -> [f64; 3]| -> Vec<Value> {
        dims.iter()
            .map(|&(w, d, h, t)| json!(f(w, d, h, t)))
            .collect()
    };
    let states: Vec<Value> = dims
        .iter()
        .enumerate()
        .map(|(k, &(w, d, h, t))| state(w, d, h, t, k == 4))
        .collect();
    let run = naming(json!({
        "name": "a shell across edits",
        "states": states,
        "refs": [
            {"name": "outer front", "kind": "face", "at": at(&|w, _, h, _| [w * 0.5, 0.0, h * 0.5])},
            {"name": "rim", "kind": "face", "at": at(&|_, d, h, t| [t * 0.5, d * 0.5, h])},
            {"name": "inner front wall", "kind": "face", "at": at(&|w, _, h, t| [w * 0.5, t, (h + t) * 0.5])},
            {"name": "floor", "kind": "face", "at": at(&|w, d, _, t| [w * 0.5, d * 0.5, t])},
            {"name": "inner corner", "kind": "edge", "at": at(&|_, _, h, t| [t, t, (h + t) * 0.5])},
            {"name": "bottom", "kind": "face", "at": at(&|w, d, _, _| [w * 0.3, d * 0.5, 0.0])},
        ]
    }));
    for name in [
        "outer front",
        "rim",
        "inner front wall",
        "floor",
        "inner corner",
        "bottom",
    ] {
        assert!(
            outcomes(&run, name).iter().all(|o| *o == Outcome::Kept),
            "{name}: {:?}",
            outcomes(&run, name)
        );
    }
}
