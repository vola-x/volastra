//! What the generated parts must be, whatever was kept: their sizes worked out by
//! hand, an undo that gives the part back, a feature that fails and says why.

use cad_baselines::kept;
use cad_baselines::model::{BIG_BODIES, CHAIN_TEETH, FAN_BODIES, Models, big_box};

fn models() -> Models {
    kept().expect("the answers kept")
}

#[test]
fn a_change_undone_gives_the_part_back_and_a_failure_says_why() {
    for (name, p) in models().parts {
        assert!(
            p.bodies.iter().all(|b| b.valid && b.solids == 1),
            "{name}: whole bodies"
        );
        assert_ne!(p.change.bodies, p.bodies, "{name}: a change shows");
        assert_eq!(p.undo.bodies, p.bodies, "{name}: undone");
        assert_eq!(p.redo.bodies, p.change.bodies, "{name}: done again");
        assert_eq!(p.failed.state, "error", "{name}: a fillet too big fails");
        assert!(!p.failed.kept_old_shape, "{name}: and shows no old shape");
        let after = &p.failed.after_partial;
        assert_eq!(after.state, "error", "{name}: still, another change after");
        assert!(!after.message.is_empty(), "{name}: saying why");
        assert_eq!(p.failed.undone, "ok", "{name}: an undo mends it");
        assert_eq!(p.open.bodies, p.bodies, "{name}: opened as it was saved");
        assert_eq!(p.open.touched, Some(0), "{name}: opening builds nothing");
    }
}

#[test]
fn the_big_parts_boxes_are_the_size_they_were_drawn() {
    let models = models();
    let big = &models.parts["big"];
    assert_eq!(big.bodies.len(), BIG_BODIES);
    for (k, b) in big.bodies.iter().enumerate() {
        let (_, _, w, h, l) = big_box(k);
        // every tenth has a fillet of 1, which takes (1 - pi/4) of a unit
        // square along its length
        let less = match k % 10 {
            0 => (1.0 - std::f64::consts::FRAC_PI_4) * l,
            _ => 0.0,
        };
        let volume = w * h * l - less;
        assert!((b.volume - volume).abs() < 1e-9, "{k}: {}", b.volume);
    }
}

/// One feature changed builds itself and what stands on it, no more.
#[test]
fn a_change_builds_what_stands_on_it_alone() {
    let models = models();
    let built = |name: &str| models.parts[name].change.recomputed;
    assert_eq!(built("big"), Some(1), "one body among 290");
    assert_eq!(
        built("chain"),
        Some(1 + 2 * CHAIN_TEETH as i64),
        "the plate and every fillet after it"
    );
    assert_eq!(
        built("fan"),
        Some(1 + FAN_BODIES as i64 + 10),
        "the sketch, every extrusion and fillet"
    );
    assert_eq!(models.model.undo_kept_of_30, 30, "no step is forgotten");
}
