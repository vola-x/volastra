//! Shell and Draft at the library's door: what
//! they refuse before OCCT is asked, in the app's words: a thickness that
//! is not a number or is nothing, an angle that is not a number, nothing or
//! steeper than 89 degrees (the app's own rule, not FreeCAD's), nothing
//! picked. What they build is kept, and held to closed forms, in
//! `cad-baselines`.

mod common;
use cad_features::{Bodies, Cx, Draft, Pick, Shell, Target, draft, shell};
use cad_model::{BuildError, ObjectId};
use cad_occt::{Cancel, Kind};
use common::*;

const W: f64 = 20.0;
const D: f64 = 10.0;
const H: f64 = 5.0;

fn plate() -> Bodies {
    block(W, D, H)
}

fn hollow(b: &Bodies, faces: Vec<Target>, thickness: f64) -> Result<Bodies, BuildError> {
    shell(
        5,
        &Shell {
            base: ObjectId(2),
            faces,
            thickness,
            outward: false,
            solid: vec![],
            follow: vec![],
        },
        &Cx::of(b),
        &Cancel::new(),
    )
    .map(|(b, _)| b)
}

fn taper(b: &Bodies, faces: Vec<Target>, angle: f64) -> Result<Bodies, BuildError> {
    draft(
        5,
        &Draft {
            base: ObjectId(2),
            faces,
            neutral: Pick::Plane {
                origin: [0.0; 3],
                normal: [0.0, 0.0, 1.0],
            },
            angle,
            reversed: false,
            neutral_base: None,
        },
        &Cx::of(b),
        None,
        &Cancel::new(),
    )
    .map(|(b, _)| b)
}

fn why<T>(r: Result<T, BuildError>) -> BuildError {
    match r {
        Err(e) => e,
        Ok(_) => panic!("it built, and was to be refused"),
    }
}

fn top(b: &Bodies) -> Target {
    target_at(b, 2, Kind::Face, [W / 2.0, D / 2.0, H])
}

fn side(b: &Bodies) -> Target {
    target_at(b, 2, Kind::Face, [W, D / 2.0, H / 2.0])
}

#[test]
fn a_shell_needs_a_thickness_that_is_a_number_and_not_nothing() {
    let b = plate();
    for t in [
        0.0,
        1e-7,
        9e-7,
        -1e-7,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        let e = why(hollow(&b, vec![top(&b)], t));
        assert_eq!(e.summary, "no thickness", "{t}");
        assert_eq!(e.message, "A shell needs a thickness", "{t}");
    }
    // a thickness is a length: the sign is the walls' side's business (outward), not the length's
    let inward = hollow(&b, vec![top(&b)], 1.0).unwrap();
    let signed = hollow(&b, vec![top(&b)], -1.0).unwrap();
    assert!(close(volume(&inward), volume(&signed), 1e-9));
    assert!(close(
        volume(&inward),
        W * D * H - (W - 2.0) * (D - 2.0) * (H - 1.0),
        1e-9
    ));
}

#[test]
fn a_shell_with_nothing_to_open_says_to_pick_faces() {
    let b = plate();
    let e = why(hollow(&b, vec![], 1.0));
    assert_eq!(e.summary, "no faces");
    assert_eq!(e.message, "Select the faces to open");
}

#[test]
fn a_draft_needs_an_angle_that_is_a_number_and_not_nothing() {
    let b = plate();
    for a in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let e = why(taper(&b, vec![side(&b)], a));
        assert_eq!(e.summary, "no angle", "{a}");
        assert!(e.message.contains("not a number"), "{a}: {}", e.message);
    }
    for a in [0.0, 1e-7, -1e-7, 9e-7] {
        let e = why(taper(&b, vec![side(&b)], a));
        assert_eq!(e.summary, "no angle", "{a}");
        assert_eq!(e.message, "A draft needs an angle", "{a}");
    }
}

/// The app's rule, held at the door: from 89 degrees either way a draft is
/// too steep to be one (OCCT builds slivers and FreeCAD accepts up to 89.99;
/// the engine refuses at 89 so that what it builds is a draft), 88.9 is not
/// refused by the rule.
#[test]
fn a_draft_steeper_than_89_degrees_is_refused_before_occt_is_asked() {
    let b = plate();
    for a in [89.0, -89.0, 89.5, 90.0, 120.0, -179.0, 1e9] {
        let e = why(taper(&b, vec![side(&b)], a));
        assert_eq!(e.summary, "too steep", "{a}");
        assert_eq!(e.message, "The draft angle must be less than 89°", "{a}");
    }
    // 88.9 passes the rule: whatever OCCT makes of it, the reason is not the rule's
    if let Err(e) = taper(&b, vec![side(&b)], 88.9) {
        assert_ne!(e.summary, "too steep", "{}", e.message);
    }
}

#[test]
fn a_draft_with_nothing_picked_says_to_pick_faces() {
    let b = plate();
    let e = why(taper(&b, vec![], 5.0));
    assert_eq!(e.summary, "no faces");
    assert_eq!(e.message, "Select the faces to draft");
}

/// A face in the neutral plane has no hinge to lean on (it runs along it):
/// refused in words, and so is a side face about a plane it is parallel to.
#[test]
fn a_draft_of_a_face_in_its_neutral_plane_or_parallel_to_it_is_refused_in_words() {
    let b = plate();
    let bottom = target_at(&b, 2, Kind::Face, [W / 2.0, D / 2.0, 0.0]);
    let parallel = top(&b);
    for face in [bottom, parallel] {
        let e = why(taper(&b, vec![face], 5.0));
        assert_eq!(e.summary, "could not be drafted");
        assert_eq!(
            e.message,
            "A face cannot be drafted about that neutral plane. It is parallel to the plane, or the angle is too steep."
        );
    }
}
