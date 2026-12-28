//! What a part goes through: copies of copies, edits, the rollback bar,
//! suppression, configurations, files, assemblies, the showcase. A face opens the
//! same feature through all of it.

use super::common::flows::*;
use super::common::*;
use super::copies::mid;
use super::makers::circle;
use super::table::{Part, Table};
use cad_engine::Engine;
use serde_json::{Value, json};

use std::path::{Path, PathBuf};

/// A plate with a hole patterned and the pattern mirrored.
fn plate_of_copies() -> Part {
    let mut p = Part::new();
    p.block(120.0, 30.0, 10.0);
    let s = p.sketch_on([1.0, 1.0, 10.0], vec![circle(8.0, 8.0, 3.0)]);
    let cut = p.extrude(&s, -6.0, json!({"operation": "cut"}));
    let pattern = p.linear("features", &[&cut], "X_Axis", 12.0, 3);
    let plane = mid(&mut p, 60.0);
    p.mirror("features", &[&cut, &pattern], &plane, true);
    p
}

const COPIES: &[&str] = &[
    "Boss-Extrude1 (Sketch1) × 6",
    "Cut-Extrude1 (Sketch2) × 2",
    "LPattern1 › Cut-Extrude1 (Sketch2) × 4",
    "Mirror1 › Cut-Extrude1 (Sketch2) × 2",
    "Mirror1 › LPattern1 › Cut-Extrude1 (Sketch2) × 4",
];

pub fn copy_of_a_copy(t: &mut Table) {
    let mut p = plate_of_copies();
    t.all(&mut p, "a mirror of a hole and its pattern", COPIES);
    t.at(
        &mut p,
        "the mirror of the pattern's last",
        [120.0 - 32.0 + 3.0, 8.0, 7.0],
        "Mirror1 › LPattern1 › Cut-Extrude1 (Sketch2)",
    );
    // a pattern of a mirror
    let mut p = Part::new();
    p.block(120.0, 60.0, 10.0);
    let s = p.sketch_on([1.0, 1.0, 10.0], vec![circle(8.0, 8.0, 3.0)]);
    let cut = p.extrude(&s, -6.0, json!({"operation": "cut"}));
    let plane = mid(&mut p, 60.0);
    let mirror = p.mirror("features", &[&cut], &plane, true);
    p.linear("features", &[&mirror], "Y_Axis", 12.0, 3);
    t.all(
        &mut p,
        "a pattern of a mirror",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Cut-Extrude1 (Sketch2) × 2",
            "LPattern1 › Mirror1 › Cut-Extrude1 (Sketch2) × 4",
            "Mirror1 › Cut-Extrude1 (Sketch2) × 2",
        ],
    );
    // a pattern of a pattern
    let mut p = Part::new();
    p.block(120.0, 60.0, 10.0);
    let s = p.sketch_on([1.0, 1.0, 10.0], vec![circle(8.0, 8.0, 3.0)]);
    let cut = p.extrude(&s, -6.0, json!({"operation": "cut"}));
    let row = p.linear("features", &[&cut], "X_Axis", 12.0, 3);
    p.linear("features", &[&row], "Y_Axis", 12.0, 2);
    t.all(
        &mut p,
        "a pattern of a pattern",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Cut-Extrude1 (Sketch2) × 2",
            "LPattern1 › Cut-Extrude1 (Sketch2) × 4",
            "LPattern2 › LPattern1 › Cut-Extrude1 (Sketch2) × 4",
        ],
    );
    // bodies: a copy copied, then that mirrored
    let mut p = Part::new();
    p.apart(10.0, 0.0, 10.0, 5.0, 5.0);
    p.linear("bodies", &["Extrude"], "Y_Axis", 10.0, 2);
    let copy = bodies(&mut p.e, p.doc)[1].1.clone();
    p.circular("bodies", &[&copy], "Z_Axis", 2);
    let last = bodies(&mut p.e, p.doc)[2].1.clone();
    p.make(move_call(
        json!([{"object": last}]),
        &json!({"how": "translate", "translate": [0.0, 0.0, 30.0], "copy": true, "count": 1}),
    ));
    t.all(
        &mut p,
        "a body copied three times over",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Body-Move/Copy1 › CirPattern1 › LPattern1 › Boss-Extrude1 (Sketch1) × 6",
            "CirPattern1 › LPattern1 › Boss-Extrude1 (Sketch1) × 6",
            "LPattern1 › Boss-Extrude1 (Sketch1) × 6",
        ],
    );
}

pub fn after_an_edit(t: &mut Table) {
    let mut p = plate_of_copies();
    t.all(&mut p, "before", COPIES);
    // the hole moved and made bigger, deeper
    let sketch = object(&mut p, "Sketch2");
    let cut = object(&mut p, "Cut-Extrude1");
    p.call(
        "sketch.apply",
        json!({"sketch": sketch, "name": "Edit", "ops": [
            {"op": "set_geometry", "geo": 0,
             "geometry": {"type": "circle", "center": [9.0, 10.0], "radius": 4.0}}]}),
    );
    t.all(&mut p, "the hole's sketch changed", COPIES);
    t.at(
        &mut p,
        "its wall where it is now",
        [13.0, 10.0, 7.0],
        "Cut-Extrude1 (Sketch2)",
    );
    t.at(
        &mut p,
        "a copy's wall where it is now",
        [25.0, 10.0, 7.0],
        "LPattern1 › Cut-Extrude1 (Sketch2)",
    );
    let mut got = p.call("feature.get", json!({"feature": cut}));
    got["call"]["params"]["distance"] = json!(-8.0);
    update(&mut p.e, p.doc, &cut, got["call"].clone());
    t.all(&mut p, "and its depth", COPIES);
    // one more in the pattern
    let pattern = object(&mut p, "LPattern1");
    let mut got = p.call("feature.get", json!({"feature": pattern}));
    got["call"]["params"]["count"] = json!(4);
    update(&mut p.e, p.doc, &pattern, got["call"].clone());
    t.all(
        &mut p,
        "and the pattern's count",
        &[
            "Boss-Extrude1 (Sketch1) × 6",
            "Cut-Extrude1 (Sketch2) × 2",
            "LPattern1 › Cut-Extrude1 (Sketch2) × 6",
            "Mirror1 › Cut-Extrude1 (Sketch2) × 2",
            "Mirror1 › LPattern1 › Cut-Extrude1 (Sketch2) × 6",
        ],
    );
    p.call("doc.undo", json!({}));
    t.all(&mut p, "undone", COPIES);
    p.call("doc.redo", json!({}));
    p.call("doc.undo", json!({}));
    t.all(&mut p, "done again and undone", COPIES);
    // a boss through one of the copies, splitting the plate's faces
    let s = p.sketch_on([1.0, 29.0, 10.0], rect(30.0, 0.0, 4.0, 30.0));
    p.extrude(&s, 4.0, json!({}));
    t.holds("a boss over a copy leaves the rest as they were", {
        let got = p.counted();
        [
            "Cut-Extrude1 (Sketch2)",
            "Mirror1 › LPattern1 › Cut-Extrude1 (Sketch2) × 4",
        ]
        .iter()
        .all(|w| got.iter().any(|g| g.starts_with(w)))
    });
}

/// An object's name by its label.
fn object(p: &mut Part, label: &str) -> String {
    p.tree()["objects"]
        .as_object()
        .expect("objects")
        .iter()
        .find(|(_, o)| o["label"] == label)
        .unwrap_or_else(|| panic!("nothing is called {label}"))
        .0
        .clone()
}

pub fn rolled_back(t: &mut Table) {
    let mut p = plate_of_copies();
    for (bar, want) in [
        ("Cut-Extrude1", &COPIES[..2]),
        ("LPattern1", &COPIES[..3]),
        ("Boss-Extrude1", &COPIES[..1]),
        ("Mirror1", COPIES),
    ] {
        let tip = object(&mut p, bar);
        p.call("feature.set_tip", json!({"feature": tip}));
        t.all(&mut p, &format!("the bar after {bar}"), want);
    }
    // a feature's own body after it, the bar past it
    let pattern = object(&mut p, "LPattern1");
    t.all_of(
        &mut p,
        &pattern,
        "result",
        "the part after LPattern1, the bar past it",
        &COPIES[..3],
    );
    let mirror = object(&mut p, "Mirror1");
    t.all_of(
        &mut p,
        &mirror,
        "before",
        "the part before Mirror1",
        &COPIES[..3],
    );
}

pub fn suppressed(t: &mut Table) {
    let mut p = plate_of_copies();
    let set = |p: &mut Part, label: &str, on: bool| {
        let f = object(p, label);
        p.call(
            "feature.suppress",
            json!({"features": [f], "suppressed": on}),
        );
    };
    set(&mut p, "Mirror1", true);
    t.all(&mut p, "the last to copy suppressed", &COPIES[..3]);
    set(&mut p, "Mirror1", false);
    t.all(&mut p, "and put back", COPIES);
    set(&mut p, "Cut-Extrude1", true);
    t.all(
        &mut p,
        "what was copied suppressed, its copies with it",
        &COPIES[..1],
    );
    set(&mut p, "Cut-Extrude1", false);
    set(&mut p, "LPattern1", false);
    set(&mut p, "Mirror1", false);
    t.all(&mut p, "all put back", COPIES);
    // a later feature
    let edge = p.edge([0.0, 0.0, 5.0]);
    p.make(tool_call(
        "feature.fillet",
        json!({"edges": [edge]}),
        json!({"radius": 2.0}),
        json!({"type": "fillet"}),
    ));
    let mut with: Vec<&str> = COPIES.to_vec();
    with.push("Fillet1 × 1");
    t.all(&mut p, "a fillet after them", &with);
    set(&mut p, "Fillet1", true);
    t.all(&mut p, "the fillet suppressed", COPIES);
    // left out of the configuration showing
    p.call("configuration.add", json!({"name": "Plain"}));
    let plain = showing(&mut p);
    let mirror = object(&mut p, "Mirror1");
    p.call(
        "configuration.leave_out",
        json!({"id": plain, "features": [mirror], "left_out": true}),
    );
    t.all(
        &mut p,
        "the mirror left out of the configuration showing",
        &COPIES[..3],
    );
}

/// The configuration showing.
fn showing(p: &mut Part) -> u64 {
    p.tree()["part"]["configurations"]
        .as_array()
        .expect("configurations")
        .iter()
        .find(|c| c["showing"] == true)
        .expect("one shows")["id"]
        .as_u64()
        .expect("an id")
}

/// The plate of copies, its pattern of as many as the variable `n` says, in
/// two configurations: Default of 3, Long of 4, which shows.
fn configured() -> (Part, u64, u64) {
    let mut p = plate_of_copies();
    p.call("variable.set", json!({"name": "n", "expression": "3"}));
    let pattern = object(&mut p, "LPattern1");
    let got = p.call("feature.get", json!({"feature": pattern}));
    let r = p.call(
        "feature.update",
        json!({"feature": pattern, "expressions": {"count": "=n"}, "call": got["call"]}),
    );
    assert_eq!(r["recompute"]["ok"], true, "{r}");
    p.call("configuration.add", json!({"name": "Long"}));
    let long = showing(&mut p);
    let default = p.tree()["part"]["configurations"]
        .as_array()
        .expect("configurations")
        .iter()
        .find(|c| c["showing"] != true)
        .expect("the default")["id"]
        .as_u64()
        .expect("an id");
    p.call(
        "configuration.set_value",
        json!({"id": long, "variable": "n", "expression": "4"}),
    );
    (p, default, long)
}

const LONG: &[&str] = &[
    "Boss-Extrude1 (Sketch1) × 6",
    "Cut-Extrude1 (Sketch2) × 2",
    "LPattern1 › Cut-Extrude1 (Sketch2) × 6",
    "Mirror1 › Cut-Extrude1 (Sketch2) × 2",
    "Mirror1 › LPattern1 › Cut-Extrude1 (Sketch2) × 6",
];

pub fn another_configuration(t: &mut Table) {
    let (mut p, default, long) = configured();
    t.all(&mut p, "one with more copies, showing", LONG);
    p.call("configuration.show", json!({"id": default}));
    t.all(&mut p, "the default shown", COPIES);
    p.call("configuration.show", json!({"id": long}));
    t.all(&mut p, "and the other again", LONG);
    // read from the file, nothing built: the file is read as one is shown
    let dir = scratch("opens-configurations");
    let file = dir.join("Plate.vola");
    p.call("doc.save", json!({"path": file}));
    let mut e = Engine::new(0);
    let info = call(&mut e, "doc.open", json!({"path": file}));
    let doc = serde_json::from_value(info["id"].clone()).expect("a document");
    let mut q = Part { e, doc };
    let built = q.e.docs[&q.doc].built_anew;
    t.all(&mut q, "from the file, the one it showed", LONG);
    q.call("configuration.show", json!({"id": default}));
    t.all(&mut q, "from the file, the other", COPIES);
    t.holds(
        "nothing was built again",
        q.e.docs[&q.doc].built_anew == built,
    );
    let _ = std::fs::remove_dir_all(dir);
}

pub fn saved(t: &mut Table) {
    let mut p = plate_of_copies();
    let before = p.faces();
    let (e, doc) = saved_and_opened(&mut p.e, p.doc, "opens-saved");
    let mut q = Part { e, doc };
    let built = q.e.docs[&q.doc].built_anew;
    t.all(&mut q, "a plate of copies, opened", COPIES);
    t.holds("face for face as it was saved", q.faces() == before);
    t.holds(
        "nothing was built again",
        q.e.docs[&q.doc].built_anew == built,
    );
    // saved again by the one that opened it
    let (e, doc) = saved_and_opened(&mut q.e, q.doc, "opens-saved-again");
    let mut q = Part { e, doc };
    t.all(&mut q, "saved again and opened", COPIES);
    // and edited there
    let cut = object(&mut q, "Cut-Extrude1");
    let mut got = q.call("feature.get", json!({"feature": cut}));
    got["call"]["params"]["distance"] = json!(-8.0);
    update(&mut q.e, q.doc, &cut, got["call"].clone());
    t.all(&mut q, "and edited", COPIES);
}

/// A file's `entry` (JSON) changed by `by`, its manifest saying so.
pub fn rewritten(file: &Path, to: &Path, entry: &str, by: &mut dyn FnMut(&mut Value)) {
    let bytes = std::fs::read(file).expect("the file");
    let changed = unpacked(&bytes, &mut |manifest, entries| {
        let bytes = entries
            .get_mut(entry)
            .unwrap_or_else(|| panic!("no {entry}"));
        let mut v: Value = serde_json::from_slice(bytes).expect("json");
        by(&mut v);
        *bytes = serde_json::to_vec(&v).expect("json");
        let sum = cad_files::Sum::of(bytes);
        manifest["entries"][entry] = json!({"size": sum.size, "xxh3": sum.xxh3});
    });
    std::fs::write(to, changed).expect("written");
}

/// Every object in `v`, however deep, given to `by`.
pub fn each_object(v: &mut Value, by: &mut dyn FnMut(&mut serde_json::Map<String, Value>)) {
    match v {
        Value::Object(m) => {
            by(m);
            for y in m.values_mut() {
                each_object(y, by);
            }
        }
        Value::Array(a) => {
            for y in a {
                each_object(y, by);
            }
        }
        _ => {}
    }
}

impl Part {
    /// The part saved, an entry of its file changed, and opened again.
    pub fn reopened_with(
        &mut self,
        name: &str,
        entry: &str,
        by: &mut dyn FnMut(&mut Value),
    ) -> Part {
        let dir = scratch(name);
        let (file, other) = (dir.join("New.vola"), dir.join("Other.vola"));
        self.call("doc.save", json!({"path": file}));
        rewritten(&file, &other, entry, by);
        let mut e = Engine::new(0);
        let info = call(&mut e, "doc.open", json!({"path": other}));
        let doc = serde_json::from_value(info["id"].clone()).expect("a document");
        let _ = std::fs::remove_dir_all(dir);
        Part { e, doc }
    }
}

pub fn older_file(t: &mut Table) {
    // each result's fingerprint holds the rules it was built by
    // (`cad_features::RULES`): another's, as a file from before has
    let mut p = plate_of_copies();
    let mut changed = 0;
    let mut q = p.reopened_with("opens-older", "features.json", &mut |v| {
        each_object(v, &mut |m| {
            if m.contains_key("fingerprint") {
                m.insert(
                    "fingerprint".into(),
                    json!("00000000000000000000000000000001"),
                );
                changed += 1;
            }
        });
    });
    t.holds("the file kept results", changed > 0);
    t.all(
        &mut q,
        "its kept results by older rules: built again as it opens",
        COPIES,
    );
    t.holds("built again", q.e.docs[&q.doc].built_anew > 0);
}

pub fn several_sketches(t: &mut Table) {
    // two bosses side by side, their tops and fronts one face each
    let mut p = Part::new();
    p.block(20.0, 10.0, 10.0);
    let s = p.sketch("XY", rect(20.0, 0.0, 20.0, 10.0));
    p.extrude(&s, 10.0, json!({}));
    t.all(
        &mut p,
        "two bosses flush, one after the other",
        &["Boss-Extrude1 (Sketch1) × 1", "Boss-Extrude2 (Sketch2) × 5"],
    );
    t.at(
        &mut p,
        "their top, joined of both",
        [20.0, 5.0, 10.0],
        "Boss-Extrude2 (Sketch2)",
    );
    t.at(
        &mut p,
        "the first's end",
        [0.0, 5.0, 5.0],
        "Boss-Extrude1 (Sketch1)",
    );
    // two bodies joined by a Combine: neither's
    let mut p = Part::new();
    p.block(20.0, 10.0, 10.0);
    let b = p.apart(20.0, 0.0, 20.0, 10.0, 10.0);
    p.combined("add", "Extrude", &[&b]);
    t.all(
        &mut p,
        "two bodies flush, combined",
        &[
            "Boss-Extrude1 (Sketch1) × 1",
            "Boss-Extrude2 (Sketch2) × 1",
            "Combine1 × 4",
        ],
    );
    t.at(
        &mut p,
        "their top, joined of both",
        [20.0, 5.0, 10.0],
        "Combine1",
    );
    // and the joined face copied: still neither's
    p.linear("bodies", &["Extrude"], "Y_Axis", 30.0, 2);
    t.all(
        &mut p,
        "and copied",
        &[
            "Boss-Extrude1 (Sketch1) × 1",
            "Boss-Extrude2 (Sketch2) × 1",
            "Combine1 × 4",
            "LPattern1 › Boss-Extrude1 (Sketch1) × 1",
            "LPattern1 › Boss-Extrude2 (Sketch2) × 1",
            "LPattern1 › Combine1 × 4",
        ],
    );
}

/// A part saved, and an assembly of it twice over.
fn assembled(name: &str) -> (Part, Vec<String>, PathBuf) {
    let dir = scratch(name);
    let file = dir.join("Plate.vola");
    let mut p = plate_of_copies();
    p.call("doc.save", json!({"path": file}));
    let mut e = Engine::new(0);
    let made = call(
        &mut e,
        "doc.new",
        json!({"label": "Assembly", "assembly": true}),
    );
    let doc = serde_json::from_value(made["id"].clone()).expect("a document");
    let components: Vec<String> = (0..2)
        .map(|_| {
            call(
                &mut e,
                "assembly.insert",
                json!({"doc": doc, "source": {"path": file}}),
            )["made"]
                .as_str()
                .expect("a component")
                .to_owned()
        })
        .collect();
    (Part { e, doc }, components, dir)
}

/// A component's faces name no feature: they are its part's, in another document.
fn says_nothing(t: &mut Table, p: &mut Part, component: &str) {
    let faces = p.faces_of(component, "result");
    t.holds("its faces are there", faces.len() == 18);
    t.all_of(
        p,
        component,
        "result",
        "a part's faces in an assembly",
        &["nothing × 18"],
    );
}

pub fn component(t: &mut Table) {
    let (mut p, c, dir) = assembled("opens-component");
    says_nothing(t, &mut p, &c[0]);
    let _ = std::fs::remove_dir_all(dir);
}

/// A component pattern's copy: a part's faces, as its
/// seed's.
pub fn component_pattern(t: &mut Table) {
    let (mut p, c, dir) = assembled("opens-component-pattern");
    let r = p.call(
        "assembly.pattern",
        json!({"seeds": [c[0]], "how": {"kind": "linear", "spacing": 300.0, "count": 2},
               "along": {"component": "Assembly", "element": "", "datum": "x_axis"}}),
    );
    let copy = r["tree"]["assembly"]["components"]
        .as_array()
        .and_then(|all| all.iter().find(|x| x.get("pattern").is_some()))
        .and_then(|x| x["name"].as_str())
        .expect("the pattern made a copy")
        .to_owned();
    says_nothing(t, &mut p, &copy);
    let _ = std::fs::remove_dir_all(dir);
}

pub fn mate(t: &mut Table) {
    let (mut p, c, dir) = assembled("opens-mate");
    let side = |c: &str| json!({"component": c, "element": "Face1"});
    p.call(
        "assembly.mate_create",
        mate_params(
            json!({"spec": {"kind": "parallel", "first": side(&c[0]), "second": side(&c[1])}}),
        ),
    );
    says_nothing(t, &mut p, &c[1]);
    let _ = std::fs::remove_dir_all(dir);
}

pub fn in_an_assembly(t: &mut Table) {
    let (mut p, c, dir) = assembled("opens-assembly");
    says_nothing(t, &mut p, &c[1]);
    let _ = std::fs::remove_dir_all(dir);
}

/// What the showcase part's faces open.
const SHOWCASE: &[&str] = &[
    "Base-Flange1 (Sketch27) × 2",
    "Bend-Notch1 × 16",
    "Boss-Extrude1 (Sketch1) × 7",
    "Boss-Extrude2 (Sketch4) × 4",
    "Boss-Extrude3 (Sketch5) × 1",
    "Boss-Extrude4 (Sketch10) × 8",
    "Boss-Extrude5 (Sketch24) × 1",
    "Boss-Extrude6 (Sketch34) × 6",
    "Boss-Extrude7 (Sketch35) × 5",
    "Boss-Extrude8 (Sketch37) × 5",
    "Break-Corner1 × 4",
    "Chamfer1 × 1",
    "CirPattern1 › M3 Countersink1 (Sketch7) × 6",
    "Corner-Relief1 × 12",
    "Cut-Extrude1 (Sketch2) × 5",
    "Cut-Extrude2 (Sketch3) × 1",
    "Cut-Loft1 (Sketch14, Sketch15) × 6",
    "Cut-Revolve1 (Sketch16) × 3",
    "Cut-Sweep1 (Sketch12, Sketch13) × 3",
    "Cut3 (Sketch36) × 1",
    "Draft1 × 6",
    "Edge-Flange1 × 38",
    "Edge-Flange2 × 13",
    "Fillet1 × 2",
    "Hem1 × 9",
    "LPattern1 › Boss-Extrude2 (Sketch4) × 8",
    "LPattern2 › Cut3 (Sketch36) × 1",
    "LPattern3 × 1",
    "LPattern3 › Boss-Extrude8 (Sketch37) × 5",
    "M3 Countersink1 (Sketch7) × 2",
    "Mirror1 › LPattern1 › Boss-Extrude2 (Sketch4) × 8",
    "Mirror2 › LPattern2 › Cut3 (Sketch36) × 1",
    "Normal-Cut1 (Sketch28) × 5",
    "Normal-Cut2 (Sketch29) × 1",
    "Normal-Cut3 (Sketch30) × 4",
    "Normal-Cut4 (Sketch31) × 1",
    "Normal-Cut5 (Sketch32) × 2",
    "Revolve1 (Sketch6) × 6",
    "Revolve2 (Sketch25) × 3",
    "Shell1 × 29",
    "Surface-Extrude1 (Sketch11) × 2",
    "Surface-Revolve1 (Sketch17) × 1",
    "Surface-Revolve2 (Sketch22) × 1",
    "Surface-Sweep1 (Sketch20) × 2",
    "Sweep1 (Sketch8, Sketch9) × 3",
    "Velar1 (Sketch23) × 1",
];

/// And the surface showcase's.
const SURFACES: &[&str] = &[
    "Boss-Extrude1 (Sketch15) × 3",
    "Boss-Extrude2 (Sketch16) × 10",
    "Boss-Extrude3 (Sketch17) × 2",
    "Boss-Extrude4 (Sketch18) × 3",
    "Boss-Extrude5 (Sketch19) × 10",
    "Boss-Extrude6 (Sketch20) × 3",
    "Boss-Extrude7 (Sketch21) × 4",
    "Chamfer1 × 1",
    "Cut-Extrude1 (Sketch4) × 6",
    "Delete Face1 × 1",
    "Fillet1 × 1",
    "Fillet2 × 1",
    "Fillet3 × 1",
    "Loft1 (Sketch1, Sketch2, Sketch3) × 10",
    "Loft2 (Sketch5, Sketch6) × 6",
    "Loft3 (Sketch7, Sketch8) × 6",
    "Loft4 (Sketch10, Sketch11, Sketch9) × 5",
    "Loft5 (Sketch12, Sketch13, Sketch14) × 5",
    "Loft6 (Sketch22, Sketch23, Sketch24) × 4",
    "Loft7 (Sketch25, Sketch26, Sketch27) × 4",
    "Surface-Knit1 × 2",
    "Surface-Knit2 × 2",
    "Thicken1 × 3",
];

pub fn showcase(t: &mut Table) {
    let traces = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/geometry/traces");
    for (name, want) in [("showcase", SHOWCASE), ("surface-showcase", SURFACES)] {
        let text = std::fs::read_to_string(traces.join(format!("{name}.jsonl"))).expect("a trace");
        let mut e: Option<Engine> = None;
        let mut doc = None;
        for line in text.lines() {
            let v: Value = serde_json::from_str(line).expect("json");
            if let Some(base) = v["base"].as_u64() {
                e = Some(Engine::with_options(base as u32, Default::default()));
                continue;
            }
            let e = e.as_mut().expect("an engine");
            let method = v["method"].as_str().expect("a method");
            if method == "kernel.shutdown" {
                continue;
            }
            if method == "part.geometry" {
                doc = Some(v["params"]["doc"].clone());
            }
            let _ = e.handle(method, v["params"].clone());
        }
        let doc = serde_json::from_value(doc.expect("a part")).expect("a document");
        let mut p = Part {
            e: e.expect("an engine"),
            doc,
        };
        t.all(&mut p, name, want);
    }
}
