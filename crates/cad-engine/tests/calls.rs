//! Tool calls: a feature made, answered and changed
//! as its tool's call, one shape for every tool,
//! each tool as it moves onto calls.

mod common;

use cad_engine::Engine;
use common::flows::{begin, commit};
use common::*;
use serde_json::{Value, json};

/// The call `feature.get` answers, as JSON.
fn got(e: &mut Engine, doc: cad_core::ids::DocId, feature: &str) -> Value {
    call(e, "feature.get", json!({"doc": doc, "feature": feature}))["call"].clone()
}

/// Fillet: made from a call, answered as the same call, changed to a
/// chamfer and to another radius by calls; a call of no edges refused in
/// words.
#[test]
fn a_fillet_is_made_answered_and_changed_as_its_call() {
    let mut e = Engine::default();
    let doc = part(&mut e, "Calls");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let edge = edge_at(&e, doc, 10.0, 10.0);
    let fillet = |radius: f64| {
        json!({"tool": "feature.fillet", "version": 1,
               "inputs": {"edges": [{"object": "Part", "element": edge}]},
               "params": {"radius": radius}, "options": {"type": "fillet"}})
    };
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "call": fillet(2.0)}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let name = r["feature"].as_str().unwrap().to_owned();
    let c = got(&mut e, doc, &name);
    assert_eq!(c["tool"], "feature.fillet", "{c}");
    assert_eq!(c["options"]["type"], "fillet", "{c}");
    assert_eq!(c["params"]["radius"], 2.0, "{c}");
    assert_eq!(
        c["inputs"]["edges"].as_array().map(Vec::len),
        Some(1),
        "{c}"
    );
    // another radius
    let r = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": name, "call": fillet(3.0)}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    assert_eq!(got(&mut e, doc, &name)["params"]["radius"], 3.0);
    // a chamfer of the same edge, two distances
    let mut chamfer = fillet(0.0);
    chamfer["options"] = json!({"type": "chamfer", "chamfer_type": "two_distances"});
    chamfer["params"] = json!({"size": 1.0, "second": 2.0});
    let r = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": name, "call": chamfer}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    let now = r["feature"].as_str().unwrap().to_owned();
    let c = got(&mut e, doc, &now);
    assert_eq!(c["options"]["chamfer_type"], "two_distances", "{c}");
    assert_eq!(
        (c["params"]["size"].clone(), c["params"]["second"].clone()),
        (json!(1.0), json!(2.0))
    );
    // no edges: refused, said
    let mut none = fillet(1.0);
    none["inputs"] = json!({});
    let why = refused(&mut e, "feature.create", json!({"doc": doc, "call": none}));
    assert!(why.contains("Select edges"), "{why}");
}

/// What the engine says of each pick: a fillet's edge used; a radius too big for
/// it, refused, saying so, in its preview's answer and in its get.
#[test]
fn every_pick_comes_back_with_a_verdict() {
    let mut e = Engine::default();
    let doc = part(&mut e, "Verdicts");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let edge = edge_at(&e, doc, 10.0, 10.0);
    let fillet = |radius: f64| {
        json!({"tool": "feature.fillet", "version": 1,
               "inputs": {"edges": [{"object": "Part", "element": edge}]},
               "params": {"radius": radius}, "options": {"type": "fillet"}})
    };
    begin(&mut e, doc, "Fillet");
    let r = call(
        &mut e,
        "feature.create",
        json!({"doc": doc, "scope": "feature", "call": fillet(1.0)}),
    );
    assert_eq!(r["verdicts"], json!({"edges": [{"verdict": "ok"}]}), "{r}");
    let name = r["feature"].as_str().unwrap().to_owned();
    let r = call(
        &mut e,
        "feature.update",
        json!({"doc": doc, "feature": name, "scope": "feature", "call": fillet(50.0)}),
    );
    assert_eq!(r["recompute"]["ok"], false, "{r}");
    let said = &r["verdicts"]["edges"][0];
    assert_eq!(said["verdict"], "refused", "{r}");
    assert!(
        text_of(&said["reason"]).is_some_and(|w| !w.is_empty()),
        "{r}"
    );
    commit(&mut e, doc);
    let got = call(&mut e, "feature.get", json!({"doc": doc, "feature": name}));
    assert_eq!(got["verdicts"]["edges"][0]["verdict"], "refused", "{got}");
}

/// A call with what its tool does not have is refused, naming it and what the
/// tool has: left out without a word, the feature was not the
/// one asked for. A call from before a surface's tension was a number keeps the
/// tension it says.
#[test]
fn a_call_with_what_its_tool_does_not_have_is_refused() {
    let mut e = Engine::default();
    let doc = part(&mut e, "Strays");
    boss(&mut e, doc, 0.0, 0.0, 10.0, 10.0, 5.0);
    let edge = edge_at(&e, doc, 10.0, 10.0);
    let good = json!({"tool": "feature.fillet", "version": 1,
                      "inputs": {"edges": [{"object": "Part", "element": edge}]},
                      "params": {"radius": 2.0}, "options": {"type": "fillet"}});
    let made = call(&mut e, "feature.create", json!({"doc": doc, "call": good}));
    let name = made["feature"].as_str().unwrap().to_owned();
    for (part, id, value, says) in [
        (
            "inputs",
            "corners",
            json!([]),
            "does not have an input called corners",
        ),
        (
            "params",
            "radios",
            json!(1.0),
            "does not have a number called radios",
        ),
        (
            "options",
            "smooth",
            json!(true),
            "does not have an option called smooth",
        ),
        ("options", "type", json!("cove"), "cannot be cove"),
        ("options", "type", json!(true), "cannot be true"),
    ] {
        let mut bad = good.clone();
        bad[part][id] = value;
        let said = refused(&mut e, "feature.create", json!({"doc": doc, "call": bad}));
        assert!(said.contains(says), "{said}");
        let said = refused(
            &mut e,
            "feature.update",
            json!({"doc": doc, "feature": name, "call": bad}),
        );
        assert!(said.contains(says), "{said}");
    }
    // it says what there is instead
    let mut bad = good.clone();
    bad["options"]["type"] = json!("cove");
    let said = refused(&mut e, "feature.create", json!({"doc": doc, "call": bad}));
    assert!(said.contains("fillet, chamfer"), "{said}");
}

#[test]
fn a_tension_said_as_an_option_is_the_number_it_is_now() {
    use cad_protocol::methods::feature::{Stray, ToolCall};
    let old = |version: u32| {
        let mut c = ToolCall::of(&cad_tools::VELAR).with_choice("start_tension", "0.5");
        c.version = version;
        c
    };
    let now = old(1).current(&cad_tools::VELAR).unwrap();
    assert_eq!(now.param("start_tension"), Some(0.5));
    assert!(now.options.is_empty());
    // of the current version it is a mistake
    assert_eq!(
        old(cad_tools::VELAR.version).current(&cad_tools::VELAR),
        Err(Stray::Option("start_tension".into()))
    );
}
