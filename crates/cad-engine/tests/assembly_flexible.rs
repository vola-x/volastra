//! Flexible sub-assemblies through the protocol: what the sub-assembly's own
//! mates leave loose moves in the assembly using it, each use apart from the
//! others and from the sub-assembly's own file, and everything that reads a use
//! reads it as it stands.

mod common;

use cad_core::assembly::Placement;
use cad_core::ids::DocId;
use cad_engine::Engine;
use common::flows::{begin, commit};
use common::*;
use glam::{DQuat, DVec3};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// A box up from the origin and away from X, saved: hinged on X at its foot, it
/// opens upwards.
fn boxed(e: &mut Engine, dir: &Path, label: &str, size: [f64; 3]) -> PathBuf {
    let doc = part(e, label);
    boss(e, doc, 0.0, -size[1], size[0], size[1], size[2]);
    saved(e, doc, &dir.join(format!("{label}.vola")))
}

fn saved(e: &mut Engine, doc: DocId, file: &Path) -> PathBuf {
    call(e, "doc.save", json!({"doc": doc, "path": file}));
    file.to_owned()
}

fn opened(e: &mut Engine, file: &Path) -> (DocId, Value) {
    let info = call(e, "doc.open", json!({"path": file}));
    let doc = serde_json::from_value(info["id"].clone()).unwrap();
    let t = tree(e, doc);
    (doc, t)
}

fn assembly(e: &mut Engine, label: &str) -> DocId {
    let v = call(e, "doc.new", json!({"label": label, "assembly": true}));
    serde_json::from_value(v["id"].clone()).unwrap()
}

/// Open by `degrees` about X, then moved `x` along it.
fn turned(x: f64, degrees: f64) -> Value {
    let a = -degrees.to_radians() / 2.0;
    json!({"translation": [x, 0.0, 0.0], "rotation": [a.sin(), 0.0, 0.0, a.cos()]})
}

fn insert(e: &mut Engine, doc: DocId, file: &Path, x: f64) -> String {
    let p = json!({"doc": doc, "source": {"path": file}, "placement": turned(x, 0.0)});
    let r = call(e, "assembly.insert", p);
    r["made"].as_str().unwrap().to_owned()
}

fn comp<'a>(t: &'a Value, name: &str) -> &'a Value {
    let all = t["assembly"]["components"].as_array().unwrap();
    let found = all.iter().find(|c| c["name"] == name);
    found.unwrap_or_else(|| panic!("no {name} in {t}"))
}

fn inner<'a>(c: &'a Value, label: &str) -> &'a Value {
    let sub = c["sub"].as_array().expect("a sub-assembly");
    let found = sub.iter().find(|i| i["label"] == label);
    found.unwrap_or_else(|| panic!("no {label} in {c}"))
}

/// How far open something is about X, as -180° to 180°.
fn angle(placed: &Value) -> f64 {
    let q = &placed["placement"]["rotation"];
    let (x, w) = (q[0].as_f64().unwrap(), q[3].as_f64().unwrap());
    let a = -2.0 * x.atan2(w).to_degrees();
    a - (a / 360.0).round() * 360.0
}

fn lid_of(t: &Value, case: &str) -> f64 {
    angle(inner(comp(t, case), "Lid"))
}

#[track_caller]
fn near(got: f64, want: f64) {
    assert!((got - want).abs() < 1e-4, "{got}, not {want}");
}

/// A mate of `kind` between two datums or elements, `(component, element)`; its
/// name.
fn mate(e: &mut Engine, doc: DocId, kind: &str, on: [(&str, &str); 2], more: Value) -> String {
    let side = |(component, element): (&str, &str)| match element.strip_prefix('@') {
        Some(datum) => json!({"component": component, "datum": datum}),
        None => json!({"component": component, "element": element}),
    };
    let mut spec = json!({"kind": kind, "first": side(on[0]), "second": side(on[1])});
    if let Value::Object(more) = more {
        spec.as_object_mut().unwrap().extend(more);
    }
    let r = call(
        e,
        "assembly.mate_create",
        mate_params(json!({"doc": doc, "spec": spec})),
    );
    r["made"].as_str().unwrap().to_owned()
}

/// `turning` hinged on `on` about its X axis.
fn hinge(e: &mut Engine, doc: DocId, turning: &str, on: &str) {
    for datum in ["@x_axis", "@right_plane"] {
        mate(
            e,
            doc,
            "coincident",
            [(turning, datum), (on, datum)],
            json!({}),
        );
    }
}

/// How far a lid opens.
fn limit(e: &mut Engine, doc: DocId, lid: &str, on: &str, limits: Value) -> String {
    mate(
        e,
        doc,
        "angle",
        [(lid, "@top_plane"), (on, "@top_plane")],
        json!({"value": 35.0, "limits": limits}),
    )
}

/// A box with a lid hinged on it, open at 35° of its 0° to 90°, open in an
/// engine of its own as the app runs it; and its parts' files.
struct Case {
    dir: PathBuf,
    own: Engine,
    doc: DocId,
    file: PathBuf,
    plate: PathBuf,
    lid_file: PathBuf,
    base: String,
    lid: String,
    opens: String,
}

const APART: u32 = 100_000;

fn case(name: &str) -> Case {
    let dir = scratch(name);
    let mut parts = Engine::new(0);
    let base = boxed(&mut parts, &dir, "Base", [40.0, 40.0, 10.0]);
    let lid_file = boxed(&mut parts, &dir, "Lid", [40.0, 40.0, 4.0]);
    let plate = boxed(&mut parts, &dir, "Plate", [20.0, 20.0, 2.0]);
    let mut own = Engine::new(APART);
    let doc = assembly(&mut own, "Case");
    let base = insert(&mut own, doc, &base, 0.0);
    let lid = insert(&mut own, doc, &lid_file, 0.0);
    hinge(&mut own, doc, &lid, &base);
    let opens = limit(
        &mut own,
        doc,
        &lid,
        &base,
        json!({"least": 0.0, "most": 90.0}),
    );
    let file = saved(&mut own, doc, &dir.join("Case.vola"));
    Case {
        dir,
        own,
        doc,
        file,
        plate,
        lid_file,
        base,
        lid,
        opens,
    }
}

impl Case {
    /// Its lid's limits changed in its own tab, not saved.
    fn relimit(&mut self, limits: Value) {
        let (lid, base) = (self.lid.clone(), self.base.clone());
        let spec = json!({
            "kind": "angle", "limits": limits,
            "first": {"component": lid, "datum": "top_plane"},
            "second": {"component": base, "datum": "top_plane"},
        });
        let p = json!({"doc": self.doc, "mate": self.opens, "spec": spec});
        call(&mut self.own, "assembly.mate_update", mate_params(p));
    }

    /// What it is now handed to `asm`, which uses it, as the app hands it over.
    fn follow(&mut self, e: &mut Engine, asm: DocId) -> Value {
        let held = call(
            e,
            "assembly.part_held",
            json!({"doc": asm, "path": self.file}),
        );
        let asked = json!({"doc": self.doc, "have": held["versions"],
            "joints": held["flexible"] == true});
        let (result, sent) = self.own.handle("part.result", asked).unwrap();
        e.handle_with(
            "assembly.part_result",
            json!({"doc": asm, "result": result}),
            sent.into_iter().map(|(_, b)| b).collect(),
        )
        .unwrap();
        call(e, "assembly.update", json!({"doc": asm}))["tree"].clone()
    }
}

fn set_flexible(e: &mut Engine, doc: DocId, uses: &[&str], flexible: bool) -> Value {
    let p = json!({"doc": doc, "components": uses, "flexible": flexible});
    call(e, "assembly.set_flexible", p)["tree"].clone()
}

/// What is at `within` in `component` dragged to `to`.
fn drag(e: &mut Engine, doc: DocId, component: &str, within: &[&str], to: Value) -> Value {
    let p = json!({"doc": doc, "component": component, "within": within, "placement": to});
    call(e, "assembly.move", p)["tree"].clone()
}

fn undo(e: &mut Engine, doc: DocId) -> Value {
    call(e, "doc.undo", json!({"doc": doc}));
    tree(e, doc)
}

fn box_of(e: &mut Engine, doc: DocId, component: &str) -> [[f64; 3]; 2] {
    flows::bounds(&flows::shape(e, doc, component, "result"))
}

/// The text a file keeps an assembly's objects as.
fn kept_in(file: &Path) -> String {
    let entries = cad_files::every_entry(&std::fs::read(file).unwrap()).unwrap();
    entries
        .values()
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        .collect()
}

/// Two uses side by side, both flexible.
fn two(c: &Case, e: &mut Engine) -> (DocId, String, String) {
    let top = assembly(e, "Top");
    let (a, b) = (insert(e, top, &c.file, 0.0), insert(e, top, &c.file, 100.0));
    set_flexible(e, top, &[&a, &b], true);
    (top, a, b)
}

#[test]
fn two_uses_stand_apart_each_within_the_limits() {
    let c = case("flex-two");
    let was = std::fs::read(&c.file).unwrap();
    let mut e = Engine::new(APART * 2);
    let (top, a, b) = two(&c, &mut e);
    let t = tree(&mut e, top);
    assert_eq!(comp(&t, &a)["part"]["flexible"], json!(a));
    near(lid_of(&t, &a), 35.0);
    let before = box_of(&mut e, top, &a);

    // past its end: there it stops, and the other does not move
    let t = drag(&mut e, top, &a, &[&c.lid], turned(0.0, 120.0));
    near(lid_of(&t, &a), 90.0);
    near(lid_of(&t, &b), 35.0);
    let t = drag(&mut e, top, &b, &[&c.lid], turned(100.0, -40.0));
    near(lid_of(&t, &a), 90.0);
    near(lid_of(&t, &b), 0.0);
    near(angle(inner(comp(&t, &b), "Base")), 0.0);
    // each drawn, measured and exported as it stands
    let (up, flat) = (box_of(&mut e, top, &a), box_of(&mut e, top, &b));
    assert!(up[1][2] > before[1][2] + 1.0, "{before:?} then {up:?}");
    near(up[1][2], 40.0);
    near(flat[1][2], 10.0);
    // one undo step a drag
    let t = undo(&mut e, top);
    near(lid_of(&t, &b), 35.0);
    near(lid_of(&t, &a), 90.0);
    let t = undo(&mut e, top);
    near(lid_of(&t, &a), 35.0);

    assert_eq!(std::fs::read(&c.file).unwrap(), was, "its own file");
}

#[test]
fn saved_and_opened_each_use_stands_as_it_was_left() {
    let c = case("flex-saved");
    let mut e = Engine::new(APART * 2);
    let (top, a, b) = two(&c, &mut e);
    drag(&mut e, top, &a, &[&c.lid], turned(0.0, 72.0));
    drag(&mut e, top, &b, &[&c.lid], turned(100.0, 10.0));
    let boxes = [box_of(&mut e, top, &a), box_of(&mut e, top, &b)];
    let file = saved(&mut e, top, &c.dir.join("Top.vola"));

    let mut e = Engine::new(APART * 3);
    let (top, t) = opened(&mut e, &file);
    near(lid_of(&t, &a), 72.0);
    near(lid_of(&t, &b), 10.0);
    assert_eq!(t["modified"], false, "opening is no change");
    for (name, want) in [(&a, boxes[0]), (&b, boxes[1])] {
        let got = box_of(&mut e, top, name);
        let same = got.iter().flatten().zip(want.iter().flatten());
        same.for_each(|(x, y)| near(*x, *y));
    }
}

/// Make Rigid is one step back to how the sub-assembly's own file has it, and
/// leaves the file with nothing of its having been flexible.
#[test]
fn made_rigid_a_use_is_as_its_sub_assembly_has_it() {
    let c = case("flex-rigid");
    let mut e = Engine::new(APART * 2);
    let top = assembly(&mut e, "Top");
    let a = insert(&mut e, top, &c.file, 0.0);
    let before = saved(&mut e, top, &c.dir.join("Before.vola"));
    for word in ["flexible", "\"kept\"", "seats"] {
        assert!(!kept_in(&before).contains(word), "{word}");
    }

    set_flexible(&mut e, top, &[&a], true);
    drag(&mut e, top, &a, &[&c.lid], turned(0.0, 72.0));
    let flexible = saved(&mut e, top, &c.dir.join("Flexible.vola"));
    assert!(kept_in(&flexible).contains("\"kept\""));
    let t = set_flexible(&mut e, top, &[&a], false);
    assert!(comp(&t, &a)["part"].get("flexible").is_none());
    near(lid_of(&t, &a), 35.0);
    let rigid = saved(&mut e, top, &c.dir.join("Rigid.vola"));
    for word in ["flexible", "\"kept\"", "seats"] {
        assert!(!kept_in(&rigid).contains(word), "{word}");
    }

    let t = undo(&mut e, top);
    near(lid_of(&t, &a), 72.0);
    let t = undo(&mut e, top);
    near(lid_of(&t, &a), 35.0);
    // and drags again after
    let t = drag(&mut e, top, &a, &[&c.lid], turned(0.0, 50.0));
    near(lid_of(&t, &a), 50.0);
}

#[test]
fn a_mate_of_the_assemblys_on_a_part_inside_follows_it() {
    let c = case("flex-mated");
    let mut e = Engine::new(APART * 2);
    let top = assembly(&mut e, "Top");
    let a = insert(&mut e, top, &c.file, 0.0);
    set_flexible(&mut e, top, &[&a], true);
    let plate = insert(&mut e, top, &c.plate, 100.0);
    let top_of_lid = find(&mut e, top, &a, "Face", |v| {
        v["normal"][2].as_f64().is_some_and(|z| z > 0.99)
            && v["origin"][2]
                .as_f64()
                .is_some_and(|z| (z - 4.0).abs() < 1e-9)
    });
    let refs = json!([{"component": a, "element": top_of_lid}]);
    let r = call(
        &mut e,
        "assembly.entities",
        json!({"doc": top, "refs": refs}),
    );
    assert_eq!(r["within"]["0"], json!([c.lid]), "in the lid's own frame");
    mate(
        &mut e,
        top,
        "coincident",
        [(&plate, "@top_plane"), (&a, &top_of_lid)],
        json!({}),
    );
    let t = tree(&mut e, top);
    near(lid_of(&t, &a), 35.0);
    let leans = |t: &Value| angle(comp(t, &plate)).abs();
    near(leans(&t), 35.0);
    let t = drag(&mut e, top, &a, &[&c.lid], turned(0.0, 80.0));
    near(lid_of(&t, &a), 80.0);
    near(leans(&t), 80.0);
    assert_eq!(t["assembly"]["mates"][0]["status"]["state"], "ok");
    // the use taken elsewhere takes both along
    call(
        &mut e,
        "assembly.fix",
        json!({"doc": top, "components": [a], "fixed": false}),
    );
    let t = drag(&mut e, top, &a, &[], turned(300.0, 0.0));
    near(
        comp(&t, &a)["placement"]["translation"][0]
            .as_f64()
            .unwrap(),
        300.0,
    );
    near(lid_of(&t, &a), 80.0);
    near(leans(&t), 80.0);
}

/// The sub-assembly changed in its own tab: limits that leave out where a use
/// has the lid take it to the nearer of them, and what a use keeps applies to
/// the components still there.
#[test]
fn a_use_follows_its_sub_assembly() {
    let mut c = case("flex-follows");
    let mut e = Engine::new(APART * 2);
    let (top, a, b) = two(&c, &mut e);
    drag(&mut e, top, &a, &[&c.lid], turned(0.0, 60.0));
    drag(&mut e, top, &b, &[&c.lid], turned(100.0, 10.0));

    c.relimit(json!({"least": 0.0, "most": 45.0}));
    let t = c.follow(&mut e, top);
    near(lid_of(&t, &a), 45.0);
    near(lid_of(&t, &b), 10.0);
    // a minimum alone that rises past both: to it, and not a turn on
    c.relimit(json!({"least": 100.0}));
    let t = c.follow(&mut e, top);
    near(lid_of(&t, &a), 100.0);
    near(lid_of(&t, &b), 100.0);
    let t = drag(&mut e, top, &b, &[&c.lid], turned(100.0, 150.0));
    near(lid_of(&t, &b), 150.0);

    // one more in it, and then its lid gone
    let plate = c.plate.clone();
    insert(&mut c.own, c.doc, &plate, 60.0);
    let t = c.follow(&mut e, top);
    assert_eq!(comp(&t, &a)["sub"].as_array().unwrap().len(), 3);
    near(lid_of(&t, &a), 100.0);
    near(lid_of(&t, &b), 150.0);
    let p = json!({"doc": c.doc, "object": c.lid});
    call(&mut c.own, "object.delete", p);
    let t = c.follow(&mut e, top);
    assert_eq!(comp(&t, &a)["sub"].as_array().unwrap().len(), 2);
    // the plate is still loose; and a use can always be made rigid
    let t = set_flexible(&mut e, top, &[&a, &b], false);
    assert!(comp(&t, &b)["part"].get("flexible").is_none());
}

/// The same with the assembly closed as its sub-assembly changes.
#[test]
fn a_minimum_that_rose_while_it_was_closed_takes_the_lid_along() {
    let mut c = case("flex-closed");
    let mut e = Engine::new(APART * 2);
    let (top, a, b) = two(&c, &mut e);
    drag(&mut e, top, &a, &[&c.lid], turned(0.0, 60.0));
    drag(&mut e, top, &b, &[&c.lid], turned(100.0, 10.0));
    // not fixed: nor does it turn over to meet its lid half way
    let file = saved(&mut e, top, &c.dir.join("Top.vola"));
    c.relimit(json!({"least": 100.0}));
    let doc = c.doc;
    call(&mut c.own, "doc.save", json!({"doc": doc}));

    let mut e = Engine::new(APART * 3);
    let (_, t) = opened(&mut e, &file);
    for (name, x) in [(&a, 0.0), (&b, 100.0)] {
        near(lid_of(&t, name), 100.0);
        near(angle(comp(&t, name)), 0.0);
        let at = &comp(&t, name)["placement"]["translation"];
        near(at[0].as_f64().unwrap(), x);
    }
}

/// A sub-assembly inside a flexible one is one piece there, unless it is
/// flexible in the file it is in.
#[test]
fn one_inside_another_moves_where_each_level_is_flexible() {
    let c = case("flex-nested");
    let mut mid = Engine::new(APART * 2);
    let outer = assembly(&mut mid, "Outer");
    let first = insert(&mut mid, outer, &c.file, 0.0);
    set_flexible(&mut mid, outer, &[&first], true);
    drag(&mut mid, outer, &first, &[&c.lid], turned(0.0, 20.0));
    let flexible = saved(&mut mid, outer, &c.dir.join("Outer.vola"));

    let mut e = Engine::new(APART * 3);
    let top = assembly(&mut e, "Top");
    let a = insert(&mut e, top, &flexible, 0.0);
    let b = insert(&mut e, top, &flexible, 100.0);
    let lid = |t: &Value, name: &str| angle(inner(inner(comp(t, name), "Case"), "Lid"));
    let t = set_flexible(&mut e, top, &[&a], true);
    near(lid(&t, &a), 20.0);
    let t = drag(&mut e, top, &a, &[&first, &c.lid], turned(0.0, 200.0));
    near(lid(&t, &a), 90.0);
    near(lid(&t, &b), 20.0);
    let file = saved(&mut e, top, &c.dir.join("Top.vola"));
    let mut again = Engine::new(APART * 4);
    let (_, t) = opened(&mut again, &file);
    near(lid(&t, &a), 90.0);

    // taken apart, the one inside keeps its lid where the use had it
    let p = json!({"doc": top, "component": a});
    let r = call(&mut e, "assembly.dissolve_sub", p);
    let case = r["made"].as_str().unwrap().to_owned();
    let t = tree(&mut e, top);
    near(lid_of(&t, &case), 90.0);
    assert_eq!(comp(&t, &case)["part"]["flexible"], json!(case));
    let t = drag(&mut e, top, &case, &[&c.lid], turned(0.0, 30.0));
    near(lid_of(&t, &case), 30.0);

    // rigid there: one piece, with nothing else in it to move
    set_flexible(&mut mid, outer, &[&first], false);
    let rigid = saved(&mut mid, outer, &c.dir.join("Stiff.vola"));
    let s = insert(&mut e, top, &rigid, 200.0);
    let t = tree(&mut e, top);
    let link = &t["assembly"]["parts"][rigid.display().to_string()];
    assert!(link.get("moves").is_none(), "{link}");
    let refusal = refused(
        &mut e,
        "assembly.set_flexible",
        json!({"doc": top, "components": [s], "flexible": true}),
    );
    assert!(refusal.contains("Nothing inside it can move"), "{refusal}");
}

/// Two parts with nothing fixed between them: `hinged`, or locked together.
fn pair(c: &Case, label: &str, hinged: bool) -> (PathBuf, String, String) {
    let mut e = Engine::new(APART * 5);
    let doc = assembly(&mut e, label);
    let first = insert(&mut e, doc, &c.plate, 0.0);
    let p = json!({"doc": doc, "components": [first], "fixed": false});
    call(&mut e, "assembly.fix", p);
    let second = insert(&mut e, doc, &c.lid_file, 0.0);
    match hinged {
        true => hinge(&mut e, doc, &second, &first),
        false => {
            mate(
                &mut e,
                doc,
                "lock",
                [(&second, ""), (&first, "")],
                json!({}),
            );
        }
    }
    let file = saved(&mut e, doc, &c.dir.join(format!("{label}.vola")));
    (file, first, second)
}

/// Nothing fixed inside: one part goes with the use, and any other turns
/// against it, with no limits as far round as it is taken.
#[test]
fn with_nothing_fixed_inside_one_part_stands_for_the_use() {
    let c = case("flex-loose");
    let (file, first, second) = pair(&c, "Loose", true);
    let mut e = Engine::new(APART * 2);
    let top = assembly(&mut e, "Top");
    let a = insert(&mut e, top, &file, 0.0);
    let linked = |t: &Value| t["assembly"]["parts"][file.display().to_string()].clone();
    let t = tree(&mut e, top);
    assert_eq!(linked(&t)["moves"], true);
    let t = set_flexible(&mut e, top, &[&a], true);
    let key = format!("{}#~{a}", file.display());
    let movers = &t["assembly"]["parts"][&key]["joints"]["movers"];
    assert_eq!(movers, &json!([second]), "all but {first}");
    let turn = |t: &Value| angle(inner(comp(t, &a), "Lid"));
    let mut t = Value::Null;
    for k in 1..=12 {
        let to = turned(0.0, 40.0 * f64::from(k));
        t = drag(&mut e, top, &a, &[&second], to);
        let want = 40.0 * f64::from(k);
        near(turn(&t), want - (want / 360.0).round() * 360.0);
    }
    near(angle(inner(comp(&t, &a), "Plate")), 0.0);
    let file = saved(&mut e, top, &c.dir.join("Top.vola"));
    let mut again = Engine::new(APART * 3);
    let (_, t) = opened(&mut again, &file);
    near(turn(&t), 120.0);
}

/// Parts held to each other go six ways together with nothing fixed: that is
/// no movement inside, and so are none a firm sub-assembly's.
#[test]
fn parts_locked_together_cannot_be_made_flexible() {
    let c = case("flex-locked");
    let (file, ..) = pair(&c, "Locked", false);
    let mut e = Engine::new(APART * 2);
    let top = assembly(&mut e, "Top");
    let a = insert(&mut e, top, &file, 0.0);
    let t = tree(&mut e, top);
    let link = &t["assembly"]["parts"][file.display().to_string()];
    assert!(link.get("moves").is_none(), "{link}");
    let refusal = refused(
        &mut e,
        "assembly.set_flexible",
        json!({"doc": top, "components": [a], "flexible": true}),
    );
    assert!(refusal.contains("Nothing inside it can move"), "{refusal}");
}

/// A use of a sub-assembly with configurations: as another of them its lid
/// stays where it is, or goes to the nearer of that one's limits.
#[test]
fn a_flexible_use_changes_its_configuration() {
    let mut c = case("flex-configurations");
    let doc = c.doc;
    call(
        &mut c.own,
        "variable.set",
        json!({"doc": doc, "name": "open", "expression": "90"}),
    );
    c.relimit(json!({"least": 0.0, "most": [90.0, "=open"]}));
    let t = call(
        &mut c.own,
        "configuration.add",
        json!({"doc": doc, "name": "Narrow"}),
    );
    let ids: Vec<u64> = (t["assembly"]["configurations"].as_array().unwrap().iter())
        .map(|c| c["id"].as_u64().unwrap())
        .collect();
    call(
        &mut c.own,
        "configuration.set_value",
        json!({"doc": doc, "id": ids[1], "variable": "open", "expression": "45"}),
    );
    call(
        &mut c.own,
        "configuration.show",
        json!({"doc": doc, "id": ids[0]}),
    );
    call(&mut c.own, "doc.save", json!({"doc": doc}));

    let mut e = Engine::new(APART * 2);
    let (top, a, b) = two(&c, &mut e);
    drag(&mut e, top, &a, &[&c.lid], turned(0.0, 80.0));
    drag(&mut e, top, &b, &[&c.lid], turned(100.0, 30.0));
    let used = |e: &mut Engine, id: Option<u64>| {
        let p = json!({"doc": top, "components": [a, b], "configuration": id});
        call(e, "configuration.set_use", p)
    };
    let t = used(&mut e, Some(ids[1]));
    near(lid_of(&t, &a), 45.0);
    near(lid_of(&t, &b), 30.0);
    let t = drag(&mut e, top, &b, &[&c.lid], turned(100.0, 80.0));
    near(lid_of(&t, &b), 45.0);
    let t = used(&mut e, None);
    near(lid_of(&t, &b), 45.0);
    let t = drag(&mut e, top, &b, &[&c.lid], turned(100.0, 80.0));
    near(lid_of(&t, &b), 80.0);

    // the assembly's own configurations: each says which it uses, and the
    // lid is where it is in all of them
    let t = call(
        &mut e,
        "configuration.add",
        json!({"doc": top, "name": "Shut"}),
    );
    let own: Vec<u64> = (t["assembly"]["configurations"].as_array().unwrap().iter())
        .map(|c| c["id"].as_u64().unwrap())
        .collect();
    let t = used(&mut e, Some(ids[1]));
    near(lid_of(&t, &b), 45.0);
    let t = call(
        &mut e,
        "configuration.show",
        json!({"doc": top, "id": own[0]}),
    );
    near(lid_of(&t, &b), 45.0);
    let t = drag(&mut e, top, &b, &[&c.lid], turned(100.0, 80.0));
    near(lid_of(&t, &b), 80.0);
}

/// A pattern's copies of a flexible use have their insides as it has.
#[test]
fn a_patterns_copies_stand_as_their_seed() {
    let c = case("flex-pattern");
    let mut e = Engine::new(APART * 2);
    let top = assembly(&mut e, "Top");
    let a = insert(&mut e, top, &c.file, 0.0);
    let own = tree(&mut e, top)["assembly"]["name"].clone();
    let r = call(
        &mut e,
        "assembly.pattern",
        json!({"doc": top, "seeds": [a],
               "how": {"kind": "linear", "spacing": 60.0, "count": 3},
               "along": {"component": own, "element": "", "datum": "x_axis"}}),
    );
    let made = r["made"].clone();
    let copies = |t: &Value| -> Vec<String> {
        let all = t["assembly"]["components"].as_array().unwrap();
        (all.iter())
            .filter(|c| c["pattern"]["pattern"] == made)
            .map(|c| c["name"].as_str().unwrap().to_owned())
            .collect()
    };
    set_flexible(&mut e, top, &[&a], true);
    let t = drag(&mut e, top, &a, &[&c.lid], turned(0.0, 70.0));
    let all = copies(&t);
    assert_eq!(all.len(), 2);
    for name in &all {
        near(lid_of(&t, name), 70.0);
        near(angle(comp(&t, name)), 0.0);
        near(
            box_of(&mut e, top, name)[1][2],
            box_of(&mut e, top, &a)[1][2],
        );
    }
    // a copy is its pattern's: neither made rigid nor dragged by itself
    let p = json!({"doc": top, "components": [all[0]], "flexible": false});
    refused(&mut e, "assembly.set_flexible", p);
    let p = json!({"doc": top, "component": all[0], "within": [c.lid],
        "placement": turned(60.0, 10.0)});
    let refusal = refused(&mut e, "assembly.move", p);
    assert!(refusal.contains("LPattern1"), "{refusal}");
    let t = set_flexible(&mut e, top, &[&a], false);
    for name in copies(&t) {
        near(lid_of(&t, &name), 35.0);
    }
}

/// What reads a use reads it as it stands: a drawing's view and the bodies' mass
/// properties, after each drag.
#[test]
fn a_drawing_and_the_mass_follow_each_drag() {
    let c = case("flex-readers");
    let mut e = Engine::new(APART * 2);
    let top = assembly(&mut e, "Top");
    let a = insert(&mut e, top, &c.file, 0.0);
    set_flexible(&mut e, top, &[&a], true);
    let drawn = |e: &mut Engine| {
        let r = call(
            e,
            "drawing.project",
            json!({"doc": top, "object": "Assembly", "hidden": false,
                   "frame": {"toward_viewer": [0.0, -1.0, 0.0], "right": [1.0, 0.0, 0.0]}}),
        );
        let tall = (r["curves"].as_array().unwrap().iter())
            .flat_map(|c| {
                [
                    c["curve"]["start"][1].as_f64(),
                    c["curve"]["end"][1].as_f64(),
                ]
            })
            .flatten()
            .fold(f64::MIN, f64::max);
        (r["revision"].clone(), tall)
    };
    let centre = |e: &mut Engine| -> f64 {
        let g = call(e, "part.mass_properties", json!({"doc": top}));
        let part = g["parts"].as_object().unwrap().values().next().unwrap();
        part[1]["centre"][2].as_f64().unwrap()
    };
    let (mut last, _) = drawn(&mut e);
    let mut low = f64::MIN;
    for (to, tall) in [(0.0, 10.0), (60.0, 0.0), (90.0, 40.0)] {
        drag(&mut e, top, &a, &[&c.lid], turned(0.0, to));
        let (revision, high) = drawn(&mut e);
        assert_ne!(revision, last, "drawn again at {to}°");
        let box_top = box_of(&mut e, top, &a)[1][2];
        near(high, box_top);
        if tall > 0.0 {
            near(high, tall);
        }
        let z = centre(&mut e);
        assert!(z > low, "at {to}° {z}, after {low}");
        (last, low) = (revision, z);
    }
}

/// The first `kind` of element of `component` that `is`, in its own frame: found
/// as a user finds it, never by number.
fn find(
    e: &mut Engine,
    doc: DocId,
    component: &str,
    kind: &str,
    is: impl Fn(&Value) -> bool,
) -> String {
    (1..13)
        .map(|k| format!("{kind}{k}"))
        .find(|f| {
            let refs = json!([{"component": component, "element": f}]);
            let r = e.handle("assembly.entities", json!({"doc": doc, "refs": refs}));
            r.is_ok_and(|(r, _)| is(&r["entities"][0]))
        })
        .unwrap_or_else(|| panic!("no such {kind}"))
}

/// An angle limited to a part inside keeps turning about the same hinge as the
/// sub-assembly is made, dissolved, made flexible and rigid.
#[test]
fn a_limited_angle_keeps_its_hinge_through_every_change_of_its_component() {
    let c = case("flex-hinge");
    let mut e = Engine::new(APART * 2);
    let top = assembly(&mut e, "Top");
    let base = insert(&mut e, top, &c.plate, 0.0);
    // turned, so that the assembly's frame is not its own
    let half = std::f64::consts::FRAC_1_SQRT_2;
    let quarter = json!({"translation": [0.0, 0.0, 0.0], "rotation": [0.0, 0.0, half, half]});
    let r = call(
        &mut e,
        "assembly.insert",
        json!({"doc": top, "source": {"path": c.lid_file}, "placement": quarter}),
    );
    let lid = r["made"].as_str().unwrap().to_owned();
    let is =
        |v: &Value, k: usize, want: f64| (v[k].as_f64().unwrap_or(f64::NAN) - want).abs() < 1e-9;
    let edge = |along: usize, across: usize| {
        move |v: &Value| {
            let there = is(&v["origin"], across, 0.0) && is(&v["origin"], 2, 0.0);
            there
                && v["direction"][along]
                    .as_f64()
                    .is_some_and(|x| x.abs() > 0.99)
        }
    };
    let flat = |k: usize, to: f64| move |v: &Value| is(&v["normal"], k, to);
    let edges = [
        find(&mut e, top, &lid, "Edge", edge(1, 0)),
        find(&mut e, top, &base, "Edge", edge(0, 1)),
    ];
    let ends = [
        find(&mut e, top, &lid, "Face", flat(1, 1.0)),
        find(&mut e, top, &base, "Face", flat(0, -1.0)),
    ];
    for [a, b] in [edges, ends] {
        mate(
            &mut e,
            top,
            "coincident",
            [(&lid, &a), (&base, &b)],
            json!({}),
        );
    }
    let up = [&lid, &base].map(|c| find(&mut e, top, c, "Face", flat(2, 1.0)));
    let opens = mate(
        &mut e,
        top,
        "angle",
        [(&lid, &up[0]), (&base, &up[1])],
        json!({"value": 35.0, "limits": {"least": 0.0, "most": 90.0}}),
    );
    let other = insert(&mut e, top, &c.plate, 60.0);
    let p = json!({"doc": top, "components": [other], "fixed": false});
    call(&mut e, "assembly.fix", p);
    let placed =
        |c: &Value| -> Placement { serde_json::from_value(c["placement"].clone()).unwrap() };
    // where the lid is, alone or in `name`, and how far it is open: by where it
    // points, as an angle about the wrong line would still say it is within
    let lid_at = |t: &Value, name: &str| -> (Placement, f64) {
        let c = comp(t, name);
        let at = match c.get("sub").is_some_and(Value::is_array) {
            true => placed(c).then(&placed(inner(c, "Lid"))),
            false => placed(c),
        };
        let up = at.vector(DVec3::Z);
        (at, up.y.atan2(up.z).to_degrees())
    };
    // its two ends, the pointer asking for most of a turn about the hinge
    let swings = |e: &mut Engine, name: &str, within: &[&str]| -> [f64; 2] {
        let mut end = |by: f64| {
            let t = tree(e, top);
            let turn = Placement::new(DQuat::from_rotation_x(by.to_radians()), DVec3::ZERO);
            let at = match within {
                [] => placed(comp(&t, name)),
                _ => lid_at(&t, name).0,
            };
            let t = drag(e, top, name, within, json!(turn.then(&at)));
            let all = t["assembly"]["mates"].as_array().unwrap();
            let m = all.iter().find(|m| m["name"] == json!(opens)).unwrap();
            assert_eq!(m["status"]["state"], "ok");
            let (_, open) = lid_at(&t, name);
            near(m["value"].as_f64().unwrap(), open.abs());
            open.round() + 0.0
        };
        end(100.0);
        [end(-170.0), end(170.0)]
    };
    let ends = swings(&mut e, &lid, &[]);
    assert_eq!(ends, [90.0, 0.0]);
    let mut lid = lid;
    let mut other = other;
    for lid_held in [true, false] {
        let hold = if lid_held { &lid } else { &other };
        let r = call(
            &mut e,
            "assembly.make_sub",
            json!({"doc": top, "components": [lid, other], "name": "Together", "fixed": hold}),
        );
        let made = r["made"].as_str().unwrap().to_owned();
        assert_eq!(swings(&mut e, &made, &[]), ends, "in a sub-assembly");
        let t = set_flexible(&mut e, top, &[&made], true);
        let name = inner(comp(&t, &made), "Lid")["name"].clone();
        let within = [name.as_str().unwrap()];
        let within = if lid_held { &[][..] } else { &within[..] };
        assert_eq!(swings(&mut e, &made, within), ends, "flexible");
        if lid_held {
            set_flexible(&mut e, top, &[&made], false);
            assert_eq!(swings(&mut e, &made, &[]), ends, "rigid again");
        }
        let p = json!({"doc": top, "component": made});
        let r = call(&mut e, "assembly.dissolve_sub", p);
        let back = |label: &str| -> String {
            let names = r["copies"].as_array().unwrap().iter();
            let mut names = names.map(|n| n.as_str().unwrap());
            let of = |n: &&str| comp(&r["tree"], n)["label"] == label;
            names.find(of).unwrap().to_owned()
        };
        (lid, other) = (back("Lid"), back("Plate"));
        assert_eq!(swings(&mut e, &lid, &[]), ends, "dissolved");
    }
}

/// Two branches of an assembly: one that a use was made flexible in is a change
/// by its name, its positions with it; where both have it flexible, where the
/// lid is is no question, as for any part its mates place.
#[test]
fn a_merge_takes_a_flexible_use_with_its_positions() {
    let c = case("flex-merge");
    let version = json!({"version": "v3", "branch": "theirs"});
    let mut e = Engine::new(APART * 2);
    let top = assembly(&mut e, "Top");
    let a = insert(&mut e, top, &c.file, 0.0);
    let b = insert(&mut e, top, &c.file, 100.0);
    set_flexible(&mut e, top, &[&b], true);
    let base = saved(&mut e, top, &c.dir.join("Common.vola"));

    // theirs: the first flexible and open, the second's lid moved, a third
    let mut e = Engine::new(APART * 3);
    let (theirs, _) = opened(&mut e, &base);
    set_flexible(&mut e, theirs, &[&a], true);
    drag(&mut e, theirs, &a, &[&c.lid], turned(0.0, 80.0));
    drag(&mut e, theirs, &b, &[&c.lid], turned(100.0, 5.0));
    let third = insert(&mut e, theirs, &c.file, 300.0);
    set_flexible(&mut e, theirs, &[&third], true);
    drag(&mut e, theirs, &third, &[&c.lid], turned(300.0, 60.0));
    let file = saved(&mut e, theirs, &c.dir.join("Theirs.vola"));

    // here: the second's lid elsewhere, and another part added, whose name in
    // the file is the third's
    let mut e = Engine::new(APART * 4);
    let (ours, _) = opened(&mut e, &base);
    drag(&mut e, ours, &b, &[&c.lid], turned(100.0, 50.0));
    insert(&mut e, ours, &c.plate, 200.0);
    insert(&mut e, ours, &c.file, 400.0);
    begin(&mut e, ours, "Merge");
    let r = call(
        &mut e,
        "merge.set",
        json!({"doc": ours, "base": base, "theirs": file, "version": version}),
    );
    commit(&mut e, ours);
    assert_eq!(r["left"], 0, "{r}");
    let row = (r["rows"].as_array().unwrap().iter())
        .find(|x| x["what"]["name"] == json!(a))
        .unwrap_or_else(|| panic!("no row of {a} in {r}"));
    let fields: Vec<&Value> = (row["units"].as_array().unwrap().iter())
        .map(|u| &u["is"]["assembly"])
        .collect();
    assert_eq!(fields.len(), 1, "{row}");
    assert_eq!(fields[0]["field"], "flexible", "{row}");
    assert_eq!(fields[0]["values"]["base"], "false", "{row}");
    assert_eq!(fields[0]["values"]["theirs"], "true", "{row}");

    let t = tree(&mut e, ours);
    near(lid_of(&t, &a), 80.0);
    near(lid_of(&t, &b), 50.0);
    let far = |x: f64| -> &Value {
        let all = t["assembly"]["components"].as_array().unwrap();
        let there = |c: &&Value| c["placement"]["translation"][0].as_f64() == Some(x);
        all.iter().find(there).unwrap()
    };
    near(angle(inner(far(300.0), "Lid")), 60.0);
    assert_eq!(far(300.0)["part"]["flexible"], far(300.0)["name"]);
    near(angle(inner(far(400.0), "Lid")), 35.0);
    assert!(far(400.0)["part"].get("flexible").is_none());
    let file = saved(&mut e, ours, &c.dir.join("Merged.vola"));
    let mut again = Engine::new(APART * 6);
    let (_, t) = opened(&mut again, &file);
    near(lid_of(&t, &a), 80.0);
    assert_eq!(t["modified"], false);

    // here made rigid, there dragged: rigid
    let mut e = Engine::new(APART * 5);
    let (ours, _) = opened(&mut e, &base);
    set_flexible(&mut e, ours, &[&b], false);
    begin(&mut e, ours, "Merge");
    let file = c.dir.join("Theirs.vola");
    let r = call(
        &mut e,
        "merge.set",
        json!({"doc": ours, "base": base, "theirs": file, "version": version}),
    );
    commit(&mut e, ours);
    assert_eq!(r["left"], 0, "{r}");
    let t = tree(&mut e, ours);
    assert!(comp(&t, &b)["part"].get("flexible").is_none());
    near(lid_of(&t, &b), 35.0);
}
