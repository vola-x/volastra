//! The sketches of a feature being edited, their dimensions shown and typed
//! in its pane's view, and what a double-click on a copied face opens. GPUI-free, through the mock kernel, which solves
//! sketches as the engine does and builds no solids: the feature's own reply
//! is put in as the engine's would be, and its update is refused, which none
//! of this waits on.

use crate::app_state::{AppState, KernelReply, OpenDocument, block};
use crate::files::tests::{run, state};
use cad_core::ids::{DocId, ElementName, ObjectName};
use cad_protocol::methods::{configuration, feature as pfeature, sketch as psk, variable};
use cad_protocol::sketch::{ConstraintId, Geometry, SketchOp, SketchState};
use glam::DVec3;
use serde_json::{Value, json};

const W: f64 = 1200.0;
const H: f64 = 900.0;

/// The sample part's extrude, made from its sketch.
const PAD: &str = "Pad";

fn ops(v: Value) -> Vec<SketchOp> {
    serde_json::from_value(v).unwrap()
}

fn line(a: [f64; 2], b: [f64; 2]) -> Value {
    json!({"op": "add_geometry", "geometry": {"type": "line", "start": a, "end": b}})
}

fn relation(
    kind: &str,
    first: (i32, &str),
    second: Option<(i32, &str)>,
    value: Option<f64>,
) -> Value {
    let end = |(geo, pos): (i32, &str)| json!({"geo": geo, "pos": pos});
    let mut r = json!({"op": "add_constraint", "kind": kind, "first": end(first)});
    if let Some(s) = second {
        r["second"] = end(s);
    }
    if let Some(v) = value {
        r["value"] = json!(v);
    }
    r
}

/// A triangle from the origin with sides 30, 40 and 50 dimensioned: its
/// lengths are relations 0, 1 and 2.
fn triangle() -> Vec<SketchOp> {
    let c = [[0.0, 0.0], [40.0, 0.0], [0.0, 30.0]];
    let mut v = vec![line(c[0], c[1]), line(c[1], c[2]), line(c[2], c[0])];
    for (i, d) in [40.0, 50.0, 30.0].into_iter().enumerate() {
        v.push(relation("distance", (i as i32, "none"), None, Some(d)));
    }
    for i in 0..3 {
        v.push(relation(
            "coincident",
            (i, "end"),
            Some(((i + 1) % 3, "start")),
            None,
        ));
    }
    ops(json!(v))
}

/// A circle at `x`, its diameter 20 dimensioned (relation 0).
fn circle(x: f64) -> Vec<SketchOp> {
    ops(json!([
        {"op": "add_geometry", "geometry": {"type": "circle", "center": [x, 0.0], "radius": 10.0}},
        relation("diameter", (0, "none"), None, Some(20.0)),
    ]))
}

/// The sample part with sketches of `drawn` in it, by the names it gave them.
fn part(drawn: Vec<Vec<SketchOp>>) -> (AppState, DocId, Vec<ObjectName>) {
    part_and(drawn, |_, _| ())
}

/// The same, and what `also` asks of its kernel.
fn part_and(
    drawn: Vec<Vec<SketchOp>>,
    also: fn(&cad_kernel::KernelClient, DocId),
) -> (AppState, DocId, Vec<ObjectName>) {
    let mut s = state();
    s.kernel_solids = true;
    let (tell, names) = std::sync::mpsc::channel();
    s.worker.submit(move |k| {
        let file = std::path::Path::new("/tmp/i8yc-sample.vola");
        let info = block(k.doc_open(file)).unwrap();
        block(k.variable_set(variable::SetParams {
            doc: info.id,
            name: "width".into(),
            expression: Some("20".into()),
            comment: None,
        }))
        .unwrap();
        for ops in drawn {
            let made = block(k.sketch_create(psk::CreateParams {
                doc: info.id,
                support: psk::SketchSupport::BasePlane {
                    plane: psk::BasePlane::Xy,
                },
                label: None,
            }))
            .unwrap();
            block(k.sketch_apply(psk::ApplyParams {
                doc: info.id,
                sketch: made.sketch.clone(),
                name: cad_words::StepName::plain("Draw"),
                ops,
                scope: Default::default(),
            }))
            .unwrap();
            tell.send(made.sketch).unwrap();
        }
        also(k, info.id);
        KernelReply::ShowcaseBuilt {
            tree: block(k.doc_tree(info.id)).unwrap(),
            problem: None,
        }
    });
    s.settle();
    let doc = s.active().unwrap().id;
    (s, doc, names.try_iter().collect())
}

/// `feature` opens for editing on `call`, as the engine's answer opens it.
fn open(s: &mut AppState, doc: DocId, feature: &str, call: Value) {
    open_without(s, doc, feature, call, &[]);
}

/// The same, the part before it having no face of the names `gone`.
fn open_without(s: &mut AppState, doc: DocId, feature: &str, call: Value, gone: &[&str]) {
    let lost = |e: &&str| {
        json!({"element": {"object": "Part", "element": e}, "points": [],
               "problem": "missing", "label": "Face"})
    };
    let got: pfeature::GetResult = serde_json::from_value(json!({
        "feature": feature,
        "label": format!("{feature}1"),
        "call": call,
        "anchor": [0.0, 0.0, 0.0],
        "axis": [0.0, 0.0, 1.0],
        "lost": gone.iter().map(lost).collect::<Vec<Value>>(),
    }))
    .unwrap();
    s.apply_reply(KernelReply::FeatureLoaded {
        doc,
        got: Box::new(got),
    });
    s.settle();
    assert!(
        s.active().unwrap().feature_tool.is_some(),
        "the edit is open"
    );
}

fn extrude(sketch: &ObjectName) -> Value {
    json!({"tool": "feature.extrude", "version": 1, "inputs": {"profile": [{"object": sketch}]},
           "params": {"distance": 10.0}, "options": {"end": "blind", "operation": "add"}})
}

fn loft(sketches: &[ObjectName]) -> Value {
    let rows: Vec<Value> = sketches.iter().map(|s| json!({"object": s})).collect();
    json!({"tool": "feature.loft", "version": 1, "inputs": {"profiles": rows},
           "options": {"result": "solid", "operation": "add"}})
}

fn doc(s: &AppState) -> &OpenDocument {
    s.active().unwrap()
}

/// The sketches whose dimensions show, as the view would draw them now.
fn shown(s: &mut AppState) -> Vec<ObjectName> {
    s.settle();
    doc(s)
        .pane_sketches
        .iter()
        .map(|p| p.name.clone())
        .collect()
}

fn open_dimension(s: &mut AppState, sketch: &ObjectName, id: u32) {
    run(
        s,
        "feature.edit_dimension",
        json!({"sketch": sketch, "constraint": id}),
    )
    .unwrap();
}

fn type_in(s: &mut AppState, text: &str) {
    for c in text.chars() {
        assert!(s.text_input(&c.to_string(), Some(c), false), "{c}");
    }
}

/// A key as the window sends it: the field's, else the keymap's.
fn key(s: &mut AppState, key: &str) {
    if !s.text_input(key, None, false) {
        s.press(key);
    }
    s.settle();
}

fn value(state: &SketchState, id: u32) -> Option<f64> {
    let of = |c: &&cad_sketch::Constraint| c.id == ConstraintId(id);
    state.constraints.iter().find(of).and_then(|c| c.value)
}

/// A sketch as the part has it: what the mock solved.
fn drawn<'a>(s: &'a AppState, sketch: &ObjectName) -> &'a SketchState {
    &doc(s).sketches[sketch].0
}

/// What the open field says is wrong with what is typed.
fn refused(s: &AppState) -> Option<String> {
    let p = doc(s).pane_typing()?;
    p.editor
        .dim_edit
        .as_ref()?
        .field
        .error
        .as_ref()
        .map(|e| e.english())
}

fn running(s: &AppState) -> bool {
    doc(s).feature_tool.is_some()
}

/// Edited, a feature's sketch shows its dimensions, and the panel's keys say
/// so; made, it shows none, and no other sketch of the part ever does. A
/// double-click on one types it: Enter sends it to the sketch inside the
/// edit's step, and what is drawn follows. Cancel puts the sketch back.
#[test]
fn a_feature_edited_shows_its_sketchs_dimensions_and_changes_one() {
    let (mut s, id, names) = part(vec![triangle(), circle(80.0)]);
    let (tri, other) = (&names[0], &names[1]);
    run(&mut s, "selection.set", json!({ "object": tri })).unwrap();
    run(&mut s, "feature.extrude", Value::Null).unwrap();
    assert!(
        running(&s) && shown(&mut s).is_empty(),
        "a new one shows none"
    );
    key(&mut s, "escape");

    open(&mut s, id, PAD, extrude(tri));
    assert_eq!(shown(&mut s), [tri.clone()], "its own, not {other}");
    assert!(doc(&s).feature_tool.as_ref().unwrap().dimensions);
    let before = drawn(&s, tri).clone();
    open_dimension(&mut s, tri, 0);
    type_in(&mut s, "36");
    assert_eq!(
        value(drawn(&s, tri), 0),
        Some(40.0),
        "not while it is typed"
    );
    key(&mut s, "enter");
    assert!(doc(&s).pane_typing().is_none() && running(&s));
    assert_eq!(value(drawn(&s, tri), 0), Some(36.0));
    let Geometry::Line { start, end } = drawn(&s, tri).geometry[0].geometry else {
        panic!("a line");
    };
    let long = (end[0] - start[0]).hypot(end[1] - start[1]);
    assert!((long - 36.0).abs() < 1e-6, "{long}");
    // the value read again, as the pane shows it
    let p = &doc(&s).pane_sketches[0];
    assert_eq!(
        p.editor.constraint(ConstraintId(0)).unwrap().value,
        Some(36.0)
    );

    key(&mut s, "escape");
    assert!(!running(&s) && shown(&mut s).is_empty());
    assert_eq!(drawn(&s, tri).constraints, before.constraints, "Cancel");
}

/// Esc leaves a dimension as it was and the edit open; a click anywhere
/// takes what is typed, and what is no value goes.
#[test]
fn esc_leaves_a_dimension_and_a_click_takes_what_is_typed() {
    let (mut s, id, names) = part(vec![triangle()]);
    let tri = &names[0];
    open(&mut s, id, PAD, extrude(tri));
    open_dimension(&mut s, tri, 0);
    type_in(&mut s, "36");
    key(&mut s, "escape");
    assert!(doc(&s).pane_typing().is_none() && running(&s));
    assert_eq!(value(drawn(&s, tri), 0), Some(40.0));
    open_dimension(&mut s, tri, 0);
    type_in(&mut s, "38");
    s.commit_typing();
    s.settle();
    assert_eq!(value(drawn(&s, tri), 0), Some(38.0), "a click");
    // another opened with one typed: that one is taken first
    open_dimension(&mut s, tri, 0);
    type_in(&mut s, "36");
    open_dimension(&mut s, tri, 1);
    assert_eq!(value(drawn(&s, tri), 0), Some(36.0));
    assert!(doc(&s).pane_typing().is_some());
    type_in(&mut s, "x");
    s.commit_typing();
    s.settle();
    assert_eq!(value(drawn(&s, tri), 1), Some(50.0), "x is no length");
    assert!(doc(&s).pane_typing().is_none() && running(&s));
}

/// 0 is refused in its field, nothing asked; a value the sketch does not
/// solve with opens the field again saying why, the sketch as it was, and OK
/// waiting on it does not finish.
#[test]
fn a_value_the_sketch_cannot_take_is_refused_in_its_field() {
    let (mut s, id, names) = part(vec![triangle()]);
    let tri = &names[0];
    open(&mut s, id, PAD, extrude(tri));
    open_dimension(&mut s, tri, 0);
    type_in(&mut s, "0");
    key(&mut s, "enter");
    assert!(refused(&s).is_some(), "0 is no length");
    assert_eq!(value(drawn(&s, tri), 0), Some(40.0));
    key(&mut s, "escape");
    // 30 and 50 close no triangle on 90
    open_dimension(&mut s, tri, 0);
    type_in(&mut s, "90");
    key(&mut s, "enter");
    assert!(refused(&s).is_some(), "it does not solve");
    assert!(running(&s));
    assert_eq!(value(drawn(&s, tri), 0), Some(40.0), "as it was");
    // and as it is, another value is taken
    key(&mut s, "backspace");
    key(&mut s, "backspace");
    type_in(&mut s, "35");
    key(&mut s, "enter");
    assert_eq!(refused(&s), None);
    assert_eq!(value(drawn(&s, tri), 0), Some(35.0));
}

/// A reference dimension reads the geometry: no field opens, and it says so
/// until the next press. One that follows a variable opens on its expression.
#[test]
fn a_reference_says_so_and_one_that_follows_a_variable_opens_on_it() {
    let mut tri = triangle();
    tri.extend(ops(json!([
        {"op": "set_driving", "constraint": 2, "driving": false},
        {"op": "set_expression", "constraint": 0, "expression": "width*2"},
    ])));
    let (mut s, id, names) = part(vec![tri]);
    let tri = &names[0];
    open(&mut s, id, PAD, extrude(tri));
    open_dimension(&mut s, tri, 2);
    assert!(doc(&s).pane_typing().is_none());
    let note = doc(&s).pane_sketches[0].note.clone();
    let (of, said) = note.expect("it says why");
    assert_eq!(of, ConstraintId(2));
    assert!(said.starts_with("A reference dimension"), "{said}");
    assert!(s.commit_typing(), "the next press takes the note away");
    assert!(doc(&s).pane_sketches[0].note.is_none());
    open_dimension(&mut s, tri, 0);
    let p = doc(&s).pane_typing().expect("it opens");
    assert_eq!(p.editor.dim_edit.as_ref().unwrap().field.text(), "width*2");
}

/// One that follows a variable varying by configuration opens no field: its
/// values are the Configuration table's, and it says so.
#[test]
fn one_that_varies_by_configuration_says_where_it_is_changed() {
    let mut tri = triangle();
    tri.extend(ops(json!([
        {"op": "set_expression", "constraint": 0, "expression": "width*2"},
    ])));
    let (mut s, id, names) = part_and(vec![tri], |k, doc| {
        block(k.configuration_add(configuration::AddParams {
            doc,
            name: "Wide".into(),
        }))
        .unwrap();
        block(k.configuration_vary(configuration::VaryParams {
            doc,
            variable: "width".into(),
            varies: true,
        }))
        .unwrap();
    });
    let tri = &names[0];
    open(&mut s, id, PAD, extrude(tri));
    open_dimension(&mut s, tri, 0);
    assert!(doc(&s).pane_typing().is_none());
    let note = doc(&s).pane_sketches[0].note.clone();
    let (of, said) = note.expect("it says why");
    assert_eq!(of, ConstraintId(0));
    assert_eq!(
        said,
        "width is different in each configuration. Change it in the Configuration table."
    );
    assert_eq!(value(drawn(&s, tri), 0), Some(40.0));
    // the others are typed as they were
    open_dimension(&mut s, tri, 1);
    assert!(doc(&s).pane_typing().is_some());
}

/// A sketch used only for a direction says which way and is not what the
/// feature is built from: its dimensions do not show.
#[test]
fn a_sketch_used_only_for_a_direction_shows_no_dimensions() {
    let (mut s, id, names) = part(vec![circle(0.0), triangle()]);
    let mut call = extrude(&names[0]);
    call["inputs"]["direction"] = json!([{"object": names[1], "element": "Geo0"}]);
    open(&mut s, id, PAD, call);
    let t = doc(&s).feature_tool.as_ref().unwrap();
    let held = t.contract.as_ref().unwrap().inputs.of("direction");
    assert_eq!(held.len(), 1, "it has the direction");
    assert_eq!(held[0].at.object, names[1]);
    assert_eq!(shown(&mut s), [names[0].clone()]);
}

/// A region held is the one the point inside it is in, as the build finds it,
/// when a dimension ends or makes one and numbers them anew: two circles 25
/// apart, the first one's inside picked, then 12 apart, their overlap a third
/// region.
#[test]
fn a_region_is_found_again_when_a_dimension_numbers_them_anew() {
    let two = ops(json!([
        {"op": "add_geometry", "geometry": {"type": "circle", "center": [0.0, 0.0], "radius": 10.0}},
        {"op": "add_geometry", "geometry": {"type": "circle", "center": [25.0, 0.0], "radius": 10.0}},
        relation("distance", (0, "mid"), Some((1, "mid")), Some(25.0)),
        relation("coincident", (0, "mid"), Some((-1, "start")), None),
        relation("radius", (0, "none"), None, Some(10.0)),
        relation("radius", (1, "none"), None, Some(10.0)),
    ]));
    let (mut s, id, names) = part(vec![two]);
    let sketch = &names[0];
    let inside = [-8.0, 0.0];
    let mut call = extrude(sketch);
    call["inputs"]["profile"] = json!([{"object": sketch, "element": "Region1", "inside": inside}]);
    open(&mut s, id, PAD, call);
    let held = |s: &AppState| {
        let on = doc(s).feature_tool.as_ref().unwrap().contract.as_ref();
        on.unwrap().inputs.of("profile")[0].at.element.clone()
    };
    let there = |s: &AppState| crate::app_state::region_named(doc(s).regions[sketch].at(inside));
    assert_eq!(doc(&s).regions[sketch].len(), 2);
    let apart = held(&s);
    assert_eq!(apart, there(&s));
    let typed = |s: &mut AppState, text: &str| {
        open_dimension(s, sketch, 0);
        type_in(s, text);
        key(s, "enter");
        assert_eq!(refused(s), None);
    };
    typed(&mut s, "12");
    assert_eq!(doc(&s).regions[sketch].len(), 3);
    assert_ne!(held(&s), apart, "they are numbered anew");
    assert_eq!(held(&s), there(&s));
    typed(&mut s, "25");
    assert_eq!(held(&s), apart);
}

/// Two circles of radius 10, their centres `apart` (relation 0), each as far
/// from the origin as the other: where they overlap, the origin is in it.
fn two_circles(apart: f64) -> Vec<SketchOp> {
    let h = apart / 2.0;
    let end = |geo: i32, pos: &str| json!({"geo": geo, "pos": pos});
    ops(json!([
        {"op": "add_geometry", "geometry": {"type": "circle", "center": [-h, 0.0], "radius": 10.0}},
        {"op": "add_geometry", "geometry": {"type": "circle", "center": [h, 0.0], "radius": 10.0}},
        relation("distance", (0, "mid"), Some((1, "mid")), Some(apart)),
        relation("radius", (0, "none"), None, Some(10.0)),
        relation("radius", (1, "none"), None, Some(10.0)),
        {"op": "add_constraint", "kind": "symmetric", "first": end(0, "mid"),
         "second": end(1, "mid"), "third": end(-1, "start")},
    ]))
}

/// An extrude of regions of `sketch`, each by a point inside it.
fn extrude_regions(sketch: &ObjectName, inside: &[[f64; 2]]) -> Value {
    let mut call = extrude(sketch);
    let rows: Vec<Value> = inside
        .iter()
        .map(|at| json!({"object": sketch, "element": "Region1", "inside": at}))
        .collect();
    call["inputs"]["profile"] = json!(rows);
    call
}

/// The extrude's rows: each by what it is named, and whether it is missing.
fn rows(s: &AppState) -> Vec<(ElementName, bool)> {
    rows_of(s, "profile")
}

fn rows_of(s: &AppState, input: &str) -> Vec<(ElementName, bool)> {
    let on = doc(s).feature_tool.as_ref().unwrap().contract.as_ref();
    let on = on.unwrap();
    let row = |p: &cad_tools::Pick| (p.at.element.clone(), on.lost_of(&p.at).is_some());
    on.inputs.of(input).iter().map(row).collect()
}

/// What a loft would be built through: its profiles' sketches in order.
fn through(s: &AppState) -> Option<Vec<ObjectName>> {
    let call = doc(s).feature_tool.as_ref().unwrap().build()?;
    let picks = call.input("profiles").iter();
    Some(picks.map(|p| p.object.clone()).collect())
}

/// A loft through three sketches, the middle one by its region at the origin,
/// which it does not have until its circles overlap.
fn loft_of_three() -> (AppState, DocId, Vec<ObjectName>, Value) {
    let (s, id, names) = part(vec![circle(-60.0), two_circles(25.0), circle(60.0)]);
    let mut call = loft(&names);
    call["inputs"]["profiles"][1] =
        json!({"object": names[1], "element": "Region1", "inside": [0.0, 0.0]});
    (s, id, names, call)
}

/// The region of `sketch` the point is in now, by name.
fn region(s: &AppState, sketch: &ObjectName, at: [f64; 2]) -> ElementName {
    crate::app_state::region_named(doc(s).regions[sketch].at(at))
}

/// What the tool would build from: the points of its regions.
fn built_from(s: &AppState) -> Vec<[f64; 2]> {
    let call = doc(s).feature_tool.as_ref().unwrap().build();
    let picks = call.map(|c| c.input("profile").to_vec());
    picks.iter().flatten().filter_map(|p| p.inside).collect()
}

/// Whether it asked the engine for a build since it last waited.
fn asked(s: &AppState, sketch: &ObjectName) -> bool {
    doc(s).feature_tool.as_ref().unwrap().uses.contains(sketch)
}

fn type_dimension(s: &mut AppState, sketch: &ObjectName, text: &str) {
    open_dimension(s, sketch, 0);
    type_in(s, text);
    key(s, "enter");
    assert_eq!(refused(s), None);
}

/// A region its sketch lost before the edit opened is held again, and built,
/// once a dimension typed in the panel has it in the sketch again: as its
/// sketch's own edit brings it back. Until then it is
/// missing, the tool waits, and nothing is asked for.
#[test]
fn a_region_lost_before_the_edit_comes_back_with_a_dimension() {
    let (mut s, id, names) = part(vec![two_circles(25.0)]);
    let sketch = &names[0];
    open(&mut s, id, PAD, extrude_regions(sketch, &[[0.0, 0.0]]));
    assert_eq!(doc(&s).regions[sketch].at([0.0, 0.0]), None);
    assert_eq!(shown(&mut s), [sketch.clone()], "its dimensions show");
    let lost = rows(&s);
    assert!(lost.len() == 1 && lost[0].1, "{lost:?}");

    type_dimension(&mut s, sketch, "30");
    assert_eq!(rows(&s), lost, "they do not overlap yet");
    assert!(built_from(&s).is_empty() && !asked(&s, sketch));

    type_dimension(&mut s, sketch, "12");
    let overlap = region(&s, sketch, [0.0, 0.0]);
    assert_ne!(overlap, region(&s, sketch, [99.0, 0.0]), "there is one");
    assert_eq!(rows(&s), [(overlap.clone(), false)]);
    assert_eq!(built_from(&s), [[0.0, 0.0]]);
    assert!(asked(&s, sketch), "built at once");

    // lost again while the panel is open, it stays in the build, which says so,
    // and comes back as any does
    type_dimension(&mut s, sketch, "25");
    assert_eq!(rows(&s), [(region(&s, sketch, [0.0, 0.0]), false)]);
    assert_ne!(rows(&s)[0].0, overlap);
    type_dimension(&mut s, sketch, "12");
    assert_eq!(rows(&s), [(overlap, false)]);

    key(&mut s, "escape");
    assert!(!running(&s));
    assert_eq!(value(drawn(&s, sketch), 0), Some(25.0), "Cancel");
}

/// Beside a region still held, a lost one comes back as one of its own; where
/// the one held is the region its point is in, it stays missing.
#[test]
fn a_lost_region_comes_back_beside_another_but_not_twice() {
    let (beside, within) = ([-12.0, 0.0], [-3.0, 0.0]);
    for (held, comes) in [(beside, true), (within, false)] {
        let (mut s, id, names) = part(vec![two_circles(25.0)]);
        let sketch = &names[0];
        open(
            &mut s,
            id,
            PAD,
            extrude_regions(sketch, &[held, [0.0, 0.0]]),
        );
        assert!(!rows(&s)[0].1 && rows(&s)[1].1, "{:?}", rows(&s));
        type_dimension(&mut s, sketch, "12");
        assert_eq!(rows(&s)[0], (region(&s, sketch, held), false));
        assert_eq!(rows(&s)[1].1, !comes, "{held:?}");
        let points = built_from(&s);
        assert_eq!(points.len(), if comes { 2 } else { 1 }, "{points:?}");
        if comes {
            assert_eq!(rows(&s)[1].0, region(&s, sketch, [0.0, 0.0]));
        }
    }
}

/// OK pressed before the sketch has answered waits for it: the region back, it
/// is built to be kept; none back, the panel says what to click, as OK does
/// without a dimension typed. Another tool chosen then waits with it, and does
/// not drop what was typed.
#[test]
fn ok_waits_for_a_dimension_that_may_bring_a_region_back() {
    for (text, comes) in [("12", true), ("30", false)] {
        for other_tool in [false, true] {
            let (mut s, id, names) = part(vec![two_circles(25.0)]);
            let sketch = &names[0];
            let call = extrude_regions(sketch, &[[0.0, 0.0]]);
            open(&mut s, id, PAD, call);
            shown(&mut s);
            open_dimension(&mut s, sketch, 0);
            type_in(&mut s, text);
            s.commit_typing();
            let t = s.active_mut().unwrap().feature_tool.as_mut().unwrap();
            if other_tool {
                assert_eq!(t.make_way(), crate::feature_edit::MakeWay::Building);
            } else {
                assert!(!t.accept());
            }
            assert!(t.accept_after_build && t.error.is_none(), "it waits");
            s.settle();
            // (the mock builds nothing, so it never closes here)
            let t = doc(&s).feature_tool.as_ref().unwrap();
            assert!(!t.accept_after_build);
            assert_eq!(asked(&s, sketch), comes, "{text}");
            assert_eq!(rows(&s)[0].1, !comes);
            if !comes {
                assert_eq!(
                    t.error.as_ref().map(|e| e.english()).as_deref(),
                    t.waiting_for().map(|m| m.english()),
                    "{text}"
                );
            }
        }
    }
}

/// A loft's region its sketch no longer has is still one of that sketch, so the
/// dimensions that may bring it back show.
#[test]
fn a_lofts_missing_region_shows_its_sketchs_dimensions() {
    let (mut s, id, names) = part(vec![two_circles(25.0), circle(60.0)]);
    let mut call = loft(&names);
    call["inputs"]["profiles"][0] =
        json!({"object": names[0], "element": "Region1", "inside": [0.0, 0.0]});
    open(&mut s, id, PAD, call);
    assert_eq!(shown(&mut s), names);
    let named = |s: &AppState| {
        let t = doc(s).feature_tool.as_ref().unwrap();
        t.contract.as_ref().unwrap().inputs.of("profiles")[0]
            .at
            .element
            .clone()
    };
    type_dimension(&mut s, &names[0], "12");
    assert_eq!(named(&s), region(&s, &names[0], [0.0, 0.0]));
    assert_ne!(named(&s), region(&s, &names[0], [99.0, 0.0]));
}

/// A loft's region its sketch no longer has is missing on its row, where it
/// stands among the profiles, and the loft is never built through the others
/// alone: it waits, saying what to do, until a dimension brings the region back
/// in its place.
#[test]
fn a_lofts_missing_region_is_marked_and_its_loft_waits_for_it() {
    let (mut s, id, names, call) = loft_of_three();
    open(&mut s, id, PAD, call);
    assert_eq!(shown(&mut s).len(), 3, "its sketch's dimensions show");
    let missing = rows_of(&s, "profiles");
    let marked: Vec<bool> = missing.iter().map(|(_, lost)| *lost).collect();
    assert_eq!(marked, [false, true, false]);
    let waits = |s: &AppState| {
        doc(s)
            .feature_tool
            .as_ref()
            .unwrap()
            .waiting_for()
            .map(|m| m.english())
    };
    assert!(waits(&s).is_some_and(|w| w.contains("This region no longer exists")));
    assert_eq!(through(&s), None);

    type_dimension(&mut s, &names[1], "30");
    assert_eq!(rows_of(&s, "profiles"), missing, "they do not overlap yet");
    assert!(!asked(&s, &names[1]));
    key(&mut s, "enter");
    assert!(running(&s), "OK is refused");

    type_dimension(&mut s, &names[1], "12");
    let back = region(&s, &names[1], [0.0, 0.0]);
    assert_eq!(rows_of(&s, "profiles")[1], (back, false));
    assert_eq!((waits(&s), through(&s)), (None, Some(names.clone())));
    assert!(asked(&s, &names[1]), "built at once");
}

/// A loft goes on without a missing region once its row is taken out, or with
/// another region clicked, which goes where the missing one is.
#[test]
fn a_lofts_missing_region_is_taken_out_or_another_takes_its_place() {
    let (mut s, id, names, call) = loft_of_three();
    open(&mut s, id, PAD, call.clone());
    let row = json!({"input": "profiles", "index": 1, "count": 1});
    run(&mut s, "feature.remove_pick", row).unwrap();
    assert_eq!(through(&s), Some(vec![names[0].clone(), names[2].clone()]));

    key(&mut s, "escape");
    open(&mut s, id, PAD, call);
    let other = pfeature::ElementRef {
        object: names[1].clone(),
        element: region(&s, &names[1], [-12.5, 0.0]),
    };
    let pick = crate::tool_bind::pick_of(doc(&s), &other).unwrap();
    let t = s.active_mut().unwrap().feature_tool.as_mut().unwrap();
    let o = crate::tool_bind::options_of(t);
    let on = t.contract.as_mut().unwrap();
    on.toggle(&o, "profiles", pick);
    let rows = rows_of(&s, "profiles");
    assert_eq!(rows[1], (other.element, false));
    assert!(rows.len() == 4 && rows[2].1, "{rows:?}");
    assert_eq!(through(&s), Some(names), "in the middle's place");
}

/// A loft through a sketch, a face the part before it no longer has and
/// another sketch.
fn loft_by_a_face(names: &[ObjectName]) -> Value {
    let mut call = loft(names);
    let face = json!({"object": "Part", "element": "LostFace1f"});
    let rows = call["inputs"]["profiles"].as_array_mut().unwrap();
    rows.insert(1, face);
    call
}

/// A loft's missing face is not dropped by the next build as another tool's is:
/// whatever else changes, the loft waits, saying what to do, and is built
/// through the others only once its row is taken out.
#[test]
fn a_loft_waits_for_a_missing_face() {
    let (mut s, id, names) = part(vec![circle(-60.0), circle(60.0)]);
    open_without(&mut s, id, PAD, loft_by_a_face(&names), &["LostFace1f"]);
    let missing = rows_of(&s, "profiles");
    let marked: Vec<bool> = missing.iter().map(|(_, lost)| *lost).collect();
    assert_eq!(marked, [false, true, false]);
    let tool = |s: &AppState| {
        doc(s)
            .feature_tool
            .as_ref()
            .unwrap()
            .waiting_for()
            .map(|m| m.english())
    };
    assert!(tool(&s).is_some_and(|w| w.contains("replace the missing one")));
    run(&mut s, "feature.option", json!({"ruled": true})).unwrap();
    type_dimension(&mut s, &names[0], "16");
    assert_eq!(rows_of(&s, "profiles"), missing);
    assert!(through(&s).is_none() && !asked(&s, &names[0]));
    key(&mut s, "enter");
    assert!(running(&s), "OK is refused");

    let row = json!({"input": "profiles", "index": 1, "count": 1});
    run(&mut s, "feature.remove_pick", row).unwrap();
    assert_eq!((tool(&s), through(&s)), (None, Some(names.clone())));
    assert!(asked(&s, &names[0]), "built at once");
}

/// Another profile clicked takes a missing face's place, its row with it.
#[test]
fn another_profile_takes_a_missing_faces_place() {
    let (mut s, id, names) = part(vec![circle(-60.0), circle(60.0), circle(0.0)]);
    let call = loft_by_a_face(&names[..2]);
    open_without(&mut s, id, PAD, call, &["LostFace1f"]);
    let t = s.active_mut().unwrap().feature_tool.as_mut().unwrap();
    let o = crate::tool_bind::options_of(t);
    let pick = cad_tools::Pick::whole(cad_tools::Element::Sketch, names[2].clone());
    let on = t.contract.as_mut().unwrap();
    on.toggle(&o, "profiles", pick);
    assert_eq!(rows_of(&s, "profiles").len(), 3);
    let order = [&names[0], &names[2], &names[1]].map(Clone::clone);
    assert_eq!(through(&s), Some(order.to_vec()));
}

/// Two regions of one sketch, both missing, are two rows, and each comes back.
#[test]
fn two_missing_regions_of_a_sketch_are_two_rows() {
    let (mut s, id, names, mut call) = loft_of_three();
    let at = [[0.0, 0.0], [0.0, 3.0]];
    // (the two halves of the overlap, as if a line had cut it)
    let gone = |p: [f64; 2]| json!({"object": names[1], "element": "Region1", "inside": p});
    call["inputs"]["profiles"] =
        json!([{"object": names[0]}, gone(at[0]), gone(at[1]), {"object": names[2]}]);
    open(&mut s, id, PAD, call);
    let rows = rows_of(&s, "profiles");
    let marked: Vec<bool> = rows.iter().map(|(_, lost)| *lost).collect();
    assert_eq!(marked, [false, true, true, false]);
    assert_ne!(rows[1].0, rows[2].0);
    // one region now: the first is it, and the second is no region of its own
    type_dimension(&mut s, &names[1], "12");
    let rows = rows_of(&s, "profiles");
    assert_eq!(rows[1], (region(&s, &names[1], at[0]), false));
    assert!(rows[2].1);
}

/// What the engine says of a region is said of the row that holds it, however
/// the call numbered its regions (by their place among those picked).
#[test]
fn what_the_engine_says_of_a_region_is_said_of_its_row() {
    use cad_tools::Verdict;
    let (mut s, id, names) = part(vec![two_circles(12.0)]);
    // in the order their sketch does not number them in
    let mut at = [[-12.0, 0.0], [0.0, 0.0]];
    if region(&s, &names[0], at[0]).as_str() == "Region1" {
        at.reverse();
    }
    let mut call = extrude_regions(&names[0], &at);
    call["inputs"]["profile"][1]["element"] = json!("Region2");
    open(&mut s, id, PAD, call.clone());
    let call: pfeature::ToolCall = serde_json::from_value(call).unwrap();
    let numbered = crate::tool_bind::regions_numbered(doc(&s), &call);
    let why = Verdict::Refused {
        reason: cad_words::Text::verbatim("It is refused"),
    };
    let said = pfeature::Verdicts::from([("profile".to_owned(), vec![Verdict::Ok, why.clone()])]);
    let t = s.active_mut().unwrap().feature_tool.as_mut().unwrap();
    t.take_verdicts(Some(&numbered), &said);
    let of = |s: &AppState, at: [f64; 2]| {
        let t = doc(s).feature_tool.as_ref().unwrap();
        t.input_states().of(&pfeature::ElementRef {
            object: names[0].clone(),
            element: region(s, &names[0], at),
        })
    };
    assert_eq!((of(&s, at[0]), of(&s, at[1])), (Verdict::Ok, why));
    // numbered anew, nothing said of the sketch before is said of another row
    type_dimension(&mut s, &names[0], "14");
    assert_eq!(of(&s, at[0]), Verdict::Ok);
    assert_eq!(of(&s, at[1]), Verdict::Ok);
}

/// Of several sketches each one's dimensions are faint until the pointer is on
/// that sketch: its row in the pane, its row in the tree, or where it is
/// drawn; the one typed in is in full whatever the pointer is on. One sketch
/// alone is always in full.
#[test]
fn several_sketches_are_faint_until_pointed_at() {
    let (mut s, id, names) = part(vec![circle(0.0), circle(60.0)]);
    open(&mut s, id, PAD, loft(&names));
    assert_eq!(shown(&mut s), names);
    let full = |s: &AppState| -> Vec<bool> {
        let d = doc(s);
        d.pane_sketches.iter().map(|p| d.pane_full(p)).collect()
    };
    assert_eq!(full(&s), [false, false]);
    // its row in the pane
    let at = |k: usize, s: &AppState| {
        let t = doc(s).feature_tool.as_ref().unwrap();
        t.contract.as_ref().unwrap().inputs.of("profiles")[k]
            .at
            .clone()
    };
    let second = at(1, &s);
    assert!(s.point_at_row(true, "profiles", &second));
    assert_eq!(full(&s), [false, true]);
    assert!(s.point_at_row(false, "profiles", &second));
    // its row in the tree
    s.set_hover(Some(names[0].clone()));
    assert_eq!(full(&s), [true, false]);
    s.set_hover(None);
    // where it is drawn: on its curve, and inside it
    let d = s.active_mut().unwrap();
    d.camera
        .fit(DVec3::new(-20.0, -20.0, 0.0), DVec3::new(80.0, 20.0, 0.0));
    for (world, want) in [
        ([60.0, 10.0, 0.0], [false, true]),
        ([0.0, 0.0, 0.0], [true, false]),
        ([30.0, 18.0, 0.0], [false, false]),
    ] {
        let at = doc(&s).camera.project(DVec3::from(world), W, H).unwrap();
        s.pane_point_at(Some((at.0, at.1, W, H)));
        assert_eq!(full(&s), want, "{world:?}");
    }
    s.pane_point_at(None);
    // typed in, whatever the pointer is on
    open_dimension(&mut s, &names[0], 0);
    assert_eq!(full(&s), [true, false]);
    key(&mut s, "escape");
    // one alone
    key(&mut s, "escape");
    open(&mut s, id, PAD, extrude(&names[0]));
    shown(&mut s);
    assert_eq!(full(&s), [true]);
}

/// Go to Sketch is offered only while no sketch of the edit is in the
/// view, says which way it is, and moves the view to it.
#[test]
fn go_to_sketch_is_offered_out_of_view_and_goes_there() {
    let (mut s, id, names) = part(vec![circle(0.0)]);
    open(&mut s, id, PAD, extrude(&names[0]));
    shown(&mut s);
    let look = |s: &mut AppState, x: f64| {
        let d = s.active_mut().unwrap();
        let at = DVec3::new(x, 0.0, 0.0);
        d.camera
            .fit(at - DVec3::splat(20.0), at + DVec3::splat(20.0));
    };
    look(&mut s, 0.0);
    assert_eq!(doc(&s).pane_out_of_view(W, H), None);
    look(&mut s, 500.0);
    let (name, (right, _)) = doc(&s).pane_out_of_view(W, H).expect("it is out of view");
    assert_eq!(name, &names[0]);
    let far = doc(&s).camera.project(DVec3::ZERO, W, H).unwrap();
    assert_eq!(right < 0.0, far.0 < W / 2.0, "which way it is");
    run(&mut s, "view.go_to_sketch", json!({ "sketch": names[0] })).unwrap();
    assert_eq!(doc(&s).pane_out_of_view(W, H), None, "there");
    // behind a perspective camera, where it has no pixel, all the same
    look(&mut s, 0.0);
    let d = s.active_mut().unwrap();
    d.camera.projection = cad_render::camera::Projection::Perspective { fov_deg: 45.0 };
    let (right, up, _) = d.camera.basis();
    let ahead = (d.camera.target - d.camera.eye()) * 2.0;
    d.camera.target += ahead + right * 30.0 + up * 10.0;
    assert_eq!(d.camera.project(DVec3::ZERO, W, H), None, "behind it");
    let (name, (right, down)) = doc(&s).pane_out_of_view(W, H).expect("out of view");
    assert_eq!(name, &names[0]);
    assert!(right < 0.0 && down > 0.0, "{right} {down}");
    run(&mut s, "view.go_to_sketch", json!({ "sketch": names[0] })).unwrap();
    s.settle();
    assert_eq!(doc(&s).pane_out_of_view(W, H), None, "there");
    // a tool ended offers nothing
    look(&mut s, 500.0);
    key(&mut s, "escape");
    assert_eq!(doc(&s).pane_out_of_view(W, H), None);
}

/// An edit opened from a copy shows the final part, where the copy is, with
/// Show final result remembered off; turned off in it, what is remembered
/// stays as it was, and the next edit is by that.
#[test]
fn an_edit_opened_from_a_copy_shows_the_final_part_for_itself() {
    let (mut s, id, names) = part(vec![circle(0.0)]);
    let last = |s: &AppState| doc(s).feature_tool.as_ref().unwrap().final_result;
    s.show_final = false;
    let copied = |s: &mut AppState| {
        let face = (ObjectName::from("Part"), ElementName("Face1".into()));
        let by = vec![ObjectName::from("LinearPattern")];
        s.active_mut().unwrap().opening_copy =
            Some((PAD.into(), crate::feature_edit::Copied { by, face }));
        open(s, id, PAD, extrude(&names[0]));
    };
    open(&mut s, id, PAD, extrude(&names[0]));
    assert!(!last(&s), "from its own face or row: as remembered");
    key(&mut s, "escape");
    copied(&mut s);
    assert!(last(&s), "from a copy");
    run(&mut s, "feature.show_final", Value::Null).unwrap();
    assert!(!last(&s), "off");
    key(&mut s, "escape");
    copied(&mut s);
    assert!(last(&s), "the next is as it opened");
    run(&mut s, "feature.show_final", json!({ "on": false })).unwrap();
    assert!(!s.show_final);
    key(&mut s, "escape");
    open(&mut s, id, PAD, extrude(&names[0]));
    assert!(!last(&s), "what is remembered is as it was");
    assert!(doc(&s).feature_tool.as_ref().unwrap().copied.is_none());
}

/// The sample part with a pattern of Pad and a Mirror of the pattern in its
/// tree, and two faces shown: Face1 a copy of Pad's, the Mirror's copy of the
/// pattern's; Face2 Pad's own.
fn with_copies(s: &mut AppState) -> ObjectName {
    use cad_core::document::{Feature, FeatureKind, ObjectStatus, ObjectSummary};
    use cad_protocol::methods::shape::{FaceRange, Opens};
    let face = |n: u32, made_by: &str, opens: Option<Opens>| FaceRange {
        element: ElementName(format!("Face{n}")),
        start: 0,
        count: 0,
        made_by: Some(made_by.into()),
        opens,
        body: Some(PAD.into()),
        kind: None,
    };
    let copied = Opens {
        feature: PAD.into(),
        copied_by: vec!["Mirror".into(), "LinearPattern".into()],
    };
    let mut mesh = cad_protocol::attachments::TessellatedShape::default();
    mesh.result.faces = vec![face(1, "Mirror", Some(copied)), face(2, PAD, None)];
    s.kernel_solids = true;
    let d = s.active_mut().unwrap();
    let part = d.state.part.as_mut().unwrap();
    for (name, label) in [("LinearPattern", "LPattern1"), ("Mirror", "Mirror1")] {
        d.state.objects.insert(
            name.into(),
            ObjectSummary {
                name: name.into(),
                label: label.into(),
                kind: FeatureKind::Other(label.into()),
                visible: true,
                status: ObjectStatus::Ok,
                feature: Some(name.into()),
                shape: true,
            },
        );
        part.features.push(Feature {
            uses: vec![],
            name: name.into(),
            label: label.into(),
            kind: FeatureKind::Other(label.into()),
            status: ObjectStatus::Ok,
            suppressed: false,
            visible: true,
            children: vec![],
            bodies: vec![],
        });
    }
    part.tip = Some("Mirror".into());
    let part = part.name.clone();
    d.show_shape(&part, &mesh);
    part
}

/// A copied face opens the feature that was copied, and its own menu offers
/// that one and then each that copied it, the last first (A1, A3); a face
/// nobody copied opens its maker alone.
#[test]
fn a_copied_face_opens_what_was_copied_and_its_menu_each_that_copied_it() {
    use crate::app_state::ModelPick;
    use crate::menus::{MenuEntry, view_pick};
    let (mut s, ..) = part(vec![]);
    let part = with_copies(&mut s);
    let named = |n: u32| ElementName(format!("Face{n}"));
    let edits = |s: &AppState, n: u32| -> Vec<(String, Value)> {
        view_pick(doc(s), &ModelPick::Element(part.clone(), named(n)))
            .into_iter()
            .filter_map(|e| match e {
                MenuEntry::Item(i) => i
                    .command
                    .filter(|c| c.0 == "feature.edit")
                    .map(|c| (i.label, c.1)),
                MenuEntry::Separator => None,
            })
            .collect()
    };
    let d = doc(&s);
    let (of, by) = d.face_opens(&part, &named(1)).unwrap();
    assert_eq!((of.as_str(), by.len()), (PAD, 2));
    let double_click = d.face_edit(&part, &named(1), None).unwrap();
    let copy = json!({"object": part, "element": "Face1"});
    assert_eq!(
        double_click,
        json!({"feature": PAD, "copied_by": ["Mirror", "LinearPattern"], "copy": copy})
    );
    assert_eq!(
        edits(&s, 1),
        [
            ("Edit Boss-Extrude1".to_owned(), double_click),
            ("Edit Mirror1".to_owned(), json!({"feature": "Mirror"})),
            (
                "Edit LPattern1".to_owned(),
                json!({"feature": "LinearPattern", "copied_by": ["Mirror"], "copy": copy})
            ),
        ]
    );
    assert_eq!(
        edits(&s, 2),
        [("Edit Boss-Extrude1".to_owned(), json!({ "feature": PAD }))]
    );
    // what the patterns pick and the tree lights by is still the maker
    assert_eq!(d.feature_made(&part, &named(1)).unwrap().as_str(), "Mirror");
}

/// The edit a copy opens knows what copied it, for the line above its title;
/// each of them is one click away, which finishes the edit as OK does and
/// keeps what copied the face after it.
#[test]
fn an_edit_opened_from_a_copy_says_what_copied_it() {
    let (mut s, id, names) = part(vec![circle(0.0)]);
    let part = with_copies(&mut s);
    let face = (part.clone(), ElementName("Face1".into()));
    let args = doc(&s).face_edit(&face.0, &face.1, None).unwrap();
    // a double-click's first press selects the face; the engine's answer is
    // put in (the mock has no solids to open)
    run(
        &mut s,
        "selection.set",
        json!({"object": part, "element": "Face1"}),
    )
    .unwrap();
    s.run("feature.edit", args);
    let opening = s.active_mut().unwrap().opening_copy.clone();
    assert_eq!(opening.as_ref().map(|(f, _)| f.as_str()), Some(PAD));
    s.settle();
    s.active_mut().unwrap().opening_copy = opening;
    open(&mut s, id, PAD, extrude(&names[0]));
    let copied = |s: &AppState| {
        let t = doc(s).feature_tool.as_ref().unwrap();
        t.copied.clone().expect("opened from a copy")
    };
    assert_eq!(
        copied(&s).by,
        ["Mirror".into(), ObjectName::from("LinearPattern")]
    );
    assert_eq!(copied(&s).face, face);

    // the pattern, the second of them: the Mirror copied its copy
    let copy = json!({"object": part, "element": "Face1"});
    let link = json!({"feature": "LinearPattern", "copied_by": ["Mirror"], "copy": copy});
    // (as the link runs it: the edit under way finishes first)
    s.run("feature.edit_copier", link);
    let (of, next) = s
        .active_mut()
        .unwrap()
        .opening_copy
        .clone()
        .expect("it opens next");
    assert!(!running(&s), "this edit is finished");
    assert_eq!(
        (of.as_str(), next.by),
        ("LinearPattern", vec!["Mirror".into()])
    );
    // one that cannot open leaves nothing behind for the next edit
    s.settle();
    open(&mut s, id, PAD, extrude(&names[0]));
    assert!(doc(&s).feature_tool.as_ref().unwrap().copied.is_none());
}
