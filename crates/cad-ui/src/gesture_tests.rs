//! The selection grammar in a part's model, through
//! `selection.set` as the view sends it: a gesture, Shift's adding, the click
//! count. GPUI-free, on the pick rules' fixture (`pick_rules_tests::fixture`:
//! a 10 mm box `Pad` of six faces, twelve edges and eight vertices, a flat
//! surface `Skin` beside it, two shown sketches of a square each), through the
//! mock kernel. The mock works out none of the engine's levels (runs, loops,
//! smooth faces, alike): a gesture asks it all the same, off the UI thread,
//! and its answer passes those levels over, so what is checked here is the
//! app's part, the levels it knows itself, Shift, the double-click and a late
//! answer. What the engine's levels take is `cad-engine`'s
//! `tests/related.rs`.

use crate::app_state::AppState;
use crate::pick_rules_tests::fixture;
use cad_core::ids::{ElementName, ObjectName};
use cad_core::selection::SelectionItem;
use cad_tools::gesture::{Gesture, Press};
use serde_json::json;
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

/// A click in the view, as the viewport sends it, its answer waited for.
fn click(s: &mut AppState, object: &str, element: &str, gesture: &str, shift: bool, clicks: u64) {
    use cad_commands::CommandHandler;
    let id = s.commands.get("selection.set").unwrap().id;
    let args = json!({
        "object": object,
        "element": element,
        "extend": shift,
        "gesture": gesture,
        "clicks": clicks,
        "view": true,
    });
    s.execute(id, args).unwrap();
    s.settle();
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

fn faces(object: &str, range: std::ops::RangeInclusive<u32>) -> BTreeSet<String> {
    range.map(|i| format!("{object}.Face{i}")).collect()
}

#[test]
fn a_click_takes_one_and_shift_adds_it_or_takes_it_out() {
    let mut s = fixture();
    let p = part(&s);
    click(&mut s, &p, "Edge1", "one", false, 1);
    assert_eq!(selected(&s), names(&p, &["Edge1"]));
    click(&mut s, &p, "Edge2", "one", true, 1);
    assert_eq!(selected(&s), names(&p, &["Edge1", "Edge2"]));
    click(&mut s, &p, "Edge1", "one", true, 1);
    assert_eq!(
        selected(&s),
        names(&p, &["Edge2"]),
        "Shift on one held: out"
    );
    click(&mut s, &p, "Face3", "one", false, 1);
    assert_eq!(
        selected(&s),
        names(&p, &["Face3"]),
        "no Shift: in its place"
    );
}

#[test]
fn the_whole_gesture_takes_the_body_from_a_face_an_edge_or_a_vertex() {
    let mut s = fixture();
    let p = part(&s);
    for element in ["Face2", "Edge5", "Vertex8"] {
        click(&mut s, &p, element, "whole", false, 1);
        assert_eq!(selected(&s), faces(&p, 1..=6), "the box from {element}");
    }
    // Shift adds the surface's, and again takes it out
    click(&mut s, &p, "Edge14", "whole", true, 1);
    assert_eq!(selected(&s), faces(&p, 1..=7));
    click(&mut s, &p, "Face7", "whole", true, 1);
    assert_eq!(selected(&s), faces(&p, 1..=6));
    // the same gesture again: the body is the widest, it stays
    click(&mut s, &p, "Face1", "whole", false, 1);
    assert_eq!(selected(&s), faces(&p, 1..=6));
}

/// A gesture never takes a kind the selection filter leaves out: with
/// Edges alone (Freeform's filter), ⌘ on an edge takes every edge of its
/// body, on a vertex with Points alone every vertex of it; with Faces on,
/// the body's faces as before.
#[test]
fn the_whole_gesture_takes_the_kind_the_filter_lets_through() {
    use cad_core::document::PartMode;
    use cad_tools::{Filter, FilterKind};
    let mut s = fixture();
    let p = part(&s);
    // Freeform, with `filter`: set again before each click, as the mock's
    // reply to a selection's step brings back a part of its own
    let free = |s: &mut AppState, filter: Filter| {
        let d = s.active_mut().unwrap();
        d.state.part.as_mut().unwrap().mode = PartMode::Free;
        d.select_filter = filter;
        assert!(s.active().unwrap().is_free());
    };
    let edges_only = Filter::only(FilterKind::Edges);
    free(&mut s, edges_only);
    click(&mut s, &p, "Edge5", "whole", false, 1);
    let edges: BTreeSet<String> = (1..=12).map(|i| format!("{p}.Edge{i}")).collect();
    assert_eq!(selected(&s), edges, "the box's edges");
    free(&mut s, edges_only);
    click(&mut s, &p, "Edge14", "whole", true, 1);
    let mut both = edges.clone();
    both.extend((13..=16).map(|i| format!("{p}.Edge{i}")));
    assert_eq!(selected(&s), both, "Shift adds the surface's");
    free(&mut s, Filter::only(FilterKind::Points));
    click(&mut s, &p, "Vertex2", "whole", false, 1);
    let vertices: BTreeSet<String> = (1..=8).map(|i| format!("{p}.Vertex{i}")).collect();
    assert_eq!(selected(&s), vertices);
    free(&mut s, Filter::ALL);
    click(&mut s, &p, "Edge5", "whole", false, 1);
    assert_eq!(selected(&s), faces(&p, 1..=6));
}

/// The hover lights what the click takes: with ⌘ held
/// over a face the body; with Alt over a face, once the engine has said
/// what it can (the mock: nothing, each level asked once and passed over),
/// the faces its feature made; an engine answer known lit at once, and the
/// click reading the same answer, asking nothing. A key let go, the hover
/// alone; the shape built again, the answers gone.
#[test]
fn the_hover_lights_what_the_click_takes() {
    use cad_tools::gesture::Keys;
    let mut s = fixture();
    let p = part(&s);
    let hover = |s: &mut AppState, element: &str, keys: Keys| -> BTreeSet<String> {
        let p = part(s);
        s.active_mut().unwrap().hover_element =
            Some((p.as_str().into(), ElementName(element.into())));
        s.gesture_hover(keys, None);
        s.settle();
        let d = s.active().unwrap();
        assert!(d.gesture_asked.is_empty(), "every level asked is answered");
        d.hover_set
            .iter()
            .map(|i| format!("{}.{}", i.object, i.element.as_ref().unwrap()))
            .collect()
    };
    let lit = hover(&mut s, "Face2", Keys::PRIMARY);
    assert_eq!(lit, faces(&p, 1..=6));
    click(&mut s, &p, "Face2", "whole", false, 1);
    assert_eq!(selected(&s), lit);
    // Alt over a face: its smooth faces asked (the mock says nothing), then
    // the faces its feature made, as the click takes them
    s.run("selection.clear", serde_json::Value::Null);
    let lit = hover(&mut s, "Face2", Keys::ALT);
    assert!(!lit.is_empty());
    click(&mut s, &p, "Face2", "chain", false, 1);
    assert_eq!(selected(&s), lit);
    // an answer the engine gave lights at once, and the click takes it
    // without asking again
    s.run("selection.clear", serde_json::Value::Null);
    let run: Vec<SelectionItem> = ["Edge5", "Edge6"]
        .iter()
        .map(|e| SelectionItem {
            object: p.as_str().into(),
            element: Some(ElementName((*e).into())),
        })
        .collect();
    s.active_mut().unwrap().gesture_cache.insert(
        (
            p.as_str().into(),
            ElementName("Edge5".into()),
            cad_tools::gesture::Takes::EdgeRun,
            None,
        ),
        run,
    );
    let lit = hover(&mut s, "Edge5", Keys::ALT);
    assert_eq!(lit, names(&p, &["Edge5", "Edge6"]));
    click(&mut s, &p, "Edge5", "chain", false, 1);
    assert_eq!(selected(&s), lit);
    // the key let go: the hover alone
    assert!(hover(&mut s, "Edge5", Keys::NONE).is_empty());
    // the shape built again: what the engine said of it goes
    let d = s.active_mut().unwrap();
    let shape = cad_protocol::attachments::TessellatedShape::default();
    d.show_shape(&p.as_str().into(), &shape);
    assert!(d.gesture_cache.is_empty());
}

#[test]
fn a_faces_chain_widens_to_the_faces_its_feature_made() {
    let mut s = fixture();
    let p = part(&s);
    // the mock says nothing of smooth faces: the level is passed over, the
    // faces the box's feature made taken
    click(&mut s, &p, "Face1", "chain", false, 1);
    assert_eq!(selected(&s), faces(&p, 1..=6));
    // what the engine would say of smooth faces, put in as its answer is
    let doc = s.active().unwrap().id;
    let face = |n: u32| SelectionItem {
        object: ObjectName::from(p.as_str()),
        element: Some(ElementName(format!("Face{n}"))),
    };
    s.active_mut().unwrap().selection.items.clear();
    s.active_mut().unwrap().gestures.forget();
    let press = Press {
        gesture: Gesture::Chain,
        adds: false,
    };
    s.gesture_took(doc, vec![], press, Some((0, vec![face(1), face(3)])));
    assert_eq!(
        selected(&s),
        names(&p, &["Face1", "Face3"]),
        "the engine's set"
    );
    click(&mut s, &p, "Face3", "chain", false, 1);
    assert_eq!(selected(&s), faces(&p, 1..=6), "again: its feature's faces");
}

#[test]
fn an_answer_that_comes_after_the_selection_changed_is_dropped() {
    let mut s = fixture();
    let p = part(&s);
    click(&mut s, &p, "Edge3", "one", false, 1);
    let doc = s.active().unwrap().id;
    let press = Press {
        gesture: Gesture::Chain,
        adds: false,
    };
    let stale = SelectionItem {
        object: ObjectName::from(p.as_str()),
        element: Some(ElementName("Edge9".into())),
    };
    // asked of an empty selection; Edge3 was clicked since
    s.gesture_took(doc, vec![], press, Some((0, vec![stale])));
    assert_eq!(selected(&s), names(&p, &["Edge3"]));
}

#[test]
fn a_double_click_acts_on_what_its_first_click_found() {
    let mut s = fixture();
    let p = part(&s);
    click(&mut s, &p, "Edge9", "one", false, 1);
    // Shift and a double-click on Edge1, which the mock runs alone: its
    // first click adds it, the double-click adds its chain to what was
    // there before it, never taking out what its first click put in
    click(&mut s, &p, "Edge1", "one", true, 1);
    assert_eq!(selected(&s), names(&p, &["Edge9", "Edge1"]));
    click(&mut s, &p, "Edge1", "chain", true, 2);
    assert_eq!(selected(&s), names(&p, &["Edge9", "Edge1"]));
    // without Shift: the chain alone
    click(&mut s, &p, "Edge4", "one", false, 1);
    click(&mut s, &p, "Edge4", "chain", false, 2);
    assert_eq!(selected(&s), names(&p, &["Edge4"]));
}

#[test]
fn a_shown_sketchs_curves_take_their_chain_their_sketch_and_those_alike() {
    let mut s = fixture();
    click(&mut s, "Sketch1", "Geo0", "chain", false, 1);
    assert_eq!(
        selected(&s),
        names("Sketch1", &["Geo0", "Geo1", "Geo2", "Geo3"]),
        "the square, end to end"
    );
    click(&mut s, "Sketch1", "Geo1", "whole", false, 1);
    assert_eq!(
        selected(&s),
        BTreeSet::from(["Sketch1".to_owned()]),
        "the sketch"
    );
    click(&mut s, "Sketch1", "Geo0", "alike", false, 1);
    assert_eq!(
        selected(&s),
        names("Sketch1", &["Geo0", "Geo2"]),
        "the square's other side as long and parallel"
    );
    click(&mut s, "Sketch2", "Geo1", "alike", true, 1);
    assert_eq!(
        selected(&s),
        [
            names("Sketch1", &["Geo0", "Geo2"]),
            names("Sketch2", &["Geo1", "Geo3"])
        ]
        .concat_sets(),
        "Shift adds the other sketch's"
    );
}

/// `a ∪ b ∪ …`.
trait ConcatSets {
    fn concat_sets(self) -> BTreeSet<String>;
}

impl<const N: usize> ConcatSets for [BTreeSet<String>; N] {
    fn concat_sets(self) -> BTreeSet<String> {
        self.into_iter().flatten().collect()
    }
}

#[test]
fn a_script_without_a_gesture_selects_as_it_always_has() {
    use cad_commands::CommandHandler;
    let mut s = fixture();
    let p = part(&s);
    let id = s.commands.get("selection.set").unwrap().id;
    s.execute(id, json!({ "object": p, "element": "Edge2" }))
        .unwrap();
    s.execute(
        id,
        json!({ "object": p, "element": "Edge3", "extend": true }),
    )
    .unwrap();
    assert_eq!(selected(&s), names(&p, &["Edge2", "Edge3"]));
}

/// What the running tool's boxes hold, every box's, as `object.element`.
fn held(s: &AppState, input: &str) -> BTreeSet<String> {
    let t = s.active().unwrap().feature_tool.as_ref().unwrap();
    let c = t.contract.as_ref().unwrap();
    c.inputs
        .of(input)
        .iter()
        .map(|p| format!("{}.{}", p.at.object, p.at.element))
        .collect()
}

fn edges(object: &str, range: std::ops::RangeInclusive<u32>) -> BTreeSet<String> {
    range.map(|i| format!("{object}.Edge{i}")).collect()
}

/// A tool started on the fixture with nothing selected.
fn tool(id: &str) -> AppState {
    let mut s = fixture();
    s.run("selection.clear", serde_json::Value::Null);
    s.run(id, serde_json::Value::Null);
    assert!(s.active().unwrap().feature_tool.is_some(), "{id} started");
    s
}

/// A tool's box takes every gesture's set: ⌘ the body's
/// edges, Alt the run the engine said, each as entries the box takes; the
/// same gesture on a set the box holds whole takes it out, never widening;
/// a set held in part has the rest put in. The engine saying nothing (the
/// mock), the one clicked. The hover lights what the click then takes.
#[test]
fn a_tools_box_takes_a_gestures_set_and_gives_it_back_whole() {
    let mut s = tool("feature.fillet");
    let p = part(&s);
    click(&mut s, &p, "Edge2", "whole", false, 1);
    assert_eq!(held(&s, "edges"), edges(&p, 1..=12), "the body's edges");
    click(&mut s, &p, "Edge5", "whole", false, 1);
    assert!(held(&s, "edges").is_empty(), "held whole: out again");
    click(&mut s, &p, "Edge3", "one", false, 1);
    click(&mut s, &p, "Edge4", "whole", false, 1);
    assert_eq!(
        held(&s, "edges"),
        edges(&p, 1..=12),
        "held in part: the rest in"
    );
    // the mock says nothing of runs: Alt takes the one clicked, out here
    click(&mut s, &p, "Edge1", "chain", false, 1);
    assert_eq!(held(&s, "edges"), edges(&p, 2..=12));
    // a run the engine said, kept: the hover lights it, the click takes it
    let run: Vec<SelectionItem> = ["Edge1", "Edge9"]
        .iter()
        .map(|e| SelectionItem {
            object: p.as_str().into(),
            element: Some(ElementName((*e).into())),
        })
        .collect();
    s.active_mut().unwrap().gesture_cache.insert(
        (
            p.as_str().into(),
            ElementName("Edge9".into()),
            cad_tools::gesture::Takes::EdgeRun,
            None,
        ),
        run,
    );
    click(&mut s, &p, "Edge9", "one", false, 1);
    assert!(!held(&s, "edges").contains(&format!("{p}.Edge9")));
    s.active_mut().unwrap().hover_element = Some((p.as_str().into(), ElementName("Edge9".into())));
    s.gesture_hover(cad_tools::gesture::Keys::ALT, None);
    let lit: BTreeSet<String> = s
        .active()
        .unwrap()
        .hover_set
        .iter()
        .map(|i| format!("{}.{}", i.object, i.element.as_ref().unwrap()))
        .collect();
    assert_eq!(
        lit,
        names(&p, &["Edge1", "Edge9"]),
        "what the click puts in"
    );
    click(&mut s, &p, "Edge9", "chain", false, 1);
    assert_eq!(held(&s, "edges"), edges(&p, 1..=12));
}

/// A box of one takes the one clicked whatever the keys: Revolve's axis
/// takes the edge clicked, never the body's.
#[test]
fn a_box_of_one_takes_the_one_clicked() {
    let mut s = tool("feature.revolve");
    let p = part(&s);
    s.run("feature.pick_box", json!({ "input": "axis" }));
    click(&mut s, &p, "Edge1", "whole", false, 1);
    assert_eq!(held(&s, "axis"), names(&p, &["Edge1"]));
}

/// A box of curves takes a sketch's run with Alt, a 2D sketch's by its
/// geometry and a 3D sketch's where its curves are in space, to the fork
/// (a 3D sketch's was refused); held whole, out again.
#[test]
fn a_box_of_curves_takes_a_sketchs_run_flat_or_in_space() {
    use cad_protocol::sketch::{GeoId, Geometry, GeometryItem, SketchState, Space, SpaceShape};
    let mut s = fixture();
    // a 3D sketch: two lines to a fork, two more past it
    let shapes = vec![
        SpaceShape::Line {
            start: [0.0, 0.0, 0.0],
            end: [10.0, 0.0, 0.0],
        },
        SpaceShape::Line {
            start: [10.0, 0.0, 0.0],
            end: [10.0, 0.0, 10.0],
        },
        SpaceShape::Line {
            start: [10.0, 0.0, 10.0],
            end: [20.0, 0.0, 10.0],
        },
        SpaceShape::Line {
            start: [10.0, 0.0, 10.0],
            end: [10.0, 10.0, 10.0],
        },
    ];
    let state = SketchState {
        geometry: shapes
            .iter()
            .enumerate()
            .map(|(i, sh)| GeometryItem {
                id: GeoId(i as i32),
                geometry: match sh {
                    SpaceShape::Line { start, end } => Geometry::Line {
                        start: [start[0], start[1]],
                        end: [end[0], end[1]],
                    },
                    _ => unreachable!(),
                },
                construction: false,
            })
            .collect(),
        space: Some(Box::new(Space {
            geometry: shapes,
            ..Default::default()
        })),
        ..Default::default()
    };
    let d = s.active_mut().unwrap();
    let mut summary = d
        .state
        .objects
        .get(&ObjectName::from("Sketch1"))
        .unwrap()
        .clone();
    summary.name = "Sketch3".into();
    summary.label = "Sketch3".into();
    d.state.objects.insert("Sketch3".into(), summary);
    let frame = d.sketches.get(&ObjectName::from("Sketch1")).unwrap().1;
    d.sketches.insert("Sketch3".into(), (state, frame));
    s.run("selection.clear", serde_json::Value::Null);
    s.run("feature.boundary", serde_json::Value::Null);
    assert!(s.active().unwrap().feature_tool.is_some());
    click(&mut s, "Sketch1", "Geo0", "chain", false, 1);
    assert_eq!(
        held(&s, "first"),
        names("Sketch1", &["Geo0", "Geo1", "Geo2", "Geo3"]),
        "the square's four, closed"
    );
    click(&mut s, "Sketch1", "Geo2", "chain", false, 1);
    assert!(held(&s, "first").is_empty(), "held whole: out again");
    click(&mut s, "Sketch3", "Geo0", "chain", false, 1);
    assert_eq!(
        held(&s, "first"),
        names("Sketch3", &["Geo0", "Geo1"]),
        "to the fork"
    );
}

/// ⌘ held over an edge whose body the app cannot tell (no counts of the
/// bodies' elements, faces of two bodies) while a tool runs asks the engine
/// nothing and lights the edge alone: asked, a body's
/// level came back empty and was asked again at once, the app never idle.
#[test]
fn a_body_not_known_asks_nothing() {
    let mut s = tool("feature.fillet");
    let p = part(&s);
    let d = s.active_mut().unwrap();
    d.body_elements.clear();
    d.hover_element = Some((p.as_str().into(), ElementName("Edge2".into())));
    s.gesture_hover(cad_tools::gesture::Keys::PRIMARY, None);
    let d = s.active().unwrap();
    assert!(d.gesture_asked.is_empty(), "nothing asked");
    let lit: BTreeSet<String> = d
        .hover_set
        .iter()
        .map(|i| format!("{}.{}", i.object, i.element.as_ref().unwrap()))
        .collect();
    assert_eq!(lit, names(&p, &["Edge2"]));
    click(&mut s, &p, "Edge2", "whole", false, 1);
    assert_eq!(held(&s, "edges"), names(&p, &["Edge2"]));
}

/// A tool building on a feature picks on its base, its edges shown over the
/// preview under the feature's name (Fillet on the engine): ⌘ takes the
/// body's edges named there, by the counts kept for the base as for any
/// shape shown (it took the one clicked).
#[test]
fn a_tools_base_takes_its_bodys_edges() {
    let mut s = tool("feature.fillet");
    let p = part(&s);
    let d = s.active_mut().unwrap();
    let shape = d
        .scene
        .source(&ObjectName::from(p.as_str()))
        .unwrap()
        .clone();
    let base = ObjectName::from("Pad");
    d.feature_tool.as_mut().unwrap().base = Some(base.clone());
    let color = s.theme.cad.base_edge;
    s.active_mut()
        .unwrap()
        .show_base_edges(&base, &shape, color);
    click(&mut s, "Pad", "Edge2", "whole", false, 1);
    let held = held(&s, "edges");
    assert_eq!(held.len(), 12, "{held:?}");
}
