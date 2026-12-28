//! Draft: the faces' lean in
//! closed form at every angle from a thousandth of a degree to the limit, in
//! both pulls, about a plane through the middle of the body, on a cylinder,
//! a cone and a hole's wall; what it refuses and says; and the ids of its
//! faces across edits before it.

mod common;

use cad_baselines::naming::Outcome;
use common::*;
use serde_json::{Value, json};
use std::f64::consts::PI;

const SIDES: [[f64; 3]; 4] = [
    [10.0, 0.0, 2.5],
    [20.0, 5.0, 2.5],
    [10.0, 10.0, 2.5],
    [0.0, 5.0, 2.5],
];

fn draft(faces: &[[f64; 3]], neutral: Value, angle: f64, reversed: bool) -> Value {
    json!({"id": "dr1", "type": "draft", "faces": faces, "neutral": neutral, "angle": angle, "reversed": reversed})
}

fn plane(name: &str) -> Value {
    json!({"plane": name})
}

/// A 20 x 10 block between heights `z0` and `z1` whose four sides lean `k` (a
/// tangent) in per unit of height from the plane at height `z` (leaning
/// in as it rises): the integral of (20 - 2k s)(10 - 2k s), s = height - z.
fn leaning(k: f64, z: f64, z0: f64, z1: f64) -> f64 {
    let f = |h: f64| {
        let s = h - z;
        200.0 * h - 30.0 * k * s * s + 4.0 * k * k * s.powi(3) / 3.0
    };
    f(z1) - f(z0)
}

fn revolved(curves: Vec<Value>) -> Vec<Value> {
    vec![
        sketch("s1", curves, xy()),
        json!({"id": "r1", "type": "revolve", "profile": "s1", "op": "add",
               "axis": {"point": [0, 0, 0], "direction": [0, 1, 0]}, "angle": 360}),
    ]
}

/// The four sides of a 20 x 10 x 5 block leaning in from its bottom: from a
/// thousandth of a degree to just short of where the narrow sides meet
/// (45 degrees over 5 on 10 wide), and leaning out to 88.9, the volume is the
/// integral worked out; a face of the result is one of the block's.
#[test]
fn a_blocks_sides_lean_by_the_closed_form_at_every_angle() {
    for a in [
        0.006, 0.01, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 30.0, 44.0, 44.9,
    ] {
        let mut f = block(20.0, 10.0, 5.0);
        f.push(draft(&SIDES, plane("XY"), a, false));
        let b = built(f).bodies();
        assert!(valid(&b), "{a} degrees");
        assert_unique_ids(&b);
        assert_close(
            &format!("{a} degrees in"),
            volume(&b),
            leaning(a.to_radians().tan(), 0.0, 0.0, 5.0),
            1e-9,
        );
    }
    for a in [0.5, 10.0, 45.0, 60.0, 80.0, 85.0, 88.0, 88.9] {
        let mut f = block(20.0, 10.0, 5.0);
        f.push(draft(&SIDES, plane("XY"), a, true));
        let b = built(f).bodies();
        assert!(valid(&b), "{a} degrees out");
        assert_close(
            &format!("{a} degrees out"),
            volume(&b),
            leaning(-a.to_radians().tan(), 0.0, 0.0, 5.0),
            1e-6,
        );
    }
}

/// A negative angle is the pull reversed, and both reverse each other.
#[test]
fn a_negative_angle_is_a_reversed_draft_and_the_two_cancel() {
    let v = |angle: f64, reversed: bool| {
        let mut f = block(20.0, 10.0, 5.0);
        f.push(draft(&SIDES, plane("XY"), angle, reversed));
        volume(&built(f).bodies())
    };
    let (a, b, c, d) = (v(7.0, false), v(-7.0, false), v(7.0, true), v(-7.0, true));
    assert_close("negative = reversed", b, c, 1e-12);
    assert_close("negative and reversed = plain", d, a, 1e-12);
    assert!(b > 1000.0 && a < 1000.0, "{a} {b}");
}

/// About a plane through the middle of the body (a parting line) the upper
/// half leans in and the lower half out: the volume is 1000 + 41.667 k^2 of
/// a block 5 high centred on the plane, and its top is narrower than its bottom.
#[test]
fn drafting_about_the_middle_leans_the_halves_opposite_ways() {
    let centred = |a: f64| {
        let mut f = vec![
            sketch("s1", rect(1, 0.0, 0.0, 20.0, 10.0), at(-2.5)),
            extrude("e1", "s1", 5.0),
        ];
        f.push(draft(
            &[
                [10.0, 0.0, 0.0],
                [20.0, 5.0, 0.0],
                [10.0, 10.0, 0.0],
                [0.0, 5.0, 0.0],
            ],
            plane("XY"),
            a,
            false,
        ));
        built(f).bodies()
    };
    for a in [1.0, 3.0, 5.0, 10.0] {
        let b = centred(a);
        let k = a.to_radians().tan();
        assert!(valid(&b));
        assert_close(
            &format!("{a} degrees"),
            volume(&b),
            leaning(k, 0.0, -2.5, 2.5),
            1e-9,
        );
        let (lo, hi) = bounds(&b);
        assert_close("grown below", lo[0], -2.5 * k, 1e-9);
        assert_close("grown below", hi[0], 20.0 + 2.5 * k, 1e-9);
    }
}

/// A cylinder's side drafted about its bottom is a cone frustum, in or out:
/// pi h / 3 (R^2 + R r + r^2), r = R -/+ h tan a.
#[test]
fn a_cylinders_side_becomes_a_frustum() {
    for (a, out) in [
        (1.0, false),
        (6.0, false),
        (15.0, false),
        (30.0, false),
        (6.0, true),
        (20.0, true),
    ] {
        let mut f = vec![
            sketch("s1", vec![circle(1, [0.0, 0.0], 5.0)], xy()),
            extrude("e1", "s1", 10.0),
        ];
        f.push(draft(&[[0.0, 5.0, 5.0]], plane("XY"), a, out));
        let b = built(f).bodies();
        assert!(valid(&b), "{a} out {out}");
        let d = 10.0 * a.to_radians().tan();
        let r = if out { 5.0 + d } else { 5.0 - d };
        assert_close(
            &format!("{a} out {out}"),
            volume(&b),
            PI * 10.0 / 3.0 * (25.0 + 5.0 * r + r * r),
            1e-9,
        );
    }
}

/// A cone's side drafted takes the angle the draft says, not the one it had
/// plus the draft (OCCT sets the face's angle to the pull): about the front
/// plane, whose normal is -y, a frustum 8 across at the base and 5 at the top,
/// 10 high, comes out leaning a degrees out as it goes up, the top radius
/// 8 + 10 tan a.
#[test]
fn a_cones_side_takes_the_angle_of_the_draft_not_its_own_and_the_draft() {
    for a in [1.0f64, 3.0, 8.0] {
        let mut f = revolved(poly(1, &[[0.0, 0.0], [8.0, 0.0], [5.0, 10.0], [0.0, 10.0]]));
        f.push(draft(&[[0.0, 5.0, 6.5]], plane("XZ"), a, false));
        let b = built(f).bodies();
        assert!(valid(&b), "{a}");
        let r = 8.0 + 10.0 * a.to_radians().tan();
        assert_close(
            &format!("{a}"),
            volume(&b),
            PI * 10.0 / 3.0 * (64.0 + 8.0 * r + r * r),
            1e-9,
        );
    }
}

/// A hole's wall drafted about the plate's bottom plane widens the hole as it
/// rises: the plate less a frustum r = 3 to 3 + 5 tan a.
#[test]
fn a_holes_wall_widens_upward() {
    for a in [2.0, 5.0, 12.0] {
        let mut f = vec![
            sketch(
                "s1",
                [
                    rect(1, 0.0, 0.0, 20.0, 10.0),
                    vec![circle(9, [10.0, 5.0], 3.0)],
                ]
                .concat(),
                xy(),
            ),
            extrude("e1", "s1", 5.0),
        ];
        f.push(draft(&[[10.0, 8.0, 2.5]], plane("XY"), a, false));
        let b = built(f).bodies();
        assert!(valid(&b), "{a}");
        let r = 3.0 + 5.0 * a.to_radians().tan();
        assert_close(
            &format!("{a}"),
            volume(&b),
            1000.0 - PI * 5.0 / 3.0 * (9.0 + 3.0 * r + r * r),
            1e-9,
        );
    }
}

/// One face about the plane of the top face: it tilts about the top edge
/// and the block grows by the triangle prism 250 tan a below it.
#[test]
fn one_face_drafted_about_the_top_faces_plane_tilts_about_its_edge() {
    for a in [1.0f64, 7.0, 20.0] {
        let mut f = block(20.0, 10.0, 5.0);
        f.push(json!({"id": "dr1", "type": "draft", "faces": [[10.0, 0.0, 2.5]], "neutral": {"face": [10.0, 5.0, 5.0]},
                      "angle": a, "reversed": false}));
        let b = built(f).bodies();
        assert!(valid(&b));
        assert_close(
            &format!("{a}"),
            volume(&b),
            1000.0 + 250.0 * a.to_radians().tan(),
            1e-9,
        );
        assert_eq!(b.0[0].shape.faces.len(), 6);
    }
}

/// A draft keeps all its faces' ids (each is modified into one) across
/// edits before it: the block resized, made taller, the angle changed, the
/// part closed and opened.
#[test]
fn a_drafts_faces_keep_their_names_across_edits_before_it() {
    let dims = [
        (20.0, 10.0, 5.0, 5.0),
        (30.0, 10.0, 5.0, 5.0),
        (30.0, 14.0, 8.0, 5.0),
        (30.0, 14.0, 8.0, 9.0),
        (30.0, 14.0, 8.0, 9.0),
        (24.0, 12.0, 6.0, 3.0),
    ];
    let state = |w: f64, d: f64, h: f64, a: f64, reopen: bool| {
        let sides = [
            [w / 2.0, 0.0, h / 2.0],
            [w, d / 2.0, h / 2.0],
            [w / 2.0, d, h / 2.0],
            [0.0, d / 2.0, h / 2.0],
        ];
        json!({"features": [sketch("s1", rect(1, 0.0, 0.0, w, d), xy()), extrude("e1", "s1", h), draft(&sides, plane("XY"), a, false)],
               "reopen": reopen})
    };
    let at = |f: &dyn Fn(f64, f64, f64, f64) -> [f64; 3]| -> Vec<Value> {
        dims.iter()
            .map(|&(w, d, h, a)| json!(f(w, d, h, a)))
            .collect()
    };
    // a side at mid height leans in by h/2 tan a
    let lean = |h: f64, a: f64| h / 2.0 * a.to_radians().tan();
    let run = naming(json!({
        "name": "a draft across edits",
        "states": dims.iter().enumerate().map(|(k, &(w, d, h, a))| state(w, d, h, a, k == 4)).collect::<Vec<_>>(),
        "refs": [
            {"name": "front", "kind": "face", "at": at(&|w, _, h, a| [w * 0.5, lean(h, a), h * 0.5])},
            {"name": "right", "kind": "face", "at": at(&|w, d, h, a| [w - lean(h, a), d * 0.5, h * 0.5])},
            {"name": "back", "kind": "face", "at": at(&|w, d, h, a| [w * 0.5, d - lean(h, a), h * 0.5])},
            {"name": "left", "kind": "face", "at": at(&|_, d, h, a| [lean(h, a), d * 0.5, h * 0.5])},
            {"name": "bottom", "kind": "face", "at": at(&|w, d, _, _| [w * 0.5, d * 0.5, 0.0])},
            {"name": "top", "kind": "face", "at": at(&|w, d, h, _| [w * 0.5, d * 0.5, h])},
        ]
    }));
    for r in ["front", "right", "back", "left", "bottom", "top"] {
        assert!(
            outcomes(&run, r).iter().all(|o| *o == Outcome::Kept),
            "{r}: {:?}",
            outcomes(&run, r)
        );
    }
}

/// What a draft cannot do is refused in a sentence: the limit, faces on two
/// bodies, the neutral plane's own face, a sphere and a torus, a face along
/// the neutral plane.
#[test]
fn a_draft_that_cannot_be_made_says_why() {
    let mut f = block(20.0, 10.0, 5.0);
    f.push(draft(&SIDES, plane("XY"), 89.0, false));
    assert!(refused(f).contains("89"));
    for a in [90.0, 120.0, -89.0] {
        let mut f = block(20.0, 10.0, 5.0);
        f.push(draft(&SIDES, plane("XY"), a, false));
        assert!(refused(f).contains("89"), "{a}");
    }
    let mut f = block(20.0, 10.0, 5.0);
    f.push(draft(&SIDES, plane("XY"), 0.0, false));
    assert!(refused(f).contains("needs an angle"));
    // the neutral plane's face among the faces to draft
    let mut f = block(20.0, 10.0, 5.0);
    f.push(json!({"id": "dr1", "type": "draft", "faces": [[10.0, 5.0, 5.0], [10.0, 0.0, 2.5]], "neutral": {"face": [10.0, 5.0, 5.0]}, "angle": 5}));
    assert!(refused(f).contains("cannot be drafted"));
    // a face along the neutral plane cannot lean about it
    let mut f = block(20.0, 10.0, 5.0);
    f.push(draft(&[[10.0, 5.0, 0.0]], plane("XY"), 5.0, false));
    assert!(refused(f).contains("cannot be drafted"));
    // OCCT drafts planes, cylinders and cones only
    let mut f = revolved(vec![
        line(1, [0.0, 0.0], [10.0, 0.0]),
        json!({"tag": 2, "arc": [[0, 0], 10, 0, 90]}),
        line(3, [0.0, 10.0], [0.0, 0.0]),
    ]);
    f.push(draft(
        &[[0.0, 7.0710678118654755, 7.0710678118654755]],
        plane("XZ"),
        5.0,
        false,
    ));
    assert!(refused(f).contains("cannot be drafted"));
    // faces of two bodies (it builds on the first's alone, which has not the
    // second; the engine refuses the pick before, `calls::faces_picked`)
    let two = vec![
        sketch("s1", rect(1, 0.0, 0.0, 20.0, 10.0), xy()),
        extrude_new("e1", "s1", 5.0),
        sketch("s2", rect(5, 40.0, 0.0, 20.0, 10.0), xy()),
        extrude_new("e2", "s2", 5.0),
        draft(
            &[[10.0, 0.0, 2.5], [50.0, 0.0, 2.5]],
            plane("XY"),
            5.0,
            false,
        ),
    ];
    let why = refused(two);
    assert!(why.contains("faces 2: lost"), "{why}");
}

/// The draft of a cone's side about its base crashes OCCT: a
/// child process builds it, so a crash fails this test and not the run. The
/// side, its tip off the neutral plane, is refused in words at every angle,
/// either way; a cone whose tip is on the neutral plane drafts, the side
/// turning about the tip: a cone 12 high whose base is 12 tan a across.
#[test]
fn a_cones_side_drafted_about_its_base_never_kills_the_process_child() {
    if std::env::var("CAD_CHILD").as_deref() != Ok("cone") {
        return;
    }
    for (a, reversed) in [(0.5, false), (5.0, false), (30.0, false), (5.0, true)] {
        let mut f = revolved(poly(1, &[[0.0, 0.0], [8.0, 0.0], [0.0, 12.0]]));
        f.push(draft(&[[0.0, 6.0, 4.0]], plane("XZ"), a, reversed));
        let why = refused(f);
        assert!(why.contains("comes to a point"), "{a} {reversed}: {why}");
    }
    // the tip at the origin, on the neutral plane: the side turns about it
    for a in [20.0, 40.0] {
        let mut f = revolved(poly(1, &[[0.0, 0.0], [8.0, 12.0], [0.0, 12.0]]));
        f.push(draft(&[[0.0, 6.0, 4.0]], plane("XZ"), a, false));
        let list = specs(f);
        let mut part = cad_baselines::script::Scripted::new();
        part.apply(&list).unwrap();
        if let Some(why) = part.failure("dr1") {
            assert!(why.len() > 12, "{a}: {why}");
            continue;
        }
        let b = part.bodies();
        let r = 12.0 * f64::to_radians(a).tan();
        assert!(valid(&b), "{a}");
        assert_close(&format!("{a}"), volume(&b), PI * r * r * 12.0 / 3.0, 1e-9);
    }
}

#[test]
fn a_cones_side_drafted_about_its_base_never_kills_the_process() {
    let exe = std::env::current_exe().unwrap();
    let out = std::process::Command::new(exe)
        .args([
            "--exact",
            "a_cones_side_drafted_about_its_base_never_kills_the_process_child",
            "--nocapture",
        ])
        .env("CAD_CHILD", "cone")
        .output()
        .unwrap();
    assert!(out.status.success(), "the build died: {:?}", out.status);
}

/// What the app wants: a draft whose faces meet exactly
/// is refused in words or builds a valid solid, never an invalid one.
#[test]
fn a_draft_to_where_its_faces_meet_is_refused_or_valid() {
    for a in [45.0, 45.0001] {
        let mut f = block(20.0, 10.0, 5.0);
        f.push(draft(&SIDES, plane("XY"), a, false));
        let list = specs(f);
        let mut part = cad_baselines::script::Scripted::new();
        part.apply(&list).unwrap();
        if part.failure("dr1").is_none() {
            assert!(
                valid(&part.bodies()),
                "{a} degrees built invalid, saying ok"
            );
        }
    }
}

/// What the app wants: an angle OCCT will not apply
/// leans the faces or is refused, never a draft that does nothing and says ok.
#[test]
fn a_draft_of_a_hair_leans_or_is_refused() {
    for a in [0.001, 0.003, 0.0057] {
        let mut f = block(20.0, 10.0, 5.0);
        f.push(draft(&SIDES, plane("XY"), a, false));
        let list = specs(f);
        let mut part = cad_baselines::script::Scripted::new();
        part.apply(&list).unwrap();
        if part.failure("dr1").is_none() {
            assert_close(
                &format!("{a} degrees"),
                volume(&part.bodies()),
                leaning(f64::to_radians(a).tan(), 0.0, 0.0, 5.0),
                1e-9,
            );
        }
    }
}
