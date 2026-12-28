//! The selection grammar in a sketch: a click with its keys
//! on a sketch's curve, through `Editor::click` as the view sends it, and a
//! double-click through `gesture_click` as `sketch.select_chain` does. The
//! keys are the table's (`cad_tools::gesture::BINDINGS`), so a test says
//! which gesture it means and the keys come from there: changing a key there
//! changes nothing here. A 3D sketch's curves (and so Freeform's Curves, the
//! same editor) run and are alike in space, by `cad_sketch::select`'s
//! own (`space_run`, `space_alike`), tested there.

use crate::sketch_edit::{Editor, Mods};
use cad_protocol::sketch::{Space, SpaceShape};
use cad_sketch::items::SketchItem;
use cad_sketch::{GeoId, Geometry, GeometryItem, PointPos, SketchState};
use cad_tools::gesture::{BINDINGS, Gesture, Keys, Press};

/// The keys that make `gesture`, from the table, with Shift if `adds`.
fn mods(gesture: Gesture, adds: bool) -> Mods {
    let (keys, _) = BINDINGS
        .iter()
        .find(|(_, g)| *g == gesture)
        .copied()
        .expect("every gesture has its keys");
    let keys = if adds {
        Keys {
            shift: true,
            ..keys
        }
    } else {
        keys
    };
    Mods::from_keys(keys.primary, keys.alt, keys.shift)
}

fn line(id: i32, a: [f64; 2], b: [f64; 2], construction: bool) -> GeometryItem {
    GeometryItem {
        id: GeoId(id),
        geometry: Geometry::Line { start: a, end: b },
        construction,
    }
}

fn circle(id: i32, c: [f64; 2], r: f64) -> GeometryItem {
    GeometryItem {
        id: GeoId(id),
        geometry: Geometry::Circle {
            center: c,
            radius: r,
        },
        construction: false,
    }
}

/// An L whose top forks in two (0 to 3), a line as long as the L's foot and
/// parallel to it (4), a construction one the same (5), two circles of one
/// radius (6, 7) and one of another (8).
fn sketch() -> Editor {
    let mut e = Editor::new(SketchState {
        geometry: vec![
            line(0, [0.0, 0.0], [10.0, 0.0], false),
            line(1, [10.0, 0.0], [10.0, 10.0], false),
            line(2, [10.0, 10.0], [20.0, 10.0], false),
            line(3, [10.0, 10.0], [10.0, 20.0], false),
            line(4, [30.0, 0.0], [40.0, 0.0], false),
            line(5, [0.0, 30.0], [10.0, 30.0], true),
            circle(6, [50.0, 50.0], 3.0),
            circle(7, [60.0, 50.0], 3.0),
            circle(8, [70.0, 50.0], 4.0),
        ],
        ..Default::default()
    });
    e.px = 0.1;
    e
}

fn edges(ids: &[i32]) -> Vec<SketchItem> {
    ids.iter()
        .map(|i| SketchItem::Edge { geo: GeoId(*i) })
        .collect()
}

fn sorted(mut items: Vec<SketchItem>) -> Vec<SketchItem> {
    items.sort_by_key(|i| format!("{i:?}"));
    items
}

/// Where a click lands on each curve: a line's middle, a circle's right.
fn on(id: i32) -> [f64; 2] {
    match id {
        0 => [5.0, 0.0],
        1 => [10.0, 5.0],
        2 => [15.0, 10.0],
        3 => [10.0, 15.0],
        4 => [35.0, 0.0],
        5 => [5.0, 30.0],
        6 => [53.0, 50.0],
        7 => [63.0, 50.0],
        8 => [74.0, 50.0],
        _ => unreachable!(),
    }
}

/// A click takes one curve; Shift and a click adds one, and takes it out
/// again where it was selected; a click elsewhere with nothing under it
/// clears, Shift's leaves it.
#[test]
fn a_click_takes_one_curve_and_shift_adds_or_takes_out() {
    let mut e = sketch();
    e.click(on(0), mods(Gesture::One, false));
    assert_eq!(e.selection, edges(&[0]));
    e.click(on(4), mods(Gesture::One, true));
    assert_eq!(e.selection, edges(&[0, 4]));
    e.click(on(0), mods(Gesture::One, true));
    assert_eq!(e.selection, edges(&[4]), "Shift on one held takes it out");
    e.click(on(2), mods(Gesture::One, false));
    assert_eq!(e.selection, edges(&[2]), "a click alone replaces");
    e.click([100.0, 100.0], mods(Gesture::One, true));
    assert_eq!(e.selection, edges(&[2]), "Shift on nothing keeps it");
    e.click([100.0, 100.0], mods(Gesture::One, false));
    assert!(e.selection.is_empty());
}

/// Alt and a click: the curves joined end to end up to a fork, round any
/// corner; the same again widens to every curve joined, through the fork;
/// once more, past the widest, it stays.
#[test]
fn the_chain_runs_to_a_fork_then_widens_through_it() {
    let mut e = sketch();
    e.click(on(0), mods(Gesture::Chain, false));
    assert_eq!(sorted(e.selection.clone()), edges(&[0, 1]));
    e.click(on(0), mods(Gesture::Chain, false));
    assert_eq!(sorted(e.selection.clone()), edges(&[0, 1, 2, 3]));
    e.click(on(1), mods(Gesture::Chain, false));
    assert_eq!(
        sorted(e.selection.clone()),
        edges(&[0, 1, 2, 3]),
        "past the widest it stays"
    );
    // a curve from the fork: its run is itself, the fork at its end; the
    // same again widens past it, whatever the click before was
    e.click(on(3), mods(Gesture::One, false));
    e.click(on(3), mods(Gesture::Chain, false));
    assert_eq!(e.selection, edges(&[3]));
    e.click(on(3), mods(Gesture::Chain, false));
    assert_eq!(sorted(e.selection.clone()), edges(&[0, 1, 2, 3]));
    // a gesture of other keys in between starts it again
    e.click(on(3), mods(Gesture::One, false));
    e.click(on(3), mods(Gesture::Chain, false));
    assert_eq!(e.selection, edges(&[3]));
}

/// Shift with Alt adds the run and never widens; on a run wholly held it
/// takes it out.
#[test]
fn shift_adds_a_run_and_takes_it_out_never_widening() {
    let mut e = sketch();
    e.click(on(4), mods(Gesture::One, false));
    e.click(on(0), mods(Gesture::Chain, true));
    assert_eq!(sorted(e.selection.clone()), edges(&[0, 1, 4]));
    e.click(on(0), mods(Gesture::Chain, true));
    assert_eq!(e.selection, edges(&[4]), "the run held, taken out");
}

/// ⌘ and a click: every curve of the sketch, construction too.
#[test]
fn cmd_takes_the_whole_sketch() {
    let mut e = sketch();
    e.click(on(2), mods(Gesture::Whole, false));
    assert_eq!(
        sorted(e.selection.clone()),
        edges(&[0, 1, 2, 3, 4, 5, 6, 7, 8])
    );
    e.click(on(2), mods(Gesture::Whole, true));
    assert!(
        e.selection.is_empty(),
        "Shift on the sketch held takes it out"
    );
}

/// ⌘, Alt and a click: the curves of the same kind and size, a line's
/// parallel too, construction only with construction.
#[test]
fn cmd_alt_takes_the_curves_alike() {
    let mut e = sketch();
    e.click(on(0), mods(Gesture::Alike, false));
    assert_eq!(sorted(e.selection.clone()), edges(&[0, 2, 4]));
    e.click(on(6), mods(Gesture::Alike, false));
    assert_eq!(sorted(e.selection.clone()), edges(&[6, 7]));
    e.click(on(5), mods(Gesture::Alike, false));
    assert_eq!(
        e.selection,
        edges(&[5]),
        "construction alike only with its own kind"
    );
    e.click(on(8), mods(Gesture::Alike, false));
    assert_eq!(e.selection, edges(&[8]), "a radius of its own");
}

/// A double-click on a curve is Alt and a click on it: the run, from the
/// selection as it was before the double-click's first click (which took
/// the curve alone); Shift's double-click adds the run, its first click's
/// toggle undone.
#[test]
fn a_double_click_is_the_chain_from_before_its_first_click() {
    let chain = |adds| Press {
        gesture: Gesture::Chain,
        adds,
    };
    let mut e = sketch();
    e.click(on(4), mods(Gesture::One, false));
    e.click(on(0), mods(Gesture::One, false));
    e.gesture_click(SketchItem::Edge { geo: GeoId(0) }, chain(false), 2);
    assert_eq!(sorted(e.selection.clone()), edges(&[0, 1]));
    // with Shift: 4 held, a first click adds 0, the second's chain adds
    // the run to 4, not to the click's toggle
    let mut e = sketch();
    e.click(on(4), mods(Gesture::One, false));
    e.click(on(0), mods(Gesture::One, true));
    e.gesture_click(SketchItem::Edge { geo: GeoId(0) }, chain(true), 2);
    assert_eq!(sorted(e.selection.clone()), edges(&[0, 1, 4]));
    // a double-click again widens
    e.click(on(0), mods(Gesture::One, false));
    e.gesture_click(SketchItem::Edge { geo: GeoId(0) }, chain(false), 2);
    e.click(on(0), mods(Gesture::One, false));
    e.gesture_click(SketchItem::Edge { geo: GeoId(0) }, chain(false), 2);
    assert_eq!(sorted(e.selection.clone()), edges(&[0, 1, 2, 3]));
}

/// A point, or a curve's end, takes itself whatever the gesture but ⌘,
/// which takes the sketch.
#[test]
fn a_point_takes_itself_but_for_the_whole_sketch() {
    let mut e = sketch();
    let end = SketchItem::Point {
        geo: GeoId(0),
        pos: PointPos::Start,
    };
    for gesture in [Gesture::One, Gesture::Chain, Gesture::Alike] {
        e.selection.clear();
        e.gesture_click(
            end,
            Press {
                gesture,
                adds: false,
            },
            1,
        );
        assert_eq!(e.selection, vec![end], "{gesture:?}");
    }
    e.gesture_click(
        end,
        Press {
            gesture: Gesture::Whole,
            adds: false,
        },
        1,
    );
    assert_eq!(e.selection.len(), 9);
}

/// A 3D sketch's curves run and are alike where they are in space, not as
/// the view sees them: an L up a corner and a fork at its top, seen from
/// above, where the upright is a dot.
#[test]
fn a_3d_sketchs_curves_go_by_space() {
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
    // the view: from above, each as it is seen
    let seen = |s: &SpaceShape| match s {
        SpaceShape::Line { start, end } => Geometry::Line {
            start: [start[0], start[1]],
            end: [end[0], end[1]],
        },
        _ => unreachable!(),
    };
    let state = SketchState {
        geometry: shapes
            .iter()
            .enumerate()
            .map(|(i, s)| GeometryItem {
                id: GeoId(i as i32),
                geometry: seen(s),
                construction: false,
            })
            .collect(),
        ..Default::default()
    };
    let mut truth = state.clone();
    truth.space = Some(Box::new(Space {
        geometry: shapes,
        ..Default::default()
    }));
    let mut e = Editor::new(state);
    e.px = 0.1;
    let lens = cad_sketch::space::Lens {
        frame: [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ],
        eye: None,
        plane: None,
    };
    e.space = Some(crate::sketch_space::space_edit(&truth, lens));
    let item = SketchItem::Edge { geo: GeoId(0) };
    let press = |gesture| Press {
        gesture,
        adds: false,
    };
    e.gesture_click(item, press(Gesture::Chain), 1);
    assert_eq!(
        sorted(e.selection.clone()),
        edges(&[0, 1]),
        "round the corner to the fork"
    );
    e.gesture_click(item, press(Gesture::Chain), 1);
    assert_eq!(sorted(e.selection.clone()), edges(&[0, 1, 2, 3]));
    e.gesture_click(item, press(Gesture::Alike), 1);
    assert_eq!(
        sorted(e.selection.clone()),
        edges(&[0, 2]),
        "as long and parallel in space; the upright is no dot there"
    );
}

/// The model's edge under a sketch, and its vertex, are clicked as the
/// sketch's own curves are, no key held: a click takes the edge, Shift adds
/// it to the sketch's own, and every other gesture takes it alone, as it
/// does anything that is not the sketch's own (it is no curve of the sketch,
/// so ⌘ never takes the sketch from it).
#[test]
fn the_models_edge_is_clicked_as_the_sketchs_own_and_taken_alone() {
    use cad_core::ids::{ElementKind, ElementName};
    use cad_protocol::methods::feature::ElementRef;
    let mut e = sketch();
    let item = |kind, i, geometry| cad_sketch::UnderlayItem {
        source: ElementRef {
            object: "Pad".into(),
            element: ElementName::new(kind, i),
        },
        geometry,
        in_plane: true,
        crosses: false,
        space: None,
    };
    e.set_underlay(vec![item(
        ElementKind::Edge,
        3,
        Geometry::Line {
            start: [0.0, -20.0],
            end: [30.0, -20.0],
        },
    )]);
    let at = [15.0, -20.0];
    e.click(at, mods(Gesture::One, false));
    let [edge] = e.selection.as_slice() else {
        panic!("one: {:?}", e.selection);
    };
    let edge = *edge;
    assert!(
        edge.geo().is_some_and(|g| g.0 < 0),
        "the model's, not the sketch's own: {edge:?}"
    );
    e.click(on(0), mods(Gesture::One, true));
    assert_eq!(e.selection, vec![edge, SketchItem::Edge { geo: GeoId(0) }]);
    for gesture in [Gesture::Chain, Gesture::Whole, Gesture::Alike] {
        e.click(at, mods(gesture, false));
        assert_eq!(e.selection, vec![edge], "{gesture:?} takes it alone");
    }
}

/// A gesture never takes a kind the selection filter leaves out (the
/// Curves' filter in Freeform): with Points alone ⌘ on a curve's end takes
/// every point of the sketch and no curve; with Edges alone, its curves.
#[test]
fn the_whole_sketch_is_the_kind_the_filter_lets_through() {
    use cad_tools::{Filter, FilterKind};
    let mut e = sketch();
    e.filter = Filter::only(FilterKind::Points);
    let end = SketchItem::Point {
        geo: GeoId(4),
        pos: PointPos::End,
    };
    e.gesture_click(
        end,
        Press {
            gesture: Gesture::Whole,
            adds: false,
        },
        1,
    );
    assert!(
        e.selection.len() > 9
            && e.selection
                .iter()
                .all(|i| matches!(i, SketchItem::Point { geo, .. } if geo.0 >= 0)),
        "{:?}",
        e.selection
    );
    assert!(e.selection.contains(&end));
    e.filter = Filter::only(FilterKind::Edges);
    e.click(on(2), mods(Gesture::Whole, false));
    assert_eq!(
        sorted(e.selection.clone()),
        edges(&[0, 1, 2, 3, 4, 5, 6, 7, 8])
    );
}

/// The hover lights what the click takes (the pick
/// basics): for every gesture and every kind of thing under the pointer,
/// what lights with the keys held is what the click then selects, and with
/// the keys still held what the same click again would take, widening; with
/// Shift, what it adds. No key, nothing more than the hover.
#[test]
fn the_hover_lights_what_the_click_takes() {
    for gesture in [Gesture::Chain, Gesture::Whole, Gesture::Alike] {
        for id in [0, 3, 5, 6] {
            let mut e = sketch();
            e.pointer_move(on(id), mods(gesture, false));
            let lit = sorted(e.hover_set.clone());
            assert!(!lit.is_empty(), "{gesture:?} on {id}");
            e.click(on(id), mods(gesture, false));
            assert_eq!(sorted(e.selection.clone()), lit, "{gesture:?} on {id}");
            // held still: what the same click takes now
            let next = sorted(e.hover_set.clone());
            e.click(on(id), mods(gesture, false));
            if next.is_empty() {
                assert_eq!(sorted(e.selection.clone()), lit, "past the widest it stays");
            } else {
                assert_eq!(
                    sorted(e.selection.clone()),
                    next,
                    "{gesture:?} again on {id}"
                );
            }
        }
    }
    // Shift with Alt: the run it adds
    let mut e = sketch();
    e.click(on(4), mods(Gesture::One, false));
    e.pointer_move(on(0), mods(Gesture::Chain, true));
    assert_eq!(sorted(e.hover_set.clone()), edges(&[0, 1]));
    // no key, or Shift alone: the hover alone
    e.pointer_move(on(0), mods(Gesture::One, false));
    assert!(e.hover_set.is_empty());
    e.pointer_move(on(0), mods(Gesture::One, true));
    assert!(e.hover_set.is_empty());
    // a tool armed: what it would draw on, never a gesture's set
    e.start_tool(crate::app_state::SketchTool::Line).unwrap();
    e.pointer_move(on(0), mods(Gesture::Chain, false));
    assert!(e.hover_set.is_empty());
}
