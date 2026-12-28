//! Edit in Context through the mock kernel: a part, a
//! sub-assembly and a part inside one opened with the assembly drawn around
//! them and back, and the common ways it can go wrong refused with a
//! sentence or let go quietly, never a panic: nothing to edit, a part not
//! found, a tool open, odd faces, the assembly or the component gone while a
//! part is edited, the tab to return to closed, an ask that waited too long.

use super::*;
use crate::assembly_panels::InnerRow;
use crate::files::tests::{run, scratch, state};
use cad_core::assembly::HiddenItem;
use cad_protocol::methods::shape::BodyElements;
use std::path::PathBuf;

fn ok(s: &mut AppState, id: &str, args: Value) {
    run(s, id, args).unwrap_or_else(|e| panic!("{id}: {e}"));
}

fn refused(s: &mut AppState, id: &str, args: Value) -> String {
    run(s, id, args).expect_err(id).english()
}

/// Two parts saved (Plate, Block) and an assembly with both in, active.
fn assembled(name: &str) -> (AppState, PathBuf) {
    let dir = scratch(name);
    let mut s = state();
    ok(
        &mut s,
        "file.save",
        json!({ "path": dir.join("Plate.vola") }),
    );
    ok(&mut s, "file.new", Value::Null);
    ok(
        &mut s,
        "file.save",
        json!({ "path": dir.join("Block.vola") }),
    );
    ok(&mut s, "file.new_assembly", Value::Null);
    ok(&mut s, "assembly.insert", json!({ "part": 0 }));
    ok(&mut s, "assembly.insert", json!({ "part": 1 }));
    (s, dir)
}

/// `assembled`'s assembly saved as `Sub`, and a new assembly with `Sub` and
/// `Plate` in it, active.
fn nested(name: &str) -> (AppState, PathBuf) {
    let (mut s, dir) = assembled(name);
    ok(&mut s, "file.save", json!({ "path": dir.join("Sub.vola") }));
    let sub = s.documents.len() - 1;
    ok(&mut s, "file.new_assembly", Value::Null);
    ok(&mut s, "assembly.insert", json!({ "part": sub }));
    ok(&mut s, "assembly.insert", json!({ "part": 0 }));
    (s, dir)
}

fn label(s: &AppState) -> String {
    s.active().unwrap().state.label.clone()
}

fn id_of(s: &AppState, label: &str) -> DocId {
    s.documents
        .iter()
        .find(|d| d.state.label == label)
        .unwrap_or_else(|| panic!("{label} is not open"))
        .id
}

fn show(s: &mut AppState, label: &str) {
    let i = s
        .documents
        .iter()
        .position(|d| d.state.label == label)
        .unwrap();
    s.show_part(i);
}

/// What is drawn around the active document, as the viewport draws it.
fn around(s: &mut AppState) -> Vec<String> {
    s.sync_context();
    s.active()
        .unwrap()
        .scene
        .objects
        .iter()
        .filter(|o| is_context(&o.name))
        .map(|o| o.name.as_str().to_owned())
        .collect()
}

fn context(s: &AppState) -> Option<&InContext> {
    s.active().unwrap().context.as_ref()
}

fn banner_of(s: &AppState) -> Option<(String, String, bool)> {
    banner(s.active().unwrap(), s)
}

/// A part opens in its own tab with the rest of the assembly around it,
/// see-through and never picked, and not itself; Show Assembly takes it
/// away and back; Return goes to the assembly and leaves nothing behind.
#[test]
fn a_part_opens_in_context_and_returns() {
    let (mut s, _) = assembled("ctx-part");
    let asm = label(&s);
    ok(
        &mut s,
        "assembly.edit_in_context",
        json!({ "component": "Block" }),
    );
    assert_eq!(label(&s), "Block");
    assert_eq!(banner_of(&s), Some(("Block".into(), asm.clone(), true)));
    let drawn = around(&mut s);
    assert_eq!(
        drawn,
        [format!("{CONTEXT_PREFIX}Plate")],
        "Plate, never Block"
    );
    let o = s
        .active()
        .unwrap()
        .scene
        .get(&drawn[0].as_str().into())
        .unwrap();
    assert!(o.see_through, "clicks go through it");

    ok(&mut s, "part.show_context", json!({ "on": false }));
    assert!(around(&mut s).is_empty());
    ok(&mut s, "part.show_context", json!({}));
    assert_eq!(around(&mut s).len(), 1, "toggled back on");

    ok(&mut s, "part.return_to_assembly", json!({}));
    assert_eq!(label(&s), asm);
    let block = s.doc(id_of(&s, "Block")).unwrap();
    assert!(block.context.is_none());
    assert!(!block.scene.objects.iter().any(|o| is_context(&o.name)));
    // nothing to return from in the assembly itself
    assert!(refused(&mut s, "part.return_to_assembly", json!({})).contains("not being edited"));
    // and in again: the part's tab open already
    ok(
        &mut s,
        "assembly.edit_in_context",
        json!({ "component": "Block" }),
    );
    assert_eq!(label(&s), "Block");
    assert!(context(&s).is_some());
}

/// What cannot be edited in context is refused with a sentence: a component
/// that is not there, a way inside it that is not there, nothing selected,
/// a tool open, no assembly; and outside it, Return and Show Assembly.
#[test]
fn what_cannot_be_edited_in_context_is_refused() {
    let (mut s, _) = assembled("ctx-refused");
    let gone = refused(
        &mut s,
        "assembly.edit_in_context",
        json!({ "component": "Nothing" }),
    );
    assert!(gone.contains("no longer exists"), "{gone}");
    let gone = refused(
        &mut s,
        "assembly.edit_in_context",
        json!({ "component": "Block", "inner": ["Nothing"] }),
    );
    assert!(gone.contains("no longer exists"), "{gone}");
    ok(&mut s, "selection.clear", Value::Null);
    assert!(run(&mut s, "assembly.edit_in_context", json!({})).is_err());

    // a mate open: the palette's item waits (the mate takes the selection),
    // and the command itself says to finish first
    ok(&mut s, "assembly.mate", Value::Null);
    let asm = label(&s);
    assert!(
        run(
            &mut s,
            "assembly.edit_in_context",
            json!({ "component": "Block" })
        )
        .is_err()
    );
    assert_eq!(
        s.in_context_command("assembly.edit_in_context", &json!({ "component": "Block" })),
        Some(Err(crate::app_state::FINISH_FIRST.into()))
    );
    assert_eq!(label(&s), asm, "nothing opened");
    assert!(
        !s.edits_in_context(&"Block".into()),
        "a double-click is the mate's"
    );
    ok(&mut s, "mate.cancel", Value::Null);
    assert!(s.edits_in_context(&"Block".into()));

    // a part showing: nothing of this applies
    show(&mut s, "Plate");
    assert!(
        run(
            &mut s,
            "assembly.edit_in_context",
            json!({ "component": "Block" })
        )
        .is_err()
    );
    assert!(run(&mut s, "part.return_to_assembly", json!({})).is_err());
    assert!(run(&mut s, "part.show_context", json!({ "on": true })).is_err());
    assert!(context(&s).is_none());

    // nothing open at all
    while let Some(d) = s.documents.first() {
        let doc = d.id.0;
        ok(&mut s, "file.close", json!({ "doc": doc, "force": true }));
    }
    for id in [
        "assembly.edit_in_context",
        "part.return_to_assembly",
        "part.show_context",
    ] {
        assert!(
            run(&mut s, id, json!({ "component": "Block" })).is_err(),
            "{id}"
        );
    }
}

/// Faces that name nothing on the component, or nothing the part has, open
/// the part in context with no feature: a face past the last, Face0, an
/// edge, words, a number, a face on a body the part no longer has (the
/// mock's parts are blank, its components boxes).
#[test]
fn odd_faces_open_the_part_with_no_feature() {
    let (mut s, _) = assembled("ctx-faces");
    for face in [
        json!("Face1"),
        json!("Face0"),
        json!("Face999999"),
        json!("Edge3"),
        json!("Face"),
        json!("Face-1"),
        json!(""),
        json!(42),
        json!(null),
    ] {
        ok(
            &mut s,
            "assembly.edit_in_context",
            json!({ "component": "Block", "face": face }),
        );
        assert_eq!(label(&s), "Block", "{face}");
        assert!(context(&s).is_some(), "{face}");
        assert!(s.active().unwrap().feature_tool.is_none(), "{face}");
        ok(&mut s, "part.return_to_assembly", json!({}));
    }
    // an `inner` that is not a way: as none
    ok(
        &mut s,
        "assembly.edit_in_context",
        json!({ "component": "Block", "inner": 7 }),
    );
    assert_eq!(label(&s), "Block");
}

/// A face as the body it is on and its number there, faces counted one body
/// after another; anything else is no face.
#[test]
fn a_face_of_a_mesh_is_its_body_and_its_number_there() {
    let mut mesh = TessellatedShape::default();
    for (body, faces) in [("a", 3), ("b", 2)] {
        mesh.result.bodies.push(BodyElements {
            body: Some(body.into()),
            faces,
            edges: 0,
            vertices: 0,
        });
    }
    let at = |f: &str| face_on_body(&mesh, f);
    assert_eq!(at("Face1"), Some((0, 1)));
    assert_eq!(at("Face3"), Some((0, 3)));
    assert_eq!(at("Face4"), Some((1, 1)));
    assert_eq!(at("Face5"), Some((1, 2)));
    for none in [
        "Face6",
        "Face0",
        "Face",
        "Face-1",
        "Edge1",
        "",
        "Face4294967295",
    ] {
        assert_eq!(at(none), None, "{none}");
    }
    assert_eq!(face_on_body(&TessellatedShape::default(), "Face1"), None);
}

/// A part not found is refused, and offers neither a double-click nor the
/// menu's Edit in Context, which the other part's row still has.
#[test]
fn a_missing_part_is_refused() {
    let (mut s, dir) = assembled("ctx-missing");
    let asm = dir.join("Asm.vola");
    ok(&mut s, "file.save", json!({ "path": asm }));
    while let Some(d) = s.documents.first() {
        let doc = d.id.0;
        ok(&mut s, "file.close", json!({ "doc": doc, "force": true }));
    }
    std::fs::remove_file(dir.join("Block.vola")).unwrap();
    ok(&mut s, "file.open", json!({ "path": asm }));
    // selected, as a click, a double-click's first and a row's menu select it
    ok(&mut s, "selection.set", json!({ "object": "Block" }));
    let why = refused(
        &mut s,
        "assembly.edit_in_context",
        json!({ "component": "Block" }),
    );
    assert!(why.contains("missing"), "{why}");
    assert!(!s.edits_in_context(&"Block".into()));
    let d = s.active().unwrap();
    let labels = |name: &str| crate::menus::labels(&crate::menus::assembly_row(d, &name.into()));
    assert!(!labels("Block").contains(&"Edit in Context".to_owned()));
    assert!(labels("Plate").contains(&"Edit in Context".to_owned()));
}

/// The assembly closed, or the component edited deleted from it, while its
/// part is edited: the part goes on alone, nothing drawn around it, no
/// banner, Return refused.
#[test]
fn the_part_goes_on_alone_when_the_assembly_or_its_component_goes() {
    let (mut s, _) = assembled("ctx-gone");
    let asm = id_of(&s, &label(&s));
    ok(
        &mut s,
        "assembly.edit_in_context",
        json!({ "component": "Block" }),
    );
    assert_eq!(around(&mut s).len(), 1);
    ok(&mut s, "file.close", json!({ "doc": asm.0, "force": true }));
    show(&mut s, "Block");
    assert!(around(&mut s).is_empty());
    assert!(context(&s).is_none());
    assert!(banner_of(&s).is_none());
    assert!(run(&mut s, "part.return_to_assembly", json!({})).is_err());

    let (mut s, _) = assembled("ctx-deleted");
    let asm = label(&s);
    ok(
        &mut s,
        "assembly.edit_in_context",
        json!({ "component": "Block" }),
    );
    show(&mut s, &asm);
    ok(&mut s, "selection.set", json!({ "object": "Block" }));
    ok(&mut s, "edit.delete", Value::Null);
    show(&mut s, "Block");
    assert!(around(&mut s).is_empty());
    assert!(context(&s).is_none());
}

/// An ask for a part in context is dropped once its assembly or the tab it
/// came from closed, and once it has waited past `OPENING`, so it never
/// takes in a part opened later for something else.
#[test]
fn an_ask_that_cannot_be_answered_is_dropped() {
    let (mut s, _) = assembled("ctx-ask");
    let asm = id_of(&s, &label(&s));
    let block = s
        .active()
        .unwrap()
        .state
        .assembly
        .as_ref()
        .unwrap()
        .component(&"Block".into())
        .unwrap()
        .part
        .clone();
    let ask = |assembly: DocId, back: DocId, asked: Instant| Pending {
        assembly,
        at: Spot {
            component: "Block".into(),
            inside: vec![],
        },
        back,
        back_at: None,
        part: block.clone(),
        camera: Camera::default(),
        face: None,
        asked,
        replaces: None,
    };
    for (assembly, back) in [(DocId(9999), asm), (asm, DocId(9999))] {
        s.context_pending = Some(ask(assembly, back, Instant::now()));
        s.context_tick();
        assert!(s.context_pending.is_none());
    }
    if let Some(long_ago) = Instant::now().checked_sub(OPENING + Duration::from_secs(1)) {
        s.context_pending = Some(ask(asm, asm, long_ago));
        s.context_tick();
        assert!(s.context_pending.is_none());
    }
    assert!(
        s.documents.iter().all(|d| d.context.is_none()),
        "nothing taken in"
    );
}

/// A sub-assembly opens in its own tab with the rest of the assembly around
/// it, which the assembly's own drawing each frame keeps.
#[test]
fn a_sub_assembly_opens_in_its_tab_in_context() {
    let (mut s, _) = nested("ctx-sub");
    let top = label(&s);
    let d = s.active().unwrap();
    let menu = crate::menus::labels(&crate::menus::assembly_row(d, &"Sub".into()));
    assert!(menu.contains(&"Edit in Context".to_owned()), "{menu:?}");
    assert!(s.edits_in_context(&"Sub".into()));

    ok(
        &mut s,
        "assembly.edit_in_context",
        json!({ "component": "Sub" }),
    );
    assert_eq!(label(&s), "Sub");
    assert!(s.active().unwrap().state.assembly.is_some());
    assert_eq!(banner_of(&s), Some(("Sub".into(), top.clone(), true)));
    let want = vec![format!("{CONTEXT_PREFIX}Plate")];
    assert_eq!(around(&mut s), want);
    crate::assembly_state::sync_scene(s.active_mut().unwrap());
    let kept: Vec<String> = s
        .active()
        .unwrap()
        .scene
        .objects
        .iter()
        .filter(|o| is_context(&o.name))
        .map(|o| o.name.as_str().to_owned())
        .collect();
    assert_eq!(kept, want, "the assembly's own drawing keeps it");
    ok(&mut s, "part.return_to_assembly", json!({}));
    assert_eq!(label(&s), top);
}

/// A part inside a sub-assembly opens with the whole assembly around it, the
/// way named on the banner, by its component and way, by its row picked, or
/// by a face of the sub-assembly (its part, or the sub-assembly itself where
/// the mesh cannot tell its parts apart, as the mock's cannot).
#[test]
fn a_part_inside_a_sub_assembly_opens_in_context() {
    let (mut s, _) = nested("ctx-inner");
    let top = label(&s);
    let way = format!("{top} › Sub<1>");
    ok(
        &mut s,
        "assembly.edit_in_context",
        json!({ "component": "Sub", "inner": ["Block"] }),
    );
    assert_eq!(label(&s), "Block");
    assert_eq!(banner_of(&s).unwrap().1, way);
    let drawn = around(&mut s);
    assert!(
        drawn.contains(&format!("{CONTEXT_PREFIX}Plate")),
        "{drawn:?}"
    );
    // Sub only without Block in it: drawn hiding it, or not at all
    let sub: ObjectName = format!("{CONTEXT_PREFIX}Sub").as_str().into();
    if s.active().unwrap().scene.get(&sub).is_some() {
        assert!(s.active().unwrap().scene.hides_in(&sub));
    }
    ok(&mut s, "part.return_to_assembly", json!({}));
    assert_eq!(label(&s), top);

    // its row picked in the tree
    ok(&mut s, "tree.toggle", json!({ "object": "Sub" }));
    let item = HiddenItem {
        path: vec!["Block".into()],
        body: None,
    };
    ok(
        &mut s,
        "assembly.pick_inner",
        json!({ "component": "Sub", "item": item }),
    );
    ok(&mut s, "assembly.edit_in_context", json!({}));
    assert_eq!(label(&s), "Block");
    assert_eq!(banner_of(&s).unwrap().1, way);
    ok(&mut s, "part.return_to_assembly", json!({}));

    // a face of it
    for face in ["Face1", "Face2", "Face999"] {
        ok(
            &mut s,
            "assembly.edit_in_context",
            json!({ "component": "Sub", "face": face }),
        );
        assert!(context(&s).is_some(), "{face}");
        assert!(
            ["Sub", "Plate", "Block"].contains(&label(&s).as_str()),
            "{face}"
        );
        ok(&mut s, "part.return_to_assembly", json!({}));
        assert_eq!(label(&s), top);
    }

    // the row's menu offers it, not for a part not found
    let row = InnerRow {
        top: "Sub".into(),
        part: PartLink::default(),
        item: item.clone(),
        hidden_itself: false,
    };
    let d = s.active().unwrap();
    let has = |row: &InnerRow| {
        crate::menus::labels(&crate::menus::inner_row(d, row, false, false))
            .contains(&"Edit in Context".to_owned())
    };
    assert!(has(&row));
    let mut missing = row.clone();
    missing.part.missing = true;
    assert!(!has(&missing));
}

/// From a sub-assembly edited in context, its part opens in the same
/// assembly, drawn whole around it, and Return goes back to the
/// sub-assembly, still in context, then to the top; with the sub-assembly's
/// tab closed meanwhile, Return goes to the top.
#[test]
fn a_part_entered_from_a_sub_assembly_in_context_returns_to_it() {
    let (mut s, _) = nested("ctx-chain");
    let top = label(&s);
    let top_id = id_of(&s, &top);
    ok(
        &mut s,
        "assembly.edit_in_context",
        json!({ "component": "Sub" }),
    );
    let sub_id = id_of(&s, "Sub");
    ok(
        &mut s,
        "assembly.edit_in_context",
        json!({ "component": "Block" }),
    );
    assert_eq!(label(&s), "Block");
    let c = context(&s).unwrap();
    assert_eq!(c.assembly, top_id, "the whole assembly around it");
    assert_eq!(c.back, sub_id);
    assert_eq!(
        c.at,
        Spot {
            component: "Sub".into(),
            inside: vec!["Block".into()],
        }
    );
    assert_eq!(banner_of(&s).unwrap().1, format!("{top} › Sub<1>"));
    ok(&mut s, "part.return_to_assembly", json!({}));
    assert_eq!(label(&s), "Sub");
    assert!(context(&s).is_some(), "still in context");
    ok(&mut s, "part.return_to_assembly", json!({}));
    assert_eq!(label(&s), top);

    ok(
        &mut s,
        "assembly.edit_in_context",
        json!({ "component": "Sub" }),
    );
    ok(
        &mut s,
        "assembly.edit_in_context",
        json!({ "component": "Block" }),
    );
    ok(
        &mut s,
        "file.close",
        json!({ "doc": sub_id.0, "force": true }),
    );
    show(&mut s, "Block");
    ok(&mut s, "part.return_to_assembly", json!({}));
    assert_eq!(label(&s), top);
}

/// The banner names the way as far as it is still there: a component gone,
/// the assembly alone; a way inside gone, as far as it goes.
#[test]
fn the_banner_names_the_way_as_far_as_it_is_there() {
    let (s, _) = nested("ctx-within");
    let top = label(&s);
    let a = s.active().unwrap().state.assembly.as_ref().unwrap();
    let spot = |component: &str, inside: &[&str]| Spot {
        component: component.into(),
        inside: inside.iter().map(|n| (*n).into()).collect(),
    };
    assert_eq!(spot("Sub", &[]).within(a, &top), top);
    assert_eq!(
        spot("Sub", &["Block"]).within(a, &top),
        format!("{top} › Sub<1>")
    );
    assert_eq!(
        spot("Sub", &["Gone", "Deeper"]).within(a, &top),
        format!("{top} › Sub<1>")
    );
    assert_eq!(spot("Gone", &["Block"]).within(a, &top), top);
    assert!(spot("Sub", &["Block"]).link(a).is_some());
    assert!(spot("Sub", &["Gone"]).link(a).is_none());
    assert!(
        spot("Plate", &["Block"]).link(a).is_none(),
        "a part has no inside"
    );
}

/// The camera carried into a turned frame and back keeps the picture: what
/// it looks at, the way it looks and which way is up on the screen, from a
/// standard view too and straight down; an orbit straight after keeps the
/// tilt rather than standing the view up with a jump.
#[test]
fn the_camera_carried_across_keeps_the_picture() {
    use glam::{DQuat, DVec3};
    let frames = [
        Placement::IDENTITY,
        Placement::new(
            DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2),
            DVec3::new(150.0, -20.0, 0.0),
        ),
        Placement::new(DQuat::from_rotation_x(0.7), DVec3::new(0.0, 10.0, 5.0)),
        Placement::new(
            DQuat::from_euler(glam::EulerRot::XYZ, 0.3, -1.1, 2.0),
            DVec3::new(-40.0, 7.0, 90.0),
        ),
    ];
    let mut cameras = vec![Camera::default()];
    let mut top = Camera::default();
    top.set_view(cad_render::camera::StandardView::Top);
    cameras.push(top);
    let mut tilted = Camera::default();
    tilted.target = DVec3::new(12.0, -3.0, 40.0);
    tilted.yaw = 2.2;
    tilted.pitch = -0.4;
    cameras.push(tilted);
    let near = |a: DVec3, b: DVec3| a.distance(b) < 1e-6;
    for (i, frame) in frames.iter().enumerate() {
        let inv = frame.inverse();
        for (j, camera) in cameras.iter().enumerate() {
            let out = carried(camera, &inv);
            let what = format!("frame {i}, camera {j}");
            assert!(
                out.yaw.is_finite() && out.pitch.is_finite() && out.roll.is_finite(),
                "{what}"
            );
            assert!(near(out.target, inv.point(camera.target)), "{what}");
            assert!(
                near(out.direction(), inv.vector(camera.direction())),
                "{what}"
            );
            assert!(
                near(out.basis().1, inv.vector(camera.basis().1)),
                "{what}: up"
            );
            // (straight down or up an orbit draws the pitch back to its
            // limit, whatever the frame)
            if out.pitch.abs() < 1.5 {
                let mut orbited = out;
                orbited.orbit(0.0, 0.0);
                assert!(
                    near(orbited.basis().1, out.basis().1),
                    "{what}: the first orbit"
                );
            }
            let back = carried(&out, frame);
            assert!(near(back.target, camera.target), "{what}: back");
            assert!(near(back.direction(), camera.direction()), "{what}: back");
            assert!(near(back.basis().1, camera.basis().1), "{what}: back, up");
        }
    }
}
