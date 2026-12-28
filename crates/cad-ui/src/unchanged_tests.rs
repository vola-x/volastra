//! Nothing changes unless the user changed it: parts, assemblies and drawings
//! opened, looked at,
//! rebuilt, re-solved, their references resolved, and a part they use
//! saved anew, are none of them unsaved and ask for no save. Through the
//! mock kernel, on generated files.

use crate::app_state::AppState;
use crate::drawing_edit::DimMode;
use crate::engines::engine_of;
use crate::files::tests::{run, scratch, state};
use cad_core::document::OriginPlane;
use serde_json::{Value, json};
use std::path::Path;

/// A sketch made and kept on the active part: one undo step.
fn sketch(s: &mut AppState) {
    let top = s
        .active()
        .unwrap()
        .plane_object(OriginPlane::Top)
        .unwrap()
        .to_string();
    run(s, "selection.set", json!({ "object": top })).unwrap();
    run(s, "sketch.new", Value::Null).unwrap();
    run(s, "sketch.exit", Value::Null).unwrap();
}

fn close_all(s: &mut AppState) {
    while !s.drawings.is_empty() {
        run(s, "file.close", json!({ "drawing": 0 })).unwrap();
    }
    while let Some(d) = s.documents.first() {
        let doc = d.id.0;
        run(s, "file.close", json!({ "doc": doc })).unwrap();
    }
}

fn nothing_unsaved(s: &AppState, what: &str) {
    assert!(
        s.unsaved_targets().is_empty(),
        "{what}: {:?}",
        s.unsaved_targets()
    );
}

/// A part with a sketch, saved at `path`.
fn saved_part(s: &mut AppState, path: &Path) {
    sketch(s);
    run(s, "file.save", json!({ "path": path })).unwrap();
}

#[test]
fn a_part_opened_looked_at_and_rebuilt_is_unchanged() {
    let dir = scratch("unchanged-part");
    let path = dir.join("Plate.vola");
    let mut s = state();
    saved_part(&mut s, &path);
    close_all(&mut s);
    run(&mut s, "file.open", json!({ "path": path })).unwrap();
    nothing_unsaved(&s, "opened");
    for c in ["view.isometric", "view.fit", "view.top", "edit.rebuild"] {
        run(&mut s, c, Value::Null).unwrap();
    }
    run(&mut s, "selection.set", json!({ "object": "Sketch" })).ok();
    run(&mut s, "selection.clear", Value::Null).ok();
    nothing_unsaved(&s, "looked at and rebuilt");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_assembly_reopened_and_re_solved_is_unchanged() {
    let dir = scratch("unchanged-assembly");
    let mut s = state();
    saved_part(&mut s, &dir.join("Plate.vola"));
    run(&mut s, "file.new", Value::Null).unwrap();
    saved_part(&mut s, &dir.join("Block.vola"));
    run(&mut s, "file.new_assembly", Value::Null).unwrap();
    run(&mut s, "assembly.insert", json!({ "part": 0 })).unwrap();
    run(&mut s, "assembly.insert", json!({ "part": 1 })).unwrap();
    let path = dir.join("Stack.vola");
    run(&mut s, "file.save", json!({ "path": path })).unwrap();
    nothing_unsaved(&s, "saved");
    close_all(&mut s);
    run(&mut s, "file.open", json!({ "path": path })).unwrap();
    let asm = s.active().unwrap();
    assert_eq!(
        asm.state.assembly.as_ref().map(|a| a.components.len()),
        Some(2),
        "its components found"
    );
    nothing_unsaved(&s, "opened and solved");
    run(&mut s, "view.fit", Value::Null).unwrap();
    nothing_unsaved(&s, "looked at");
    let _ = std::fs::remove_dir_all(dir);
}

/// A saved assembly at `dir/name.vola` of the saved parts `parts`, every
/// document closed after.
fn saved_assembly(s: &mut AppState, dir: &Path, name: &str, parts: &[&Path]) -> std::path::PathBuf {
    close_all(s);
    for p in parts {
        run(s, "file.open", json!({ "path": p })).unwrap();
    }
    run(s, "file.new_assembly", Value::Null).unwrap();
    for i in 0..parts.len() {
        run(s, "assembly.insert", json!({ "part": i })).unwrap();
    }
    let path = dir.join(format!("{name}.vola"));
    run(s, "file.save", json!({ "path": path })).unwrap();
    close_all(s);
    path
}

fn id_of(s: &AppState, label: &str) -> cad_core::ids::DocId {
    s.documents
        .iter()
        .find(|d| d.state.label == label)
        .unwrap_or_else(|| panic!("{label} open"))
        .id
}

/// Engines: an assembly opened while a part of it is open
/// in an engine of its own, edited and not saved, takes it as it is from
/// there: the part stays where it runs with its
/// edits and its undo steps. Only the part is unsaved.
#[test]
fn an_assembly_opened_takes_its_part_edited_where_it_runs() {
    let dir = scratch("engines-assembly");
    let mut s = state();
    let plate = dir.join("Plate.vola");
    saved_part(&mut s, &plate);
    let stack = saved_assembly(&mut s, &dir, "Stack", &[&plate]);
    run(&mut s, "file.open", json!({ "path": plate })).unwrap();
    sketch(&mut s);
    let part = s.active().unwrap().id;
    let steps = s.active().unwrap().state.undo.len();
    assert!(steps > 0, "an edit to undo");
    run(&mut s, "file.open", json!({ "path": stack })).unwrap();
    let asm = id_of(&s, "Stack");
    let p = s
        .documents
        .iter()
        .find(|d| d.state.assembly.is_none())
        .unwrap();
    assert_eq!(p.id, part, "the part stays where it runs");
    assert_eq!(p.state.undo.len(), steps, "its steps kept");
    assert_ne!(engine_of(asm), engine_of(part), "each in its own engine");
    assert_eq!(
        s.unsaved_targets(),
        [crate::files::Target::Part(part)],
        "the part alone unsaved"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A part with steps to undo, inserted into an assembly in another engine,
/// stays where it runs with its history: the same
/// steps to undo, and nothing said of steps lost.
#[test]
fn a_part_inserted_into_an_assembly_keeps_its_undo_steps() {
    let dir = scratch("engines-history");
    let mut s = state();
    saved_part(&mut s, &dir.join("Plate.vola"));
    sketch(&mut s);
    let part = s.active().unwrap().id;
    let steps = s.active().unwrap().state.undo.clone();
    assert!(steps.len() >= 2, "{steps:?}");
    run(&mut s, "file.new_assembly", Value::Null).unwrap();
    assert_ne!(engine_of(s.active().unwrap().id), engine_of(part));
    run(&mut s, "assembly.insert", json!({ "part": 0 })).unwrap();
    let moved = id_of(&s, "Plate");
    assert_eq!(moved, part, "it stays where it runs");
    assert_eq!(s.doc(moved).unwrap().state.undo, steps, "its steps kept");
    assert!(
        !s.status
            .as_ref()
            .is_some_and(|m| m.0.contains("can no longer be undone")),
        "{:?}",
        s.status
    );
    run(&mut s, "window.show_tab", json!({ "part": 0 })).unwrap();
    run(&mut s, "edit.undo", Value::Null).unwrap();
    assert_eq!(s.doc(moved).unwrap().state.undo.len(), steps.len() - 1);
    let _ = std::fs::remove_dir_all(dir);
}

/// Two assemblies using one part, each opened from its file: nothing
/// becomes unsaved.
#[test]
fn two_assemblies_sharing_a_part_open_unchanged() {
    let dir = scratch("engines-two-assemblies");
    let mut s = state();
    let plate = dir.join("Plate.vola");
    saved_part(&mut s, &plate);
    let stack = saved_assembly(&mut s, &dir, "Stack", &[&plate]);
    let tower = saved_assembly(&mut s, &dir, "Tower", &[&plate]);
    run(&mut s, "file.open", json!({ "path": stack })).unwrap();
    run(&mut s, "file.open", json!({ "path": tower })).unwrap();
    nothing_unsaved(&s, "opened");
    let _ = std::fs::remove_dir_all(dir);
}

/// An assembly whose parts are open in two engines: each stays where it
/// runs, and the edited part keeps its steps.
#[test]
fn an_assembly_takes_its_parts_from_two_engines() {
    let dir = scratch("engines-spread");
    let mut s = state();
    let plate = dir.join("Plate.vola");
    saved_part(&mut s, &plate);
    run(&mut s, "file.new", Value::Null).unwrap();
    let block = dir.join("Block.vola");
    saved_part(&mut s, &block);
    let stack = saved_assembly(&mut s, &dir, "Stack", &[&plate, &block]);
    run(&mut s, "file.open", json!({ "path": plate })).unwrap();
    sketch(&mut s);
    let steps = s.active().unwrap().state.undo.len();
    run(&mut s, "file.open", json!({ "path": block })).unwrap();
    assert_ne!(
        engine_of(id_of(&s, "Plate")),
        engine_of(id_of(&s, "Block")),
        "opened in engines of their own"
    );
    run(&mut s, "file.open", json!({ "path": stack })).unwrap();
    let plate_now = id_of(&s, "Plate");
    let p = s.documents.iter().find(|d| d.id == plate_now).unwrap();
    assert_eq!(p.state.undo.len(), steps, "Plate's steps kept");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_drawing_reopened_with_its_references_resolved_is_unchanged() {
    let dir = scratch("unchanged-drawing");
    let part = dir.join("Bracket.vola");
    let mut s = state();
    saved_part(&mut s, &part);
    run(&mut s, "drawing.new_from_part", Value::Null).unwrap();
    run(
        &mut s,
        "drawing.new_dialog",
        json!({ "views": "standard3" }),
    )
    .unwrap();
    run(&mut s, "drawing.create", Value::Null).unwrap();
    // a dimension on an edge of the first view: references to the part
    let e = s.drawing_mut().unwrap();
    let at = e.drawing.views[0].at;
    e.start_dimension(DimMode::Smart);
    let edge = (0..80)
        .flat_map(|r| {
            let r = r as f64;
            [[r, 0.0], [-r, 0.0], [0.0, r], [0.0, -r], [r, r], [-r, -r]]
        })
        .map(|[dx, dy]| [at[0] + dx, at[1] + dy])
        .find(|&p| {
            e.pointer_move(p);
            e.hover_pick
                .as_ref()
                .is_some_and(|m| m.element.as_str().starts_with("Edge"))
        })
        .expect("an edge of the first view");
    e.click(edge, false, 1);
    e.click([edge[0], edge[1] + 15.0], false, 1);
    s.flush_drawings();
    s.settle();
    let refs = |s: &AppState| {
        s.drawing()
            .unwrap()
            .drawing
            .annotations
            .iter()
            .flat_map(|a| a.anchors())
            .filter(|r| r.reference.starts_with("id:"))
            .count()
    };
    assert_eq!(refs(&s), 1, "the dimension holds the part's lasting id");
    let path = dir.join("Bracket Drawing.vola");
    run(&mut s, "file.save", json!({ "path": path })).unwrap();
    nothing_unsaved(&s, "saved: nothing written into the part");
    close_all(&mut s);
    run(&mut s, "file.open", json!({ "path": path })).unwrap();
    assert_eq!(s.documents.len(), 1, "its part opened for it");
    assert_eq!(refs(&s), 1);
    nothing_unsaved(&s, "opened, projected and its references resolved");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_parts_new_version_leaves_what_uses_it_unchanged() {
    let dir = scratch("unchanged-child");
    let part = dir.join("Plate.vola");
    let mut s = state();
    saved_part(&mut s, &part);
    let part_doc = s.active().unwrap().id;
    run(&mut s, "drawing.new_from_part", Value::Null).unwrap();
    run(
        &mut s,
        "drawing.new_dialog",
        json!({ "views": "standard3" }),
    )
    .unwrap();
    run(&mut s, "drawing.create", Value::Null).unwrap();
    run(
        &mut s,
        "file.save",
        json!({ "path": dir.join("Plate Drawing.vola") }),
    )
    .unwrap();
    run(&mut s, "file.new_assembly", Value::Null).unwrap();
    run(&mut s, "assembly.insert", json!({ "part": 0 })).unwrap();
    run(
        &mut s,
        "file.save",
        json!({ "path": dir.join("Stack.vola") }),
    )
    .unwrap();
    nothing_unsaved(&s, "all saved");
    // the part moved into the assembly's engine to go in
    let part_doc = s
        .documents
        .iter()
        .find(|d| d.state.assembly.is_none())
        .map_or(part_doc, |d| d.id);
    // the part changes and is saved: its assembly takes it again, its
    // drawing projects it again
    let i = s.documents.iter().position(|d| d.id == part_doc).unwrap();
    run(&mut s, "window.show_tab", json!({ "part": i })).unwrap();
    sketch(&mut s);
    run(&mut s, "file.save", json!({ "doc": part_doc.0 })).unwrap();
    nothing_unsaved(&s, "a new version of the part");
    let _ = std::fs::remove_dir_all(dir);
}
