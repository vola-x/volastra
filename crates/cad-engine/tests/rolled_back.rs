//! A feature edited with the part rolled back to it (`Scope::Feature`): its updates build it alone, what comes after waiting
//! for the session's end, which builds it (committed, as edited; aborted,
//! as it was). A sketch of it changed there is asked the same way
//! (`sketch.apply`'s scope).

mod common;

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_protocol::geometry::GEOMETRY;
use cad_protocol::sketch::Geometry;
use common::flows::{abort, begin, commit};
use common::*;
use serde_json::{Value, json};

/// The part's top at the bar: the highest z of its bodies' boxes.
fn top(e: &mut Engine, doc: DocId) -> f64 {
    let g = call(e, GEOMETRY, json!({"doc": doc}));
    g["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["box"][1][2].as_f64().unwrap())
        .fold(f64::MIN, f64::max)
}

/// A box 5 high with a fillet after it, its extrude made 8 high rolled back.
fn edited(scope: &str) -> (Engine, DocId) {
    let mut e = Engine::default();
    let doc = part(&mut e, "Box");
    let extrude = boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
    let f = fillet(&mut e, doc, 0.0, 0.0, 1.0);
    assert_eq!(f["recompute"]["ok"], true, "{f}");
    assert!((top(&mut e, doc) - 5.0).abs() < 1e-6);
    let got = call(
        &mut e,
        "feature.get",
        json!({"doc": doc, "feature": extrude}),
    );
    let mut c = got["call"].clone();
    c["params"]["distance"] = json!(8.0);
    begin(&mut e, doc, "Edit Extrude");
    let r = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": extrude, "call": c, "scope": scope}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    (e, doc)
}

#[test]
fn rolled_back_what_comes_after_waits_for_the_commit() {
    let (mut e, doc) = edited("feature");
    assert!(
        (top(&mut e, doc) - 5.0).abs() < 1e-6,
        "the fillet not built again while the extrude is edited"
    );
    commit(&mut e, doc);
    assert!(
        (top(&mut e, doc) - 8.0).abs() < 1e-6,
        "built as edited once committed"
    );
}

#[test]
fn rolled_back_and_aborted_the_part_is_as_it_was() {
    let (mut e, doc) = edited("feature");
    abort(&mut e, doc);
    assert!((top(&mut e, doc) - 5.0).abs() < 1e-6);
    let g = call(&mut e, GEOMETRY, json!({"doc": doc}));
    assert!(
        g["features"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["state"] == "ok"),
        "{g}"
    );
}

#[test]
fn the_final_part_builds_everything_at_once() {
    let (mut e, doc) = edited("all");
    assert!((top(&mut e, doc) - 8.0).abs() < 1e-6);
    commit(&mut e, doc);
    assert!((top(&mut e, doc) - 8.0).abs() < 1e-6);
}

// ------------------------------------------------- a sketch of it changed

/// Two boxes from one sketch, 20 by 10, the first 5 high and the second 8,
/// each a body of its own; a fillet of the first and a box elsewhere between
/// them, and another after.
struct Shared {
    e: Engine,
    doc: DocId,
    sketch: String,
    first: String,
    second: String,
}

impl Shared {
    fn new() -> Self {
        let mut e = Engine::default();
        let doc = part(&mut e, "Shared");
        let first = boss(&mut e, doc, 0.0, 0.0, 20.0, 10.0, 5.0);
        let sketch = sketch_under(&mut e, doc, &first);
        let f = fillet(&mut e, doc, 0.0, 0.0, 1.0);
        assert_eq!(f["recompute"]["ok"], true, "{f}");
        boss(&mut e, doc, 60.0, 0.0, 5.0, 5.0, 5.0);
        let second = call(
            &mut e,
            "feature.create",
            json!({"doc": doc, "call": {"tool": "feature.extrude", "version": 1,
                "inputs": {"profile": [{"object": sketch}]}, "params": {"distance": 8.0},
                "options": {"end": "blind", "operation": "add", "merge": false}}}),
        );
        assert_eq!(second["recompute"]["ok"], true, "{second}");
        let second = second["feature"].as_str().unwrap().to_owned();
        boss(&mut e, doc, 80.0, 0.0, 5.0, 5.0, 5.0);
        Self {
            e,
            doc,
            sketch,
            first,
            second,
        }
    }

    /// The sketch made `w` wide, asked with `scope`; left out where none.
    fn widen(&mut self, w: f64, scope: Option<&str>) -> Value {
        let c = [[0.0, 0.0], [w, 0.0], [w, 10.0], [0.0, 10.0]];
        let ops: Vec<Value> = (0..4)
            .map(|i| {
                let side = Geometry::Line {
                    start: c[i],
                    end: c[(i + 1) % 4],
                };
                json!({"op": "set_geometry", "geo": i, "geometry": side})
            })
            .collect();
        let mut p = json!({"doc": self.doc, "sketch": self.sketch, "name": "Widen", "ops": ops});
        if let Some(scope) = scope {
            p["scope"] = json!(scope);
        }
        call(&mut self.e, "sketch.apply", p)
    }

    /// `feature`'s own call again, as the pane asks once its sketch changed.
    fn again(&mut self, feature: &str, scope: &str) {
        let of = json!({"doc": self.doc, "feature": feature});
        let got = call(&mut self.e, "feature.get", of);
        let r = call(
            &mut self.e,
            "feature.update",
            json!({"doc": self.doc, "feature": feature, "call": got["call"], "scope": scope}),
        );
        assert_eq!(r["recompute"]["ok"], true, "{r}");
    }

    /// How many objects `f` had built.
    fn builds(&mut self, f: impl FnOnce(&mut Self)) -> u64 {
        let before = self.e.docs[&self.doc].built_anew;
        f(self);
        self.e.docs[&self.doc].built_anew - before
    }

    fn volumes(&self) -> Vec<(u64, String)> {
        volumes(&self.e, self.doc)
    }

    /// Every object's result, element by element, and the tree and its undo
    /// list: what a session leaves.
    fn left(&mut self) -> (Vec<(u64, Vec<String>)>, Value) {
        (
            results(&self.e, self.doc),
            state(&mut self.e, self.doc)["part"].clone(),
        )
    }
}

fn sketch_under(e: &mut Engine, doc: DocId, feature: &str) -> String {
    let got = call(e, "feature.get", json!({"doc": doc, "feature": feature}));
    let profile = &got["call"]["inputs"]["profile"][0]["object"];
    profile.as_str().unwrap_or_else(|| panic!("{got}")).into()
}

/// Rolled back to the first box, a change of the sketch builds it and nothing
/// made from it, and the update after it the box alone: two objects of the
/// part's, whatever comes after. All of it is built at the commit.
#[test]
fn a_sketch_changed_rolled_back_builds_alone_and_the_rest_at_the_commit() {
    let mut s = Shared::new();
    let before = s.volumes();
    begin(&mut s.e, s.doc, "Edit Extrude");
    let n = s.builds(|s| {
        let r = s.widen(30.0, Some("feature"));
        assert_eq!(r["state"]["geometry"][0]["geometry"]["end"][0], 30.0, "{r}");
    });
    assert_eq!(n, 1, "the sketch");
    assert_eq!(s.volumes(), before, "what comes after waits");
    let first = s.first.clone();
    let n = s.builds(|s| s.again(&first, "feature"));
    assert_eq!(n, 1, "the box");
    assert_eq!(s.volumes(), before, "and still waits");
    let (e, doc) = (&mut s.e, s.doc);
    commit(e, doc);
    assert_ne!(s.volumes(), before);

    // as every build done each time comes to
    let mut all = Shared::new();
    begin(&mut all.e, all.doc, "Edit Extrude");
    all.widen(30.0, Some("all"));
    assert_eq!(all.volumes(), s.volumes(), "built at once");
    let first = all.first.clone();
    all.again(&first, "all");
    commit(&mut all.e, all.doc);
    assert_eq!(all.left(), s.left());
    // a request that says nothing of it is the same
    let mut old = Shared::new();
    begin(&mut old.e, old.doc, "Edit Extrude");
    old.widen(30.0, None);
    assert_eq!(old.volumes(), s.volumes(), "built at once");
    let first = old.first.clone();
    old.again(&first, "all");
    commit(&mut old.e, old.doc);
    assert_eq!(old.left(), s.left());
}

/// The later of the two boxes edited: the sketch's change reaches the first
/// with the update of the second, which is built on it.
#[test]
fn a_sketch_two_features_use_reaches_both() {
    let edit = |scope: &str| {
        let mut s = Shared::new();
        let before = s.volumes();
        begin(&mut s.e, s.doc, "Edit Extrude");
        s.widen(30.0, Some(scope));
        assert_eq!(s.volumes() == before, scope == "feature");
        let second = s.second.clone();
        s.again(&second, scope);
        commit(&mut s.e, s.doc);
        s.left()
    };
    let (alone, all) = (edit("feature"), edit("all"));
    assert_eq!(alone, all);
}

/// A dimension changed and OK at once: no update of the feature comes between.
#[test]
fn a_sketch_changed_rolled_back_with_no_update_after_it_is_built_at_the_commit() {
    let edit = |scope: &str| {
        let mut s = Shared::new();
        begin(&mut s.e, s.doc, "Edit Extrude");
        s.widen(30.0, Some(scope));
        commit(&mut s.e, s.doc);
        s.left()
    };
    assert_eq!(edit("feature"), edit("all"));
}

/// Cancel: the sketch and everything made from it as they were, with nothing
/// built again but what the changes built.
#[test]
fn a_sketch_changed_rolled_back_and_aborted_is_as_it_was() {
    let mut s = Shared::new();
    let before = s.left();
    let drawn = |s: &mut Shared| {
        let of = json!({"doc": s.doc, "sketch": s.sketch});
        call(&mut s.e, "sketch.get", of)["geometry"].clone()
    };
    let sketch = drawn(&mut s);
    begin(&mut s.e, s.doc, "Edit Extrude");
    for w in [30.0, 26.0] {
        s.widen(w, Some("feature"));
        let first = s.first.clone();
        s.again(&first, "feature");
    }
    let n = s.builds(|s| abort(&mut s.e, s.doc));
    assert_eq!(n, 0, "every result is still kept");
    assert_eq!(drawn(&mut s), sketch);
    assert_eq!(s.left(), before);
}
