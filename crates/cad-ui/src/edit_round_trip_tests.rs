//! An edit reopened from its call sends that call back as it was: every tool on its contract, in every state its options
//! can be in, its call opened as the app opens an edit
//! (`tool_bind::open_call`) with every param bound to a variable, and sent as
//! its first build after a change sends it (`FeatureTool::rebuild`, what a
//! value typed or a sketch's dimension changed in its panel sends), gives the
//! same options, params, picks and variables, as the engine reads them
//! (`as_read`). Each state is tried plainly, with every signed param
//! negative and with each pick's own say. A field its tool reads out of
//! order or cannot hold would otherwise be written back changed by the
//! first thing the user changes, which is how Direction 2's Up To Surface
//! turned Blind when a sketch's dimension was changed in an Extrude's panel.

use crate::app_state::OpenDocument;
use crate::feature_edit::{FeatureTool, Request, Target};
use cad_core::ids::ObjectName;
use cad_protocol::methods::feature::{Expressions, OptValue, PickRef, ToolCall};
use cad_tools::conformance::{examples, option_states};
use cad_tools::{ALL, OptKind, Options, ParamKind, Tool, Value};
use glam::DVec3;
use std::collections::BTreeSet;

fn blank() -> OpenDocument {
    OpenDocument::new(
        cad_core::ids::DocId(1),
        cad_core::document::DocumentState::default(),
    )
}

/// The states to try: every one a condition reads (`option_states`), and
/// each other option at each of its other values once, in the first of
/// those states where it exists.
fn states(tool: &Tool) -> Vec<Options> {
    let mut out = option_states(tool);
    let read: BTreeSet<&str> = out
        .iter()
        .flat_map(|s| tool.options.iter().filter(move |o| s.get(o.id).is_some()))
        .map(|o| o.id)
        .collect();
    let mut tried: BTreeSet<(&str, String)> = BTreeSet::new();
    let mut more = vec![];
    for s in &out {
        for o in tool.options_now(s).filter(|o| !read.contains(o.id)) {
            let values: Vec<Value> = match &o.kind {
                OptKind::OneOf { choices, .. } => choices
                    .iter()
                    .filter(|c| c.built && tool.chosen(s, o.id) != Some(c.id))
                    .map(|c| Value::Choice(c.id.to_owned()))
                    .collect(),
                OptKind::Switch { built: true, .. } => vec![Value::Switch(!tool.is_on(s, o.id))],
                _ => vec![],
            };
            for v in values {
                if tried.insert((o.id, format!("{v:?}"))) {
                    let mut s = s.clone();
                    s.set(o.id, v);
                    more.push(s);
                }
            }
        }
    }
    out.extend(more);
    out
}

/// A value of `p` unlike its start, inside its range: a dropped param read
/// back as its start shows.
fn value_of(p: &cad_tools::Param) -> f64 {
    let v = match p.kind {
        ParamKind::Count => (p.default + 2.0).round().max(2.0),
        _ if p.default.abs() > 1e-9 => p.default * 1.5 + 0.25,
        _ => 3.25,
    };
    match p.range {
        Some((least, most)) if v > most || v < least => {
            let mid = (least + most) / 2.0;
            if p.kind == ParamKind::Count {
                mid.round()
            } else {
                mid
            }
        }
        _ => v,
    }
}

/// `n` picks for input `i`, each named as the engine names what its set
/// takes first.
fn picks_for(i: &cad_tools::Input, set: cad_tools::Picks, k: usize, n: usize) -> Vec<PickRef> {
    use cad_tools::Element as E;
    let first = examples(set).into_iter().next();
    (1..=n)
        .map(|j| {
            let at = j + k * 10;
            // a Cut's piece, by where it was clicked, as the engine names it
            if i.id == "pieces" {
                return PickRef {
                    at: Some([at as f64, 1.0, 2.0]),
                    ..PickRef::of(ObjectName::from(""), "Piece")
                };
            }
            match first {
                Some(E::Face(_)) => PickRef::of(ObjectName::from("Body"), &format!("Face{at}")),
                Some(E::Edge(_)) => PickRef::of(ObjectName::from("Body"), &format!("Edge{at}")),
                Some(E::Vertex) => PickRef::of(ObjectName::from("Body"), &format!("Vertex{at}")),
                Some(E::Curve { .. }) => {
                    PickRef::of(ObjectName::from("Sketch"), &format!("Edge{at}"))
                }
                Some(E::SketchPoint { .. }) => {
                    PickRef::of(ObjectName::from("Sketch"), &format!("Vertex{at}"))
                }
                Some(E::Region) => PickRef {
                    inside: Some([at as f64, 2.0 * at as f64]),
                    ..PickRef::of(ObjectName::from("Sketch"), &format!("Face{at}"))
                },
                Some(E::Place) => PickRef {
                    at: Some([at as f64, 0.0, 0.0]),
                    ..PickRef::of(ObjectName::from("Body"), &format!("Face{at}"))
                },
                Some(E::Instance) => PickRef::of(ObjectName::from(""), &format!("{at},1")),
                Some(E::Body) => PickRef::whole(ObjectName::from(format!("Body{at}").as_str())),
                Some(E::Feature) => {
                    PickRef::whole(ObjectName::from(format!("Feature{at}").as_str()))
                }
                Some(E::Plane) => PickRef::whole(ObjectName::from(format!("Plane{at}").as_str())),
                Some(E::Axis) => PickRef::whole(ObjectName::from(format!("Axis{at}").as_str())),
                Some(E::Point) => PickRef::whole(ObjectName::from(format!("Point{at}").as_str())),
                _ => PickRef::whole(ObjectName::from(format!("Sketch{at}").as_str())),
            }
        })
        .collect()
}

/// The call of `tool` an engine answers `feature.get` with under `s`: each
/// option that exists as `s` has it (an undecided one not sent), each param
/// that exists at a value unlike its start, each input that exists with
/// picks of what it takes.
fn call_in(tool: &Tool, s: &Options, way: Way) -> ToolCall {
    let mut call = ToolCall::of(tool);
    for o in tool.options_now(s) {
        match o.kind {
            OptKind::OneOf { .. } => {
                if let Some(c) = tool.chosen(s, o.id) {
                    call = call.with_choice(o.id, c);
                }
            }
            OptKind::Switch { .. } => call = call.with_switch(o.id, tool.is_on(s, o.id)),
            OptKind::Text => {}
        }
    }
    for p in tool.params_now(s) {
        let v = value_of(p);
        call = call.with_param(
            p.id,
            if way == Way::Turned && signed(tool, p) {
                -v
            } else {
                v
            },
        );
    }
    for (k, i) in tool.inputs_now(s).enumerate() {
        // as many as it needs, one at least; with their own say, three where
        // it takes them, so a chain's links are said between them
        let least = i.count.least().max(1);
        let n = match way {
            Way::Said => i.count.most().map_or(3, |most| most.min(3)).max(least),
            _ => least,
        };
        // their own say is for some of what an input takes (a loft's edges,
        // never its faces): those are the ones given it, where they can make
        // what is asked (a loft's edges a surface alone)
        let surface = tool.chosen(s, "result").is_none_or(|r| r == "surface");
        let each = i.each.filter(|_| way == Way::Said && surface);
        let mut picks = picks_for(i, each.map_or(i.set, |e| e.on), k, n as usize);
        if way == Way::Said {
            say(i, each, &mut picks);
        }
        call = call.with_picks(i.id, picks);
    }
    call
}

/// The params whose minus says nothing an engine builds, which the app reads
/// as their size: Direction 2's length and offset, Shell's and Thicken's
/// thickness and a thin wall's, whose way is an option and which the engine
/// builds by their size (`cad-engine`'s `calls::extrude_end`,
/// `surfaceops`, `cad-features`' `shell.rs`, `profile.rs`), compared as
/// their size (`as_read`); and a hole's depth, a fillet's radius and a
/// chamfer's size, which the engine refuses below nothing, so a reopened edit
/// may say anything of them, and are not tried.
const SIZES: &[(&str, &str)] = &[
    ("feature.extrude", "second"),
    ("feature.extrude", "second_offset"),
    ("feature.shell", "thickness"),
    ("feature.thicken", "thickness"),
    ("feature.extrude", "thickness"),
    ("feature.revolve", "thickness"),
    ("feature.loft", "thickness"),
    ("feature.sweep", "thickness"),
];
const REFUSED_BELOW_NOTHING: &[(&str, &str)] = &[
    ("feature.hole", "depth"),
    ("feature.fillet", "radius"),
    ("feature.fillet", "size"),
];

/// The params no variable drives yet: a tension was one of five values until
/// it was dragged in the view, a draft (`cad-engine`'s
/// `tests/numbers.rs` names them too).
const NOT_BOUND_YET: &[&str] = &["start_tension", "end_tension"];

/// Whether `p` of `tool` is tried below nothing: its range has room there
/// and the engine builds one (`REFUSED_BELOW_NOTHING`).
fn signed(tool: &Tool, p: &cad_tools::Param) -> bool {
    p.range.is_none_or(|(least, _)| least < 0.0)
        && !REFUSED_BELOW_NOTHING.contains(&(tool.id, p.id))
}

/// The calls tried of each state: as `call_in` makes them, every signed param
/// the other way (`signed`), every pick with its own say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Plain,
    Turned,
    Said,
}

/// Each pick's own say, where its input gives one: a choice other than the
/// first, a chain's link said, a solid edge's other face.
fn say(i: &cad_tools::Input, each: Option<cad_tools::Each>, picks: &mut [PickRef]) {
    for (k, p) in picks.iter_mut().enumerate() {
        if let Some(each) = each {
            p.choice = each.choices.last().map(|c| c.id.to_owned());
            p.other_face = true;
        }
        if i.chains && k > 0 {
            p.joined = Some(k % 2 == 1);
        }
    }
}

/// `call` as the engine reads it: each of `SIZES` its size; a pick of an input whose picks each have
/// a choice of their own (`Input::each`) has the call's option of that id
/// where it has none (Velar's Meets the surfaces), the first choice being
/// none said; the option itself says nothing more. A Cut's pieces are where
/// they were clicked alone (`cad-engine`'s `surfaceops`), the app naming
/// each for its box.
fn as_read(tool: &Tool, call: &ToolCall) -> ToolCall {
    let mut call = call.clone();
    for (id, v) in call.params.iter_mut() {
        if SIZES.contains(&(tool.id, id.as_str())) {
            *v = v.abs();
        }
    }
    for p in call.inputs.get_mut("pieces").into_iter().flatten() {
        *p = PickRef {
            at: p.at,
            ..PickRef::default()
        };
    }
    for i in tool.inputs {
        let Some(each) = i.each else { continue };
        let all = call.choice(each.id).map(str::to_owned);
        let first = each.choices.first().map(|c| c.id);
        for p in call.inputs.get_mut(i.id).into_iter().flatten() {
            p.choice = p
                .choice
                .take()
                .or(all.clone())
                .filter(|c| Some(c.as_str()) != first);
        }
        if tool.options.iter().any(|o| o.id == each.id) {
            call.options.remove(each.id);
        }
    }
    call
}

/// What differs between the call sent and the call built back, a line each.
fn differences(tool: &Tool, sent: &ToolCall, back: &ToolCall) -> Vec<String> {
    let (sent, back) = (&as_read(tool, sent), &as_read(tool, back));
    let mut out = vec![];
    let ids: BTreeSet<&String> = sent.options.keys().chain(back.options.keys()).collect();
    for id in ids {
        let (a, b) = (sent.options.get(id), back.options.get(id));
        if a != b {
            out.push(format!("option {id}: {} -> {}", opt(a), opt(b)));
        }
    }
    let ids: BTreeSet<&String> = sent.params.keys().chain(back.params.keys()).collect();
    for id in ids {
        let (a, b) = (sent.param(id), back.param(id));
        let same = match (a, b) {
            (Some(a), Some(b)) => (a - b).abs() < 1e-9,
            (None, None) => true,
            _ => false,
        };
        if !same {
            out.push(format!("param {id}: {a:?} -> {b:?}"));
        }
    }
    let ids: BTreeSet<&String> = sent.inputs.keys().chain(back.inputs.keys()).collect();
    let named = |p: &PickRef| {
        let said = (p.choice.clone(), p.joined, p.other_face);
        (p.object.clone(), p.element.clone(), p.inside, p.at, said)
    };
    for id in ids {
        let a: Vec<_> = sent.input(id).iter().map(named).collect();
        let b: Vec<_> = back.input(id).iter().map(named).collect();
        if a != b {
            out.push(format!("input {id}: {a:?} -> {b:?}"));
        }
    }
    out
}

fn opt(v: Option<&OptValue>) -> String {
    match v {
        Some(OptValue::Choice(c)) => c.clone(),
        Some(OptValue::Switch(on)) => on.to_string(),
        None => "(none)".into(),
    }
}

/// `call` opened as the app opens an edit (`KernelReply::FeatureLoaded`),
/// every param bound to a variable as the engine says it (`feature.get`'s
/// expressions, by param id), then built as its next build sends it: its
/// call and the expressions that go with it, or its call alone where it
/// sends nothing yet (one still waiting, Move/Copy, which previews itself).
fn reopened(call: &ToolCall) -> Option<(ToolCall, Option<Expressions>)> {
    let kind = crate::tool_bind::kind_of_call(call)?;
    let mut t = FeatureTool::edit_call(
        kind,
        ObjectName::from("Part"),
        DVec3::ZERO,
        DVec3::Z,
        ObjectName::from("Feature"),
        "Feature1".into(),
    );
    if let Some(target @ Target::Sketch(..)) = crate::tool_bind::regions_of_call(call) {
        t.target = target;
    }
    t.expressions = call
        .params
        .keys()
        .map(|id| (id.clone(), format!("v_{id}")))
        .collect();
    crate::tool_bind::open_call(&blank(), &mut t, call);
    t.rebuild();
    let sent = t.take_requests().into_iter().find_map(|r| match r {
        Request::Call {
            call, expressions, ..
        } => Some((call, Some(expressions))),
        _ => None,
    });
    sent.or_else(|| {
        crate::feature_ops::settle_values(&mut t);
        crate::tool_bind::call_of(&t).map(|c| (c, None))
    })
}

#[test]
fn every_edit_reopened_sends_its_call_back_as_it_was() {
    let mut failures = vec![];
    let mut tried = 0;
    // calls whose picks say something of their own, and bound params: what
    // the passes beyond the plain one are there for
    let (mut said, mut bound) = (BTreeSet::new(), 0);
    // what reading a call's options in its contract's order needs
    // (`tool_bind::options_in_order`)
    for tool in ALL {
        for f in cad_tools::conformance::read_in_order(tool) {
            failures.push(format!("{}: {f}", tool.id));
        }
    }
    for tool in ALL {
        // an Import's call is its own (`ImportOp::call`), held by its tests;
        // a mate is an assembly's, no feature tool's
        if tool.id == cad_tools::IMPORT.id
            || crate::tool_bind::kind_of_call(&ToolCall::of(tool)).is_none()
        {
            continue;
        }
        for s in states(tool) {
            for way in [Way::Plain, Way::Turned, Way::Said] {
                let sent = call_in(tool, &s, way);
                tried += 1;
                let says = |p: &PickRef| p.choice.is_some() || p.joined.is_some() || p.other_face;
                if sent.inputs.values().flatten().any(says) {
                    said.insert(tool.id);
                }
                let Some((back, expressions)) = reopened(&sent) else {
                    failures.push(format!("{}: {s:?}: nothing built back", tool.id));
                    continue;
                };
                for d in differences(tool, &sent, &back) {
                    failures.push(format!("{} {way:?}: {:?}: {d}", tool.id, sent.options));
                }
                // each param still bound to its variable
                if let Some(e) = expressions {
                    bound += usize::from(!e.is_empty());
                    let bound = |id: &&String| !NOT_BOUND_YET.contains(&id.as_str());
                    for id in (back.params.keys().filter(bound)).filter(|id| !e.contains_key(*id)) {
                        failures.push(format!(
                            "{} {way:?}: {:?}: param {id}: its variable dropped",
                            tool.id, sent.options
                        ));
                    }
                }
            }
        }
    }
    assert!(tried > 100, "only {tried} calls tried");
    // every tool whose picks can each say something reached with them said
    let saying: BTreeSet<&str> = ALL
        .iter()
        .filter(|t| t.inputs.iter().any(|i| i.each.is_some() || i.chains))
        .map(|t| t.id)
        .collect();
    assert_eq!(said, saying, "tools tried with their picks' own say");
    assert!(bound > 100, "only {bound} calls sent with variables");
    assert!(
        failures.is_empty(),
        "{} of {tried} calls came back changed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
