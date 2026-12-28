//! The selection filter in a part's model, Features mode as Freeform, in a running tool's boxes and in a sketch, and the selection changed to another kind (Alt and
//! the filter's number); an assembly's are `assembly_state`'s tests. GPUI-free, on the pick rules' fixture
//! (`pick_rules_tests::fixture`: a 10 mm box `Pad` of six faces, twelve edges
//! and eight vertices, a flat surface `Skin` beside it, two shown sketches of a
//! square each), through the mock kernel. The mock changes no element to
//! another kind (`shape.related`), so what is checked here is the app's part:
//! what stays, what goes, a body whole, a late answer. What the engine's change
//! takes is `cad-engine`'s `tests/related.rs`
//! (`a_change_of_kind_takes_every_element_s`).

use crate::app_state::{AppState, Mode};
use crate::pick_rules_tests::fixture;
use cad_core::document::PartMode;
use cad_core::ids::{ElementName, ObjectName};
use cad_core::selection::SelectionItem;
use cad_tools::{Filter, FilterKind};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn part(s: &AppState) -> String {
    s.active()
        .unwrap()
        .state
        .part
        .as_ref()
        .unwrap()
        .name
        .to_string()
}

fn item(object: &str, element: Option<&str>) -> SelectionItem {
    SelectionItem {
        object: ObjectName::from(object),
        element: element.map(|e| ElementName(e.into())),
    }
}

fn selected(s: &AppState) -> BTreeSet<String> {
    s.active()
        .unwrap()
        .selection
        .items
        .iter()
        .map(|i| match &i.element {
            Some(e) => format!("{}.{}", i.object, e),
            None => i.object.to_string(),
        })
        .collect()
}

fn names(object: &str, elements: &[&str]) -> BTreeSet<String> {
    elements.iter().map(|e| format!("{object}.{e}")).collect()
}

fn run(s: &mut AppState, id: &str, args: Value) -> Result<(), cad_words::Text> {
    use cad_commands::CommandHandler;
    let id = s.commands.get(id).unwrap().id;
    s.execute(id, args)
}

/// A click in the view, as the viewport sends it, its answer waited for.
fn click(s: &mut AppState, object: &str, element: &str, gesture: &str) {
    run(
        s,
        "selection.set",
        json!({
            "object": object,
            "element": element,
            "gesture": gesture,
            "clicks": 1,
            "view": true,
        }),
    )
    .unwrap();
    s.settle();
}

/// The filter, its pane and its keys, each asked whether it applies: the
/// filter in effect is the one set (Edges alone here, so it differs from
/// every kind), the pane shows, and 2 is Edges Only.
fn applies(s: &AppState) -> [bool; 3] {
    let d = s.active().unwrap();
    [
        d.filter_in_effect() == d.select_filter,
        crate::part_panels::free_select_pane_shows(s),
        s.key_command("2").as_deref() == Some("selection.edges_only"),
    ]
}

/// The filter, its pane and its keys go by one rule
/// (`OpenDocument::select_filter_applies`): everywhere a click selects, all
/// three (a part's model, Features mode and Freeform, a tool running or not,
/// a sketch, an assembly); while a sketch's plane is chosen, none.
#[test]
fn the_filter_its_pane_and_its_keys_go_by_one_rule() {
    let mut s = fixture();
    s.active_mut().unwrap().select_filter = Filter::only(FilterKind::Edges);
    assert_eq!(applies(&s), [true; 3], "Features mode");
    // a tool running: its boxes go by their contract (below), the pane and
    // the keys stay
    run(&mut s, "selection.clear", Value::Null).unwrap();
    run(&mut s, "feature.fillet", Value::Null).unwrap();
    assert!(s.active().unwrap().feature_tool.is_some());
    assert_eq!(applies(&s)[..2], [true; 2], "a tool running");
    run(&mut s, "feature.cancel", Value::Null).unwrap();
    // choosing a sketch's plane
    run(&mut s, "sketch.new", Value::Null).unwrap();
    assert!(matches!(s.active().unwrap().mode, Mode::Picking { .. }));
    assert_eq!(applies(&s), [false; 3], "choosing a plane");
    run(&mut s, "selection.clear", Value::Null).unwrap();
    s.active_mut().unwrap().mode = Mode::Model;
    // Freeform
    s.active_mut().unwrap().state.part.as_mut().unwrap().mode = PartMode::Free;
    assert_eq!(applies(&s), [true; 3], "Freeform");
    // an assembly
    let mut a = crate::files::tests::state();
    run(&mut a, "file.new_assembly", Value::Null).unwrap();
    a.settle();
    assert!(a.active().unwrap().state.assembly.is_some());
    a.active_mut().unwrap().select_filter = Filter::only(FilterKind::Edges);
    assert_eq!(applies(&a), [true; 3], "an assembly");
}

/// A sketch open: what the editor picks by
/// (`crate::sketch_edit::Editor::filter`).
fn sketch_filter(s: &AppState) -> Filter {
    s.active().unwrap().editor.as_ref().unwrap().filter
}

/// In a sketch the filter has every kind it has in the model:
/// its own points and curves, which the editor picks by it,
/// and the model's faces, bodies and groups, under which alone it takes none
/// of its own. It opens on its points and curves, whatever kinds were on in the
/// model, and those changed there leave the model's others as they were set;
/// every kind the sketch has picks as a sketch always did. While a relation is
/// armed, what a relation relates.
#[test]
fn a_sketch_has_every_kind_and_opens_on_its_own() {
    let mut s = crate::files::tests::state();
    let top = s
        .active()
        .unwrap()
        .plane_object(cad_core::document::OriginPlane::Top)
        .unwrap()
        .to_string();
    run(&mut s, "selection.set", json!({ "object": top })).unwrap();
    run(&mut s, "sketch.new", Value::Null).unwrap();
    s.settle();
    assert!(matches!(s.active().unwrap().mode, Mode::Sketch(_)));
    assert_eq!(sketch_filter(&s), Filter::ALL);
    let on = |s: &AppState| s.active().unwrap().filter_in_effect();
    let here = |s: &AppState| s.active().unwrap().filter_place().unwrap();
    let own = Filter {
        points: true,
        edges: true,
        ..Filter::NONE
    };
    assert_eq!(on(&s), own);
    assert_eq!(here(&s), Filter::EVERY, "none of its switches greyed");
    // a kind of its own turned off and on: the model's stay on for the model
    run(&mut s, "selection.toggle_points", Value::Null).unwrap();
    assert_eq!(on(&s), Filter::only(FilterKind::Edges));
    run(&mut s, "selection.toggle_points", Value::Null).unwrap();
    assert_eq!(s.active().unwrap().select_filter, Filter::ALL);
    assert_eq!(on(&s), own);
    assert!(crate::part_panels::free_select_pane_shows(&s));
    assert_eq!(s.key_command("2").as_deref(), Some("selection.edges_only"));
    run(&mut s, "selection.edges_only", Value::Null).unwrap();
    assert_eq!(sketch_filter(&s), Filter::only(FilterKind::Edges));
    // Points beside it: every kind a sketch has, so it picks as it always did
    run(&mut s, "selection.toggle_points", Value::Null).unwrap();
    assert_eq!(sketch_filter(&s), Filter::ALL);
    run(&mut s, "selection.points_only", Value::Null).unwrap();
    assert_eq!(sketch_filter(&s), Filter::only(FilterKind::Points));
    // the model's alone: the editor takes nothing of the sketch
    for (alone, kinds) in [
        ("selection.faces_only", Filter::only(FilterKind::Faces)),
        ("selection.bodies_only", Filter::only(FilterKind::Bodies)),
        ("selection.groups_only", Filter::GROUPS),
    ] {
        run(&mut s, alone, Value::Null).unwrap();
        assert_eq!(on(&s), kinds, "{alone}");
        assert_eq!(sketch_filter(&s), Filter::only(FilterKind::Bodies));
    }
    // every kind: the four of them, the sketch's picked as always
    run(&mut s, "selection.every_kind", Value::Null).unwrap();
    assert_eq!(on(&s), Filter::ALL);
    assert_eq!(sketch_filter(&s), Filter::ALL);
    // a relation armed: a face is none of what it relates, and refused
    run(&mut s, "constraint.dimension", Value::Null).unwrap();
    assert_eq!((on(&s), here(&s)), (own, own));
    assert!(run(&mut s, "selection.faces_only", Value::Null).is_err());
}

/// Which picks Fillet's box holds.
fn fillet_holds(s: &AppState) -> BTreeSet<String> {
    let t = s.active().unwrap().feature_tool.as_ref().unwrap();
    t.contract
        .as_ref()
        .unwrap()
        .inputs
        .of("edges")
        .iter()
        .map(|p| format!("{}.{}", p.at.object, p.at.element))
        .collect()
}

/// A tool's boxes are narrowed by the filter, never widened, and never left
/// taking nothing: with Faces alone Fillet's box takes a
/// face for its edges and no edge; with Edges alone the edge; with Points
/// alone, which it takes none of, every kind it takes, as with no filter.
#[test]
fn a_tools_boxes_are_narrowed_by_the_filter() {
    let mut s = fixture();
    let p = part(&s);
    assert!(s.press("3"), "3 is Faces only in Features mode");
    run(&mut s, "selection.clear", Value::Null).unwrap();
    run(&mut s, "feature.fillet", Value::Null).unwrap();
    let takes = s.active().unwrap().view_takes();
    assert!(!takes.looks_for(cad_tools::Kind::Edge), "no edge");
    assert!(takes.looks_for(cad_tools::Kind::Face));
    run(&mut s, "selection.edges_only", Value::Null).unwrap();
    click(&mut s, &p, "Edge2", "one");
    assert_eq!(fillet_holds(&s), names(&p, &["Edge2"]));
    // Points, which Fillet takes none of: its key refused here, and set
    // before the tool started, every kind it takes
    assert!(run(&mut s, "selection.points_only", Value::Null).is_err());
    s.active_mut().unwrap().select_filter = Filter::only(FilterKind::Points);
    assert_eq!(
        s.active().unwrap().filter_in_effect(),
        Filter {
            edges: true,
            faces: true,
            ..Filter::NONE
        },
        "Fillet takes no points: every kind it takes"
    );
    click(&mut s, &p, "Edge3", "one");
    assert_eq!(fillet_holds(&s), names(&p, &["Edge2", "Edge3"]));
}

/// A number typed while a tool's value takes typing goes into it first: the
/// filter stays as it was.
#[test]
fn a_number_types_into_a_tools_value_first() {
    let mut s = fixture();
    run(&mut s, "selection.set", json!({ "object": "Sketch1" })).unwrap();
    assert!(s.press("e"), "Extrude");
    assert!(s.press("2"));
    let d = s.active().unwrap();
    let typed = d
        .feature_tool
        .as_ref()
        .and_then(|t| t.entry.as_ref())
        .map(|e| e.edit.text.clone());
    assert_eq!(typed.as_deref(), Some("2"));
    assert_eq!(d.select_filter, Filter::ALL);
}

/// Every kind's gesture under the filter in Features mode: ⌘ on an edge with
/// Edges alone takes the body's edges, with every kind its faces, the filter
/// changed between starting the gesture anew (not the same one again, which
/// would widen past its last level); the hover lights what the click takes.
#[test]
fn a_gesture_takes_what_the_filter_lets_through() {
    use cad_tools::gesture::Keys;
    let mut s = fixture();
    let p = part(&s);
    assert!(s.press("2"));
    let d = s.active_mut().unwrap();
    d.hover_element = Some((p.as_str().into(), ElementName("Edge2".into())));
    s.gesture_hover(Keys::PRIMARY, None);
    let lit: BTreeSet<String> = s
        .active()
        .unwrap()
        .hover_set
        .iter()
        .map(|i| format!("{}.{}", i.object, i.element.as_ref().unwrap()))
        .collect();
    click(&mut s, &p, "Edge2", "whole");
    let edges: BTreeSet<String> = (1..=12).map(|i| format!("{p}.Edge{i}")).collect();
    assert_eq!(selected(&s), edges, "the body's edges");
    assert_eq!(lit, edges, "lit as the click takes");
    assert!(s.press("5"));
    click(&mut s, &p, "Edge2", "whole");
    let faces: BTreeSet<String> = (1..=6).map(|i| format!("{p}.Face{i}")).collect();
    assert_eq!(selected(&s), faces, "the body whole, its faces");
}

/// Change Selection to Bodies: each body an element selected is on, whole,
/// as its Outliner row selects it, the app's own answer at once.
#[test]
fn the_selection_changes_to_its_bodies() {
    let mut s = fixture();
    let p = part(&s);
    click(&mut s, &p, "Edge2", "one");
    run(&mut s, "selection.to_bodies", Value::Null).unwrap();
    let d = s.active().unwrap();
    let pad: BTreeSet<String> = d
        .faces_of_body(&ObjectName::from("Pad#1"))
        .map(|(o, e)| format!("{o}.{e}"))
        .collect();
    assert_eq!(pad.len(), 6);
    assert_eq!(selected(&s), pad);
    assert_eq!(
        s.key_command("alt-4").as_deref(),
        Some("selection.to_bodies")
    );
}

/// Change Selection to Edges, Points or Faces: what is no body's element
/// stays where the filter takes it as that kind (a sketch's curve as an edge,
/// its point as a point, a plane as a face) and goes otherwise, a feature's
/// row, of no kind, staying; a body's element is changed by the engine, the
/// mock leaving it as it was. Nothing selected is refused with why.
#[test]
fn what_is_no_bodys_element_stays_if_it_is_of_the_kind() {
    let mut s = fixture();
    let p = part(&s);
    let plane = s
        .active()
        .unwrap()
        .plane_object(cad_core::document::OriginPlane::Top)
        .unwrap()
        .to_string();
    let start = vec![
        item(&p, Some("Face1")),
        item("Sketch1", Some("Geo0")),
        item("Sketch1", Some("Start1")),
        item(&plane, None),
        item("Pad", None),
    ];
    for (command, kept) in [
        ("selection.to_edges", vec!["Sketch1.Geo0"]),
        ("selection.to_points", vec!["Sketch1.Start1"]),
        ("selection.to_faces", vec![plane.as_str()]),
    ] {
        s.active_mut().unwrap().selection.items = start.clone();
        run(&mut s, command, Value::Null).unwrap();
        s.settle();
        let mut want: BTreeSet<String> = kept.into_iter().map(str::to_owned).collect();
        // the mock says nothing: the face stays as it was
        want.insert(format!("{p}.Face1"));
        // a feature's row is of no kind: it stays whatever the kind
        want.insert("Pad".to_owned());
        assert_eq!(selected(&s), want, "{command}");
    }
    s.active_mut().unwrap().selection.items.clear();
    assert!(run(&mut s, "selection.to_edges", Value::Null).is_err());
}

/// The engine's answer replaces the selection it was asked for, each element
/// once, and only while the selection is still that one.
#[test]
fn a_late_answer_changes_nothing() {
    let mut s = fixture();
    let p = part(&s);
    let doc = s.active().unwrap().id;
    let at = vec![item(&p, Some("Face1"))];
    s.active_mut().unwrap().selection.items = at.clone();
    let edges = vec![
        item(&p, Some("Edge1")),
        item(&p, Some("Edge2")),
        item(&p, Some("Edge1")),
    ];
    s.selection_as(doc, at.clone(), edges.clone());
    assert_eq!(
        s.active().unwrap().selection.items,
        edges[..2].to_vec(),
        "each once"
    );
    s.selection_as(doc, at, vec![item(&p, Some("Edge9"))]);
    assert_eq!(
        selected(&s),
        names(&p, &["Edge1", "Edge2"]),
        "since changed"
    );
}
