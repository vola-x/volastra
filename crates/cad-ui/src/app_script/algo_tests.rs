//! The Terminal's actions on an algorithmic part (hardened
//! in .17), through the app on its own engine: a new one made, its script
//! read, changed whole and by a piece, its arguments set, a failing run
//! answered as how it went, Undo taking a change back, and what does not
//! apply to it refused, each refusal saying what to do instead.

use super::tests::{ask, done, engine};
use super::*;

/// The reference's plate (`help algorithmic`).
const PLATE: &str = r#"arg :length, 80.mm, range: 40.mm..200.mm
arg :holes, 3, range: 1..8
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

fn refused(s: &mut AppState, action: &str, args: Value, doc: &str) -> String {
    let a = ask(s, action, args.clone(), Some(doc));
    assert!(!a.ok, "{action} {args} was not refused: {}", a.result);
    a.error.unwrap_or_default()
}

/// Made, read, changed whole and by a piece, its arguments set: each answer
/// says how the run went, its bodies and its part number.
#[test]
fn an_algorithmic_part_is_made_read_changed_and_set() {
    let mut s = engine();
    let made = done(&mut s, "doc.new", json!({"kind": "algorithmic"}), None);
    let p = made["name"].as_str().expect("a name").to_owned();
    let doc = Some(p.as_str());
    // it starts with a script that builds
    let got = done(&mut s, "algo.get", json!({}), doc);
    assert_eq!(got["run"], "built", "{got}");
    assert!(got["script"].as_str().unwrap().contains("part_number"));

    let set = done(&mut s, "algo.set", json!({"script": PLATE}), doc);
    assert_eq!(set["run"], "built", "{set}");
    assert_eq!(set["bodies"], json!(["Plate"]));
    assert_eq!(set["part_number"], "PL-80-3");
    assert_eq!(set["description"], "Plate 80 mm, 3 holes");
    let got = done(&mut s, "algo.get", json!({}), doc);
    assert_eq!(got["script"], PLATE);
    assert_eq!(got["values"], json!({"length": 80.0, "holes": 3}));
    let names: Vec<&str> = got["arguments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["length", "holes"]);
    assert_eq!(got["lines"]["Plate"], 7, "{}", got["lines"]);

    // a piece replaced, there once
    let set = done(
        &mut s,
        "algo.set",
        json!({"replace": "radius: 3.mm) }", "with": "radius: 4.mm) }"}),
        doc,
    );
    assert_eq!(set["run"], "built", "{set}");
    let got = done(&mut s, "algo.get", json!({}), doc);
    assert!(got["script"].as_str().unwrap().contains("radius: 4.mm) }"));

    let set = done(&mut s, "algo.arguments", json!({"holes": 5}), doc);
    assert_eq!(set["run"], "built", "{set}");
    assert_eq!(set["part_number"], "PL-80-5");
    let set = done(
        &mut s,
        "algo.arguments",
        json!({"values": {"length": 120}}),
        doc,
    );
    assert_eq!(
        set["part_number"], "PL-120-5",
        "a value not given keeps its own"
    );
    let mass = done(&mut s, "part.mass", json!({}), doc);
    assert_eq!(mass["bodies"].as_array().map(Vec::len), Some(1), "{mass}");

    // Undo takes the last change back
    done(&mut s, "edit.undo", json!({}), doc);
    let got = done(&mut s, "algo.get", json!({}), doc);
    assert_eq!(got["part_number"], "PL-80-5", "{got}");
}

/// What it cannot take is refused with a sentence saying what to do.
#[test]
fn what_an_algorithmic_part_cannot_take_is_refused_with_a_sentence() {
    let mut s = engine();
    let made = done(&mut s, "doc.new", json!({"kind": "algorithmic"}), None);
    let p = made["name"].as_str().expect("a name").to_owned();
    done(&mut s, "algo.set", json!({"script": PLATE}), Some(&p));
    let said = |s: &mut AppState, action: &str, args: Value| refused(s, action, args, &p);

    assert_eq!(
        said(
            &mut s,
            "algo.set",
            json!({"replace": "nowhere", "with": "x"})
        ),
        "That text is not in the script: algo.get shows it as it is now"
    );
    assert_eq!(
        said(
            &mut s,
            "algo.set",
            json!({"replace": "3.mm", "with": "4.mm"})
        ),
        "That text is in the script 2 times: give more of the text round it, so it is there once"
    );
    assert_eq!(
        said(&mut s, "algo.set", json!({"replace": "3.mm"})),
        "Say what goes in its place: with=…"
    );
    assert_eq!(
        said(
            &mut s,
            "algo.set",
            json!({"script": PLATE, "replace": "a", "with": "b"})
        ),
        "Give the whole script (script=@file), or replace=… with=…, not both"
    );
    assert_eq!(
        said(&mut s, "algo.arguments", json!({})),
        "Give each as name=value: its arguments are length, holes"
    );
    assert!(
        said(&mut s, "algo.arguments", json!({"width": 3}))
            .ends_with("has no argument width: its arguments are length, holes")
    );
    assert_eq!(
        said(&mut s, "algo.arguments", json!({"holes": 9})),
        "Holes must be a whole number from 1 to 8, not 9."
    );
    assert_eq!(
        said(
            &mut s,
            "feature.make",
            json!({"tool": "extrude", "distance": 5})
        ),
        cad_ui_refused("feature.make")
    );
    assert_eq!(
        said(&mut s, "variable.set", json!({"name": "w", "value": "3"})),
        cad_ui_refused("variable.set")
    );
    // on a part that is not algorithmic, the actions say how to make one
    let plain = done(&mut s, "doc.new", json!({}), None);
    let plain = plain["name"].as_str().unwrap().to_owned();
    let not = refused(&mut s, "algo.get", json!({}), &plain);
    assert!(
        not.ends_with("is not an algorithmic part: doc.new kind=algorithmic makes one"),
        "{not}"
    );
}

fn cad_ui_refused(action: &str) -> String {
    super::algo::refused(action).expect("refused").to_owned()
}

/// A run that fails is an answer saying how it went, not a refusal: the
/// script is kept, the part built up to the line before.
#[test]
fn a_failing_run_is_answered_with_its_line() {
    let mut s = engine();
    let made = done(&mut s, "doc.new", json!({"kind": "algorithmic"}), None);
    let p = made["name"].as_str().expect("a name").to_owned();
    let doc = Some(p.as_str());
    let broken = PLATE.replace(
        "holes.times do |i|",
        "raise \"Make the plate longer\" if length < 100\nholes.times do |i|",
    );
    let set = done(&mut s, "algo.set", json!({"script": broken}), doc);
    assert_eq!(set["run"], "failed", "{set}");
    assert_eq!(set["line"], 10);
    assert_eq!(set["message"], "Make the plate longer");
    assert_eq!(set["built_to"], 8);
    // the plate built, not named: the body call is after the line, and no
    // name is kept from an earlier run
    assert_eq!(set["bodies"], json!(["fillet#1"]));
    let got = done(&mut s, "algo.get", json!({}), doc);
    assert_eq!(got["script"], broken.as_str());
    // its argument past the line builds it
    let set = done(&mut s, "algo.arguments", json!({"length": 120}), doc);
    assert_eq!(set["run"], "built", "{set}");
}
