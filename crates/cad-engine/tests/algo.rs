//! Algorithmic parts on the app's engine:
//! a script's calls are features keyed by what they are, never by their
//! line, so every object and element id comes out the same in another
//! engine, in another process, after an argument changes and after a line
//! is added; a failing script keeps what built before its line; what a
//! script declares is read without building, its part number held to every
//! argument; a set of arguments is built once per computer.

mod common;

use cad_core::ids::DocId;
use cad_engine::{Engine, Options};
use common::*;
use serde_json::{Value, json};

/// The reference's plate (`help algorithmic`): a plate, its edges along Z
/// rounded, a hole a turn, a body named and given a material.
const PLATE: &str = r#"arg :length, 80.mm, range: 40.mm..200.mm
arg :holes, 3, range: 1..8
base_number "PL"
base_description "Plate with a row of holes, in any length"
part_number "PL-#{"%g" % length}-#{holes}"
description "Plate #{"%g" % length} mm, #{holes} holes"

outline = sketch(:xy, name: "Outline") { |s| s.rectangle([0, 0], [length, 40.mm]) }
plate = extrude outline, 6.mm, name: "Plate"
fillet plate.edges(along: :z), 3.mm

holes.times do |i|
  x = length * (i + 1) / (holes + 1)
  spot = sketch(:xy) { |s| s.circle(centre: [x, 20.mm], radius: 3.mm) }
  extrude spot, 6.mm, operation: :cut, end: :through_all
end
body plate, name: "Plate", material: "Aluminium"
"#;

fn algo_part(e: &mut Engine, script: &str) -> DocId {
    let info = call(
        e,
        "doc.new",
        json!({"label": "Plate", "algorithmic": true, "script": script}),
    );
    serde_json::from_value(info["id"].clone()).unwrap()
}

fn set_script(e: &mut Engine, doc: DocId, script: &str) -> Value {
    call(e, "algo.set_script", json!({"doc": doc, "script": script}))
}

fn set_arguments(e: &mut Engine, doc: DocId, values: Value) -> Value {
    call(
        e,
        "algo.set_arguments",
        json!({"doc": doc, "values": values}),
    )
}

/// Every object's result, element by element with its lasting ids, in the
/// order of the objects' ids.
fn ids(e: &Engine, doc: DocId) -> Vec<(u64, Vec<String>)> {
    let mut out = results(e, doc);
    out.sort();
    out
}

/// The ids of the objects a run made.
fn objects(e: &Engine, doc: DocId) -> Vec<u64> {
    ids(e, doc).into_iter().map(|(id, _)| id).collect()
}

/// One object's result.
fn of(e: &Engine, doc: DocId, key: &str) -> Vec<String> {
    let id = cad_engine::script::id_of_key(key).0;
    ids(e, doc)
        .into_iter()
        .find(|(o, _)| *o == id)
        .unwrap_or_else(|| panic!("no object keyed {key}"))
        .1
}

fn built(tree: &Value) {
    assert_eq!(
        tree["algo"]["run"]["outcome"], "built",
        "the run: {}",
        tree["algo"]["run"]
    );
}

/// A call's object id comes from its key alone, and saved parts hold the
/// ids it gives: changing [`cad_engine::script::id_of_key`] moves every
/// reference a saved part, an assembly's mate or a drawing's dimension
/// holds to a script's element. These are the ids it gave when it was
/// hardened.
#[test]
fn a_keys_object_id_is_fixed() {
    use cad_engine::script::{KEYED_FROM, id_of_key};
    let pinned = [
        ("Plate", 1_614_493_391),
        ("extrude#1", 1_245_311_898),
        ("turn 1/extrude#1", 1_164_510_710),
        ("turn 2/sketch#1", 1_867_209_262),
    ];
    for (key, id) in pinned {
        assert_eq!(id_of_key(key).0, id, "{key}");
        assert!((KEYED_FROM..1 << 31).contains(&id), "{key}");
    }
}

/// Two engines, nothing shared but the script: every object and element id
/// alike.
#[test]
fn a_scripts_ids_are_the_same_in_another_engine() {
    let mut a = Engine::new(0);
    let doc_a = algo_part(&mut a, PLATE);
    let mut b = Engine::new(0);
    // another document first, so the plate's document number differs
    part(&mut b, "Other");
    let doc_b = algo_part(&mut b, PLATE);
    assert_ne!(doc_a, doc_b);
    let mine = ids(&a, doc_a);
    assert!(mine.len() >= 8, "the plate's objects: {mine:?}");
    assert!(
        mine.iter()
            .all(|(id, _)| *id >= cad_engine::script::KEYED_FROM),
        "every object a script made has a keyed id"
    );
    assert_eq!(mine, ids(&b, doc_b));
    // and the named calls are where their names put them
    assert!(
        of(&a, doc_a, "Plate")
            .iter()
            .any(|s| s.contains("solids: 1"))
    );
    assert!(!of(&a, doc_a, "turn 3/extrude#1").is_empty());
}

/// What `a_scripts_ids_are_the_same_in_another_process` runs in a process of
/// its own: the plate's ids, written to the file `CAD_ALGO_IDS` names.
/// Does nothing when it is not set.
#[test]
fn write_the_plates_ids() {
    let Ok(out) = std::env::var("CAD_ALGO_IDS") else {
        return;
    };
    let mut e = Engine::new(0);
    let doc = algo_part(&mut e, PLATE);
    std::fs::write(out, serde_json::to_string(&ids(&e, doc)).unwrap()).unwrap();
}

/// The same in another process: nothing an id is made from may come from
/// where a process happens to put things (an address, a hash map's seed).
#[test]
fn a_scripts_ids_are_the_same_in_another_process() {
    let dir = scratch("algo-ids");
    let theirs = dir.join("ids.json");
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["write_the_plates_ids", "--exact", "--test-threads=1", "-q"])
        .env("CAD_ALGO_IDS", &theirs)
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "the other process failed");
    let theirs: Vec<(u64, Vec<String>)> =
        serde_json::from_str(&std::fs::read_to_string(&theirs).unwrap()).unwrap();
    let mut e = Engine::new(0);
    let doc = algo_part(&mut e, PLATE);
    assert_eq!(theirs, ids(&e, doc));
    let _ = std::fs::remove_dir_all(dir);
}

/// Lines are never in a key: a comment and an empty line added above
/// everything move no object and no element.
#[test]
fn a_line_added_moves_no_id() {
    let mut e = Engine::new(0);
    let doc = algo_part(&mut e, PLATE);
    let before = ids(&e, doc);
    let tree = set_script(&mut e, doc, &format!("# a plate\n\n{PLATE}"));
    built(&tree);
    assert_eq!(before, ids(&e, doc));
    // the script's lines moved, and the line each object was made at too
    assert_eq!(tree["algo"]["lines"]["Plate"], 11);
    assert_eq!(tree["algo"]["lines"]["turn 1/extrude#1"], 17);
}

/// An argument changed: the calls it does not touch keep every id, those
/// it adds come in by their turn, and those it takes away go.
#[test]
fn an_argument_changed_keeps_the_ids_it_does_not_touch() {
    let mut e = Engine::new(0);
    let doc = algo_part(&mut e, PLATE);
    let outline = of(&e, doc, "Outline");
    let first_hole = of(&e, doc, "turn 1/sketch#1");
    let three = objects(&e, doc);
    built(&set_arguments(&mut e, doc, json!({"holes": 5})));
    let five = objects(&e, doc);
    assert!(
        three.iter().all(|o| five.contains(o)),
        "three holes' objects kept"
    );
    assert_eq!(
        five.len(),
        three.len() + 4,
        "two turns more, a sketch and a cut each"
    );
    assert_eq!(outline, of(&e, doc, "Outline"));
    // the first hole moved along the plate, but it is the same sketch
    assert_eq!(first_hole.len(), of(&e, doc, "turn 1/sketch#1").len());
    built(&set_arguments(&mut e, doc, json!({"holes": 2})));
    let two = objects(&e, doc);
    assert_eq!(two.len(), three.len() - 2);
    assert!(two.iter().all(|o| three.contains(o)));
    // and back: the same part as at first, every id
    let mut fresh = Engine::new(0);
    let again = algo_part(&mut fresh, PLATE);
    built(&set_arguments(&mut e, doc, json!({})));
    assert_eq!(ids(&e, doc), ids(&fresh, again));
}

/// An unnamed call put in before another of its kind renumbers it; a named
/// one keeps its key wherever it moves.
#[test]
fn an_unnamed_call_put_in_renumbers_and_a_named_one_keeps() {
    let two = r#"part_number "T"
a = sketch(:xy) { |s| s.rectangle([0, 0], [10, 10]) }
extrude a, 5.mm
b = sketch(:xy, name: "Boss Sketch") { |s| s.circle(centre: [30, 0], radius: 4.mm) }
extrude b, 8.mm, name: "Boss"
"#;
    let three = r#"part_number "T"
c = sketch(:xy) { |s| s.circle(centre: [-30, 0], radius: 4.mm) }
extrude c, 3.mm
a = sketch(:xy) { |s| s.rectangle([0, 0], [10, 10]) }
extrude a, 5.mm
b = sketch(:xy, name: "Boss Sketch") { |s| s.circle(centre: [30, 0], radius: 4.mm) }
extrude b, 8.mm, name: "Boss"
"#;
    let key = |k: &str| cad_engine::script::id_of_key(k).0;
    let mut e = Engine::new(0);
    let doc = algo_part(&mut e, two);
    let before = objects(&e, doc);
    assert!(before.contains(&key("Boss")) && before.contains(&key("Boss Sketch")));
    assert!(before.contains(&key("extrude#1")) && !before.contains(&key("extrude#2")));
    let tree = set_script(&mut e, doc, three);
    built(&tree);
    let after = objects(&e, doc);
    assert!(after.contains(&key("Boss")), "the named one kept its key");
    assert!(after.contains(&key("extrude#1")) && after.contains(&key("extrude#2")));
    // the block is now the second unnamed extrude, the new one the first
    assert_eq!(tree["algo"]["lines"]["extrude#2"], 5);
    assert_eq!(tree["algo"]["lines"]["extrude#1"], 3);
    assert_eq!(tree["algo"]["lines"]["Boss"], 7);
}

/// A run that fails keeps the script and the part as the calls before the
/// failing one built it, and says the line and why.
#[test]
fn a_failing_script_keeps_what_built_before_its_line() {
    let mut e = Engine::new(0);
    let doc = algo_part(&mut e, PLATE);
    let broken = PLATE.replace(
        "holes.times do |i|",
        "raise \"Make the plate longer\" if length < 100\nholes.times do |i|",
    );
    let tree = set_script(&mut e, doc, &broken);
    let run = &tree["algo"]["run"];
    assert_eq!(run["outcome"], "failed", "{run}");
    assert_eq!(run["line"], 12);
    assert_eq!(english(&run["message"]), "Make the plate longer");
    assert_eq!(run["built_to"], 10, "the fillet's line built last");
    assert_eq!(
        tree["algo"]["script"],
        broken.as_str(),
        "the script is kept"
    );
    // the plate and its fillet stand; no hole was made
    assert!(of(&e, doc, "Plate").iter().any(|s| s.contains("solids: 1")));
    let made = objects(&e, doc);
    let hole = cad_engine::script::id_of_key("turn 1/extrude#1").0;
    assert!(!made.contains(&hole));
    // a syntax error builds nothing and names its line
    let tree = set_script(&mut e, doc, "part_number \"X\"\nx = (1 +\n");
    assert_eq!(tree["algo"]["run"]["outcome"], "failed");
    assert!(tree["algo"]["run"]["line"].as_u64().is_some());
    // fixed, it builds again
    built(&set_script(&mut e, doc, PLATE));
}

/// A failing run comes to the same part whatever ran before it: a body's
/// name and material from a `body` call past the failing line are not kept
/// from the last run that built.
#[test]
fn a_failing_run_is_the_same_part_after_a_run_that_built() {
    let broken = PLATE.replace(
        "holes.times do |i|",
        "raise \"Make the plate longer\" if length < 100\nholes.times do |i|",
    );
    let looks = |tree: &Value| -> Vec<(String, Option<String>)> {
        let bodies = tree["part"]["bodies"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        bodies
            .iter()
            .map(|b| {
                let label = b["label"].as_str().unwrap_or_default().to_owned();
                (label, b["material"].as_str().map(str::to_owned))
            })
            .collect()
    };
    let mut e = Engine::new(0);
    let fresh = algo_part(&mut e, &broken);
    let fresh = looks(&tree(&mut e, fresh));
    let after = algo_part(&mut e, PLATE);
    let named = looks(&tree(&mut e, after));
    assert_eq!(named, [("Plate".to_owned(), Some("Aluminium".to_owned()))]);
    let after = looks(&set_script(&mut e, after, &broken));
    assert_eq!(after, fresh, "the same as a part that never built");
    assert_eq!(fresh.len(), 1, "{fresh:?}");
    assert_eq!(fresh[0].1, None, "the material call did not run");
    // built again, it is named again
    let doc = algo_part(&mut e, PLATE);
    set_script(&mut e, doc, &broken);
    assert_eq!(looks(&set_script(&mut e, doc, PLATE)), named);
}

/// What a script makes that is no body (its sketches, planes and the like)
/// is made hidden, so the part shows its bodies; the bodies show.
#[test]
fn a_scripts_sketches_are_made_hidden() {
    let mut e = Engine::new(0);
    let doc = algo_part(
        &mut e,
        r#"part_number "H"
top = plane :xy, 10.mm, name: "Top"
a = sketch(top, name: "Square") { |s| s.rectangle([0, 0], [10, 10]) }
extrude a, 5.mm, name: "Block"
"#,
    );
    let tree = tree(&mut e, doc);
    let shown = |name: &str| tree["objects"][name]["visible"].as_bool();
    assert_eq!(shown("Square"), Some(false));
    assert_eq!(shown("Top"), Some(false));
    assert_eq!(shown("Block"), Some(true));
}

/// What a script declares, read without building: its arguments, the set,
/// its key, part number and description, and the refusals.
#[test]
fn a_declaration_is_read_and_its_part_number_held_to_every_argument() {
    let dir = scratch("algo-declared");
    let file = |name: &str, script: &str| {
        let path = dir.join(format!("{name}.{}", cad_brand::ALGO_EXT));
        std::fs::write(&path, script).unwrap();
        path
    };
    let plate = file("Plate", PLATE);
    let mut e = Engine::new(0);
    let declared = call(&mut e, "algo.declared", json!({"path": plate}));
    let names: Vec<&str> = declared["declared"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["length", "holes"]);
    assert_eq!(declared["part_number"], "PL-80-3");
    assert_eq!(declared["description"], "Plate 80 mm, 3 holes");
    assert!(declared["refused"].is_null(), "{}", declared["refused"]);
    // one set, one key, however its values are written
    let set = |e: &mut Engine, values: Value| {
        call(e, "algo.declared", json!({"path": plate, "values": values}))
    };
    let k = |v: &Value| v["key"].as_str().unwrap().to_owned();
    let default = k(&declared);
    assert_eq!(default, k(&set(&mut e, json!({"length": 80, "holes": 3}))));
    assert_eq!(default, k(&set(&mut e, json!({"length": 80.0000001}))));
    let longer = set(&mut e, json!({"length": 120}));
    assert_ne!(default, k(&longer));
    assert_eq!(longer["part_number"], "PL-120-3");
    // a part number that leaves an argument out is refused, naming it
    let lax = PLATE.replace(
        r#"part_number "PL-#{"%g" % length}-#{holes}""#,
        r#"part_number "PL-#{"%g" % length}""#,
    );
    let refused = call(&mut e, "algo.declared", json!({"path": file("Lax", &lax)}));
    assert_eq!(refused["refused"]["line"], 5);
    let message = text_of(&refused["refused"]["message"]).unwrap();
    assert!(message.contains("does not use: Holes"), "{message}");
    // and none at all
    let none = PLATE
        .lines()
        .filter(|l| !l.starts_with("part_number"))
        .collect::<Vec<_>>()
        .join("\n");
    let refused = call(
        &mut e,
        "algo.declared",
        json!({"path": file("None", &none)}),
    );
    assert!(
        text_of(&refused["refused"]["message"])
            .unwrap()
            .starts_with("Give the part a part number")
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A value its argument does not take is refused with a sentence naming the
/// argument and what it takes; the part stays as it was.
#[test]
fn an_argument_out_of_its_range_is_refused() {
    let mut e = Engine::new(0);
    let doc = algo_part(&mut e, PLATE);
    let before = ids(&e, doc);
    let refused = refused(
        &mut e,
        "algo.set_arguments",
        json!({"doc": doc, "values": {"holes": 12}}),
    );
    assert_eq!(refused, "Holes must be a whole number from 1 to 8, not 12.");
    let refused = refused_of(&mut e, doc, json!({"length": "long"}));
    assert_eq!(
        refused,
        "Length must be a length from 40 mm to 200 mm, not \"long\"."
    );
    let refused = refused_of(&mut e, doc, json!({"holes": 2.5}));
    assert!(
        refused.starts_with("Holes must be a whole number"),
        "{refused}"
    );
    assert_eq!(before, ids(&e, doc));
}

fn refused_of(e: &mut Engine, doc: DocId, values: Value) -> String {
    refused(
        e,
        "algo.set_arguments",
        json!({"doc": doc, "values": values}),
    )
}

/// A set of arguments built once per computer: the second
/// ask of the same set reads this computer's cache, another set builds.
#[test]
fn a_set_is_built_once_per_computer() {
    let dir = scratch("algo-sets");
    let file = dir.join(format!("Plate.{}", cad_brand::ALGO_EXT));
    std::fs::write(&file, PLATE).unwrap();
    let mut e = Engine::with_options(
        0,
        Options {
            results_cache: Some(dir.join("cache")),
            ..Options::default()
        },
    );
    let ask = |e: &mut Engine, values: Value| {
        call(
            e,
            "algo.result",
            json!({"path": file, "arguments": values, "have": []}),
        )
    };
    let first = ask(&mut e, json!({"holes": 4}));
    let cached = |v: &Value| v["arguments"]["cached"].as_bool().unwrap_or(false);
    assert!(!cached(&first));
    assert_eq!(first["arguments"]["part_number"], "PL-80-4");
    let again = ask(&mut e, json!({"holes": 4}));
    assert!(cached(&again));
    assert_eq!(again["arguments"]["key"], first["arguments"]["key"]);
    let other = ask(&mut e, json!({"holes": 5}));
    assert!(!cached(&other));
    // a set the script refuses is refused with its line and sentence
    let refused = refused(
        &mut e,
        "algo.result",
        json!({"path": file, "arguments": {"holes": 9}, "have": []}),
    );
    assert!(refused.contains("Holes must be"), "{refused}");
    let _ = std::fs::remove_dir_all(dir);
}

/// The engine's functions for scripts load, every tool's function and every
/// refused tool's is there, and a refused one says why at its line.
#[test]
fn every_tool_is_a_function_or_says_why_not() {
    use cad_tools::script::{functions, refused};
    let mut rt = cad_algo::Runtime::new(
        cad_algo::Limits::default(),
        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
    )
    .unwrap();
    let loaded = rt.load("functions", cad_engine::script::functions());
    assert!(loaded.outcome.is_ok(), "{:?}", loaded.outcome);
    let names: Vec<&str> = functions()
        .iter()
        .map(|f| f.name)
        .chain(refused().iter().map(|(n, _)| *n))
        .collect();
    let missing = rt.run(&format!("{names:?}.reject {{ |n| respond_to?(n, true) }}"));
    assert_eq!(missing.outcome.as_deref(), Ok("[]"));
    let mut e = Engine::new(0);
    let doc = algo_part(&mut e, PLATE);
    let tree = set_script(&mut e, doc, "part_number \"S\"\nimport \"bracket.step\"\n");
    let run = &tree["algo"]["run"];
    assert_eq!(run["line"], 2, "{run}");
    assert_eq!(
        english(&run["message"]),
        "A script reads no file: an algorithmic part is made by its script alone"
    );
}

/// The script `help algorithmic` shows is the plate these tests build, so
/// the help's example builds as written.
#[test]
fn the_helps_example_is_the_plate_and_builds() {
    let help = cad_script::algo::topic();
    let at = help.find("A script:\n\n").expect("the help's script") + "A script:\n\n".len();
    let end = at + help[at..].find("\n\n- ").expect("its end");
    let shown: String = help[at..end]
        .lines()
        .map(|l| l.strip_prefix("    ").unwrap_or(l))
        .map(|l| format!("{l}\n"))
        .collect();
    assert_eq!(shown, PLATE);
}

/// Where a tool takes bodies, a face the script found stands for the body it
/// is on ("a face of each"), as a click in the box takes it: a bar cut by a
/// plane, the piece found by its end face deleted, two blocks combined by a
/// face of the first.
#[test]
fn a_face_found_stands_for_its_body_where_bodies_are_taken() {
    let mut e = Engine::new(0);
    let doc = algo_part(
        &mut e,
        r#"part_number "F"
bar = sketch(:xy, name: "Bar Outline") { |s| s.rectangle([0, -5], [40, 5]) }
extrude bar, 10.mm, name: "Bar", merge: false
cut plane(:yz, 20.mm, name: "Middle"), find(kind: :face, x: 0.mm), name: "Halves"
delete_body find(kind: :face, x: 40.mm), name: "Half Gone"
a = sketch(:xy, name: "A Outline") { |s| s.rectangle([60, -5], [80, 5]) }
first = extrude a, 6.mm, name: "A", merge: false
b = sketch(:xy, name: "B Outline") { |s| s.rectangle([75, -5], [95, 5]) }
second = extrude b, 6.mm, name: "B", merge: false
combine first.faces(normal: :z).first, [second], name: "Joined"
"#,
    );
    let tree = tree(&mut e, doc);
    built(&tree);
    let bodies = tree["part"]["bodies"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        bodies.len(),
        2,
        "the half kept and the blocks joined: {bodies:?}"
    );
}

/// The algorithmic parts' showcase, the geometry case
/// `tests/visual/algo-every-function.json`, calls every function a script
/// has, and builds: a function added to the tools is added to it.
#[test]
fn the_showcase_calls_every_function_and_builds() {
    let case = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/visual/algo-every-function.json");
    let case: Value = serde_json::from_str(&std::fs::read_to_string(case).unwrap()).unwrap();
    let script = case["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|s| s["args"]["args"]["script"].as_str())
        .expect("the showcase's script")
        .to_owned();
    // a call: the name as a word of its own (not a method, a symbol or a
    // longer name's start), then a space or its arguments
    let code: String = script
        .lines()
        .map(|l| l.split('#').next().unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n");
    let called = |name: &str| {
        code.match_indices(name).any(|(at, _)| {
            let before = code[..at].chars().next_back();
            let after = code[at + name.len()..].chars().next();
            !before.is_some_and(|c| c.is_ascii_alphanumeric() || "_.:".contains(c))
                && matches!(after, Some(' ' | '('))
        })
    };
    let missing: Vec<&str> = cad_tools::script::functions()
        .iter()
        .map(|f| f.name)
        .filter(|n| !called(n))
        .collect();
    assert!(
        missing.is_empty(),
        "the showcase calls none of: {missing:?}"
    );
    let mut e = Engine::new(0);
    let doc = algo_part(&mut e, &script);
    let tree = tree(&mut e, doc);
    built(&tree);
    let errors: Vec<String> = tree["objects"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, o)| o.get("error").is_some_and(|v| !v.is_null()))
        .map(|(n, o)| format!("{n}: {}", o["error"]))
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
}

/// A set a release baked beside the script is read from the bake, the script
/// not run, while the script is the one baked; changed, the set is built
/// from the script again. A set the script refuses is not written, and the
/// answer says why.
#[test]
fn a_baked_set_is_read_while_its_script_is_the_one_baked() {
    let mut e = Engine::new(0);
    let dir = scratch("algo-bake");
    let path = dir.join("plate.volascript");
    std::fs::write(&path, PLATE).unwrap();
    let longer = json!({"length": 120});
    let result = |e: &mut Engine| {
        let r = call(e, "algo.result", json!({"path": path, "arguments": longer}));
        // the set it is, as the engine says it
        r["arguments"].clone()
    };
    let first = result(&mut e);
    assert_eq!(first["part_number"], "PL-120-3", "{first}");
    assert_eq!(first["baked"], Value::Null, "built from the script");
    assert_eq!(first["built"], 9, "its nine calls");
    let key = first["key"].as_str().expect("its key").to_owned();
    let out = dir.join(cad_files::baked_set_name(&key));
    let baked = call(
        &mut e,
        "algo.bake",
        json!({"path": path, "arguments": longer, "out": out}),
    );
    assert_eq!(baked["key"], key.as_str());
    assert_eq!(baked["bodies"], 1);
    assert!(baked.get("failed").is_none_or(Value::is_null), "{baked}");
    assert!(out.is_file());
    let read = result(&mut e);
    assert_eq!(read["baked"], true, "read from the bake");
    assert_eq!(read["built"], Value::Null, "no call built");
    assert_eq!(read["part_number"], "PL-120-3");
    // the script changed: the bake is of another, and is not read
    std::fs::write(&path, format!("{PLATE}# changed\n")).unwrap();
    assert_eq!(result(&mut e)["baked"], Value::Null);
    // a set the script refuses: nothing written, the answer says why
    let refused_out = dir.join("refused.vola");
    let refused = call(
        &mut e,
        "algo.bake",
        json!({"path": path, "arguments": {"holes": 12}, "out": refused_out}),
    );
    assert_eq!(
        english(&refused["failed"]["message"]),
        "Holes must be a whole number from 1 to 8, not 12."
    );
    assert!(!refused_out.exists());
    let _ = std::fs::remove_dir_all(dir);
}

/// A script's file has no name in it, so a use of it is called after the file
/// unless the app says what the part is called: in Imbrex's cache every file is
/// `item`.
#[test]
fn a_script_put_in_an_assembly_is_called_what_it_is_said_to_be() {
    let mut e = Engine::new(0);
    let dir = scratch("algo-called");
    let path = dir.join("item.vola");
    std::fs::write(&path, PLATE).unwrap();
    let info = call(&mut e, "doc.new", json!({"label": "Row", "assembly": true}));
    let doc = info["id"].clone();
    let mut insert = |source: Value| {
        call(
            &mut e,
            "assembly.insert",
            json!({"doc": doc, "source": source}),
        );
        let tree = call(&mut e, "doc.tree", json!({"doc": doc}));
        let last = tree["assembly"]["components"].as_array().unwrap().last();
        last.unwrap()["part"]["label"].clone()
    };
    assert_eq!(insert(json!({"path": path, "called": "Plate"})), "Plate");
    assert_eq!(insert(json!({"path": path})), "item", "its file's name");
    let _ = std::fs::remove_dir_all(dir);
}
