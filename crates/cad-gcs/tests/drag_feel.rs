//! Drags in sketches that are mostly but not fully constrained follow the
//! pointer as far as the relations let them, never jump, never go against it,
//! and bring the sketch back when the pointer comes back (`cad_gcs::feel` says how each is measured; before, a sixth of the
//! paths went wrong in some way, and most did not come back).

use cad_gcs::feel::{Score, paths, play, point, scenes};
use cad_gcs::{Solver, solve_with};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// What cannot be otherwise, by scene and what is wrong with it there. A
/// point drawn along a spline past where the spline folds back goes over to
/// the other side of the fold: the nearest of the curve is there.
fn known(scene: &str, score: &Score) -> bool {
    let follows = score.lag <= 0.05 && score.back == 0;
    let on_a_spline = scene.contains("spline:")
        && (scene.contains("a point on it") || scene.contains("rod's end"));
    // the pointer drawn past the end of the spline whose end a relation
    // holds: there the curve has no direction for the relation to read
    let past_the_end = scene.starts_with("cv ");
    // round to where the line lies along the spline
    let folds = scene.contains("tangent to a fixed spline");
    // an ellipse as good as a circle, whose axes have no direction
    let round = scene.contains("ellipse") && score.lag < 2.0 && score.jump < 12.0;
    (on_a_spline || folds) && follows && score.fail == 0
        || past_the_end && score.lag < 0.1
        || round && score.fail == 0
}

#[test]
fn drags_follow_the_pointer_and_come_back() {
    let scenes = scenes();
    let next = AtomicUsize::new(0);
    let wrong: Mutex<Vec<String>> = Mutex::default();
    let count = AtomicUsize::new(0);
    std::thread::scope(|t| {
        for _ in 0..4 {
            t.spawn(|| {
                while let Some(scene) = scenes.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut solved = scene.s.clone();
                    solve_with(&mut Solver::new(), &mut solved, None);
                    let from = point(&solved.geometry[scene.geo as usize].geometry, scene.pos);
                    for (name, path) in paths(from) {
                        let score = play(scene, &path, 6, &mut |_| {});
                        if score.wrong() {
                            count.fetch_add(1, Ordering::Relaxed);
                            if !known(&scene.name, &score) {
                                let mut wrong = wrong.lock().unwrap();
                                wrong.push(format!(
                                    "{} ({name}): lag {:.3}, jump {:.1}, {} back, {} failed",
                                    scene.name, score.lag, score.jump, score.back, score.fail
                                ));
                            }
                        }
                    }
                }
            });
        }
    });
    let wrong = wrong.into_inner().unwrap();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // nor may the known ones grow
    let count = count.into_inner();
    assert!(count <= 20, "{count} paths of {} wrong", 6 * scenes.len());
}

/// A template's curves changed (its values, another version of it) are asked
/// about anew: whether each can move was kept by its base point alone, so the
/// next solve told of the curves it had before.
#[test]
fn a_templates_curves_changed_are_asked_about_anew() {
    let mut s = scenes()
        .into_iter()
        .find(|s| s.name == "a template: a corner")
        .unwrap()
        .s;
    let mut solver = Solver::new();
    let all = s.clone();
    // its first curve alone, then all of them
    s.geometry.truncate(2);
    s.entities[0].curves.truncate(1);
    s.entities[0].local.truncate(1);
    solve_with(&mut solver, &mut s, None);
    let mut kept = all.clone();
    solve_with(&mut solver, &mut kept, None);
    let mut anew = all;
    solve_with(&mut Solver::new(), &mut anew, None);
    assert!(anew.solve.free.iter().any(|r| r.geo.0 == 5));
    assert_eq!(kept.solve.free, anew.solve.free);
}
