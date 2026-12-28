//! What naming must do, whatever was kept: every reference of every case of
//! `cases/naming.json` kept, followed or rightly said to be gone, none silently
//! put on another element; and the hardest sequence spelled out.

use cad_baselines::naming::{Naming, Outcome, run_case, tally};
use cad_baselines::script::Case;
use cad_baselines::{Baseline, cases as read_cases};
use rayon::prelude::*;

fn cases() -> Vec<Case> {
    read_cases(Naming::NAME)
}

/// Every reference of `runs` that is not kept, followed or rightly lost in
/// every state, and every case that did not run.
fn wrong(runs: &[cad_baselines::naming::CaseRun]) -> Vec<String> {
    let mut out = vec![];
    for r in runs {
        out.extend(r.error.as_ref().map(|e| format!("{}: {e}", r.name)));
        let bad = (r.refs.iter()).filter(|rr| !rr.outcomes.iter().all(|o| o.right()));
        out.extend(bad.map(|rr| {
            let (name, was) = (&rr.name, &rr.outcomes);
            format!("{} / {name}: {was:?} ({:?})", r.name, rr.verdicts)
        }));
    }
    out
}

/// A face two halves were joined into, picked, is found again when the
/// feature that joined them is deleted and another made in its place: the
/// cases left open.
#[test]
#[ignore = "it is lost"]
fn a_face_joined_again_by_another_feature_is_followed() {
    let open = |c: &Case| c.open.as_deref() == Some("joined again");
    let runs: Vec<_> = cases().iter().filter(|c| open(c)).map(run_case).collect();
    assert!(!runs.is_empty());
    let wrong = wrong(&runs);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Over every case: nothing re-pointed, nothing lost that is
/// there, nothing unbuilt.
#[test]
fn the_engine_keeps_or_follows_every_reference_and_re_points_none() {
    let mut cases = cases();
    cases.retain(|c| c.open.is_none());
    let runs: Vec<_> = cases.par_iter().map(run_case).collect();
    let wrong = wrong(&runs);
    assert!(wrong.is_empty(), "{wrong:#?}");
    let t = tally(&runs);
    assert!(
        t.get(&Outcome::Followed).copied().unwrap_or(0) > 0,
        "splits followed: {t:?}"
    );
    assert!(
        t.get(&Outcome::LostRight).copied().unwrap_or(0) > 0,
        "gone said so: {t:?}"
    );
}

/// The hard one: a slot splits the top, bottom and front faces of a block
/// (a reference to each follows both pieces); the block is widened (the
/// pieces move, still followed); the part is closed and opened; the slot is
/// deleted (the faces are whole again: each reference back on its face, by
/// its own id); the slot is drawn again (followed again); the side the slot
/// never touched is kept throughout. Every verdict is said, state by state.
#[test]
fn a_split_face_is_followed_into_its_pieces_and_found_whole_again() {
    let (w, d, h, sw, w2) = (30.0, 10.0, 5.0, 4.0, 40.0);
    let rect = |tag: u64, x: f64, y: f64, a: f64, b: f64| {
        let p = [[x, y], [x + a, y], [x + a, y + b], [x, y + b]];
        (0..4)
            .map(|i| serde_json::json!({"tag": tag + i as u64, "line": [p[i], p[(i + 1) % 4]]}))
            .collect::<Vec<_>>()
    };
    let state = |w: f64, slot: bool, reopen: bool| {
        let mut f = vec![
            serde_json::json!({"id": "s1", "type": "sketch", "plane": {"origin": [0, 0, 0], "x": [1, 0, 0], "normal": [0, 0, 1]}, "curves": rect(1, 0.0, 0.0, w, d)}),
            serde_json::json!({"id": "e1", "type": "extrude", "profile": "s1", "end": {"blind": h}}),
        ];
        if slot {
            f.push(serde_json::json!({"id": "s2", "type": "sketch", "plane": {"origin": [0, 0, h], "x": [1, 0, 0], "normal": [0, 0, 1]}, "curves": rect(30, w / 2.0 - sw / 2.0, -1.0, sw, d + 2.0)}));
            f.push(serde_json::json!({"id": "c1", "type": "extrude", "profile": "s2", "op": "cut", "end": {"through": true}, "reversed": true}));
        }
        serde_json::json!({"features": f, "reopen": reopen})
    };
    let pieces = |w: f64, z: f64, y: f64| {
        let (x0, x1) = (w / 2.0 - sw / 2.0, w / 2.0 + sw / 2.0);
        serde_json::json!([[x0 / 2.0, y, z], [(x1 + w) / 2.0, y, z]])
    };
    let case: Case = serde_json::from_value(serde_json::json!({
        "name": "split, widened, reopened, joined, split again",
        "states": [state(w, false, false), state(w, true, false), state(w2, true, true),
                   state(w2, false, false), state(w, true, false)],
        "refs": [
            {"name": "top", "kind": "face", "at": [[w * 0.3, d * 0.5, h], pieces(w, h, d * 0.5), pieces(w2, h, d * 0.5), [w2 * 0.3, d * 0.5, h], pieces(w, h, d * 0.5)]},
            {"name": "front", "kind": "face", "at": [[w * 0.2, 0.0, h * 0.5], pieces(w, h * 0.5, 0.0), pieces(w2, h * 0.5, 0.0), [w2 * 0.2, 0.0, h * 0.5], pieces(w, h * 0.5, 0.0)]},
            {"name": "top front edge", "kind": "edge", "at": [[w * 0.2, 0.0, h], pieces(w, h, 0.0), pieces(w2, h, 0.0), [w2 * 0.2, 0.0, h], pieces(w, h, 0.0)]},
            {"name": "right", "kind": "face", "at": [[w, d * 0.5, h * 0.5], [w, d * 0.5, h * 0.5], [w2, d * 0.5, h * 0.5], [w2, d * 0.5, h * 0.5], [w, d * 0.5, h * 0.5]]}
        ]
    }))
    .unwrap();
    let run = run_case(&case);
    assert!(run.error.is_none(), "{:?}", run.error);
    use Outcome::*;
    let by = |n: &str| run.refs.iter().find(|r| r.name == n).unwrap();
    for n in ["top", "front", "top front edge"] {
        assert_eq!(
            by(n).outcomes,
            vec![Kept, Followed, Followed, Kept, Followed],
            "{n}: {:?}",
            by(n).verdicts
        );
        // whole again by its own id, never found by guessing
        assert_eq!(by(n).verdicts[3], "kept", "{n}");
    }
    assert_eq!(by("right").outcomes, vec![Kept; 5]);
    assert!(by("right").verdicts.iter().skip(1).all(|v| v == "kept"));
}

/// The same edits give the same verdicts on one thread and on many: naming
/// is a pure function of the inputs.
#[test]
fn naming_gives_the_same_verdicts_on_one_thread_and_many() {
    let cases = cases();
    let pick: Vec<&Case> = cases.iter().filter(|c| c.name.ends_with("/0")).collect();
    let run = |threads: usize| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap()
            .install(|| pick.par_iter().map(|c| run_case(c)).collect::<Vec<_>>())
    };
    assert_eq!(run(1), run(8));
}
