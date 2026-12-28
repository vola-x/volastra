//! A demonstration, an example and not a test: an algorithmic part's
//! arguments, each of a kind, free, limited or specified; its part number
//! worked out from them and forced to tell every one apart; each kind of
//! refusal as the user reads it; two sets written differently with one key;
//! the declarations read from a file alone, through the engine's own
//! program; and two sets that come to one part number refused, a hashing
//! script's too. Each check prints what it found and PASS or FAIL.
//!
//!     cargo run -p cad-engine --example algo_args -- <folder>

use cad_core::algo::{Declaration, clash};
use cad_engine::Engine;
use cad_protocol::envelope::Envelope;
use cad_protocol::framing::{read_frame, write_frame};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};

/// A script's header, and a knob under it.
const KNOB: &str = r##"# A control knob with a brass insert
arg :diameter, 32.mm, range: 20.mm..60.mm
arg :height,   18.mm
arg :grip,     :fluted, one_of: [:smooth, :fluted, :knurled]
arg :pointer,  true
arg :label,    "VOL"

part_number "KN-#{diameter.to_i}x#{height.to_i}-" \
            "#{grip[0].upcase}#{pointer ? "P" : ""}-#{label}"
description "Control knob, #{diameter.to_i} mm#{grip == :knurled ? ", knurled" : ""}"

outline = sketch(:xy) { |s| s.circle([0, 0], radius: diameter / 2) }
knob = extrude outline, height, name: "Knob"
"##;

fn call(e: &mut Engine, method: &str, p: Value) -> Result<Value, String> {
    e.handle(method, p)
        .map(|(v, _)| v)
        .map_err(|err| err.message)
}

fn verdict(ok: bool) -> &'static str {
    if ok { "PASS" } else { "FAIL" }
}

/// A new algorithmic part with `script` set: its id and its state.
fn part(e: &mut Engine, script: &str) -> (Value, Value) {
    let info = call(
        e,
        "doc.new",
        json!({"label": "Knob", "part": true, "algorithmic": true}),
    )
    .expect("a new part");
    let doc = info["id"].clone();
    let tree = call(e, "algo.set_script", json!({"doc": doc, "script": script})).expect("set");
    (doc, tree["algo"].clone())
}

/// What the run says, as the Script panel would put it under its line.
fn run_said(algo: &Value) -> String {
    match algo["run"]["outcome"].as_str() {
        Some("built") => "built".into(),
        _ => format!(
            "line {}: {}",
            algo["run"]["line"]
                .as_u64()
                .map_or("-".into(), |l| l.to_string()),
            algo["run"]["message"].as_str().unwrap_or_default()
        ),
    }
}

/// `script` with the knob's lines after its header replaced by `head`.
fn with_head(head: &str) -> String {
    format!("{head}\nk = extrude sketch(:xy) {{ |s| s.circle([0, 0], radius: 10.mm) }}, 5.mm\n")
}

fn main() {
    let folder = std::env::args().nth(1).expect("a folder to save in");
    let path = std::path::Path::new(&folder).join(format!("Knob.{}", cad_brand::ALGO_EXT));
    let mut e = Engine::new(0);

    println!("1. Board A's header, verbatim");
    let (doc, algo) = part(&mut e, KNOB);
    for d in algo["declared"].as_array().into_iter().flatten() {
        println!(
            "    {} \"{}\": {}, default {}, {}",
            d["name"].as_str().unwrap_or_default(),
            d["label"].as_str().unwrap_or_default(),
            d["kind"].as_str().unwrap_or_default(),
            d["default"],
            d["limit"]
        );
    }
    let kinds: Vec<&str> = algo["declared"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| d["kind"].as_str())
        .collect();
    println!(
        "    {}, part number {}, description {}, key {} {}",
        run_said(&algo),
        algo["part_number"],
        algo["description"],
        algo["key"],
        verdict(
            algo["part_number"] == json!("KN-32x18-FP-VOL")
                && kinds == ["length", "length", "text", "yes_no", "text"]
                && algo["description"] == json!("Control knob, 32 mm")
        )
    );
    let property = |e: &Engine| {
        e.docs[&serde_json::from_value(doc.clone()).unwrap()]
            .model
            .properties()
            .get("part_number")
            .map(|p| p.value.clone())
    };
    println!(
        "    the part's own part number: {:?} {}",
        property(&e),
        verdict(property(&e).as_deref() == Some("KN-32x18-FP-VOL"))
    );
    let r = call(
        &mut e,
        "property.set",
        json!({"doc": doc, "key": "part_number", "value": "OTHER"}),
    );
    println!(
        "    the part number typed over: {} {}",
        r.as_ref().err().map_or("set", String::as_str),
        verdict(r.is_err() && property(&e).as_deref() == Some("KN-32x18-FP-VOL"))
    );
    let (_, algo) = part(
        &mut e,
        &with_head(
            "arg :ratio, 2.0\narg :twist, 45.deg\narg :factor, 0.5\narg :count, 6\npart_number \"R#{ratio / 4}-#{twist}-#{factor}-#{count / 4}\"",
        ),
    );
    let kinds: Vec<&str> = algo["declared"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| d["kind"].as_str())
        .collect();
    println!(
        "    2.0, 45.deg, 0.5 and 6 are {kinds:?}; ratio / 4 and count / 4 in {} {}",
        algo["part_number"],
        verdict(
            kinds == ["number", "angle", "number", "whole"]
                && algo["part_number"] == json!("R0.5-45.0-0.5-1")
        )
    );

    println!("2. A choice comes back a symbol: grip == :knurled");
    let r = call(
        &mut e,
        "algo.set_arguments",
        json!({"doc": doc, "values": {"grip": "knurled", "pointer": false}}),
    );
    let algo = call(&mut e, "doc.tree", json!({"doc": doc})).expect("tree")["algo"].clone();
    println!(
        "    {:?}, part number {}, description {} {}",
        r.as_ref().map(|_| "set"),
        algo["part_number"],
        algo["description"],
        verdict(
            r.is_ok()
                && algo["part_number"] == json!("KN-32x18-K-VOL")
                && algo["description"] == json!("Control knob, 32 mm, knurled")
        )
    );

    println!("3. Values refused at the field, the part unchanged");
    let before = algo["values"].clone();
    for (what, values) in [
        ("outside its range", json!({"diameter": 70.0})),
        ("of the wrong kind", json!({"diameter": "big"})),
        ("not in its list", json!({"grip": "spiral"})),
        ("yes or no", json!({"pointer": "yes"})),
        ("an argument it does not have", json!({"width": 3})),
    ] {
        let r = call(
            &mut e,
            "algo.set_arguments",
            json!({"doc": doc, "values": values}),
        );
        println!(
            "    {what}: {} {}",
            r.as_ref().err().map_or("set", String::as_str),
            verdict(r.is_err())
        );
    }
    let algo = call(&mut e, "doc.tree", json!({"doc": doc})).expect("tree")["algo"].clone();
    println!(
        "    the values as they were: {}",
        verdict(algo["values"] == before)
    );

    let narrower = KNOB.replace("20.mm..60.mm", "20.mm..50.mm");
    call(
        &mut e,
        "algo.set_arguments",
        json!({"doc": doc, "values": {"diameter": 55.0}}),
    )
    .expect("55 mm taken");
    let tree = call(
        &mut e,
        "algo.set_script",
        json!({"doc": doc, "script": narrower}),
    )
    .expect("set");
    let listed = tree["algo"]["declared"].as_array().map_or(0, Vec::len);
    println!(
        "    a script edit no longer takes 55 mm: {}, {listed} arguments still listed {}",
        run_said(&tree["algo"]),
        verdict(tree["algo"]["run"]["outcome"] == json!("failed") && listed == 5)
    );
    let r = call(
        &mut e,
        "algo.set_arguments",
        json!({"doc": doc, "values": {"diameter": 45.0}}),
    );
    let algo = call(&mut e, "doc.tree", json!({"doc": doc})).expect("tree")["algo"].clone();
    println!(
        "    45 mm given then (the rest their defaults): {}, part number {} {}",
        run_said(&algo),
        algo["part_number"],
        verdict(r.is_ok() && algo["part_number"] == json!("KN-45x18-FP-VOL"))
    );

    println!("4. Scripts refused, as the Script panel says it");
    for (what, script) in [
        (
            "no part number",
            with_head("arg :width, 20.mm"),
        ),
        (
            "a part number that leaves out Pointer and Label",
            with_head(
                "arg :diameter, 32.mm\narg :pointer, true\narg :label, \"VOL\"\npart_number \"KN-#{diameter.to_i}\"",
            ),
        ),
        (
            "a choice two of whose values come to one",
            with_head(
                "arg :grip, :fluted, one_of: [:smooth, :fluted, :spiral]\npart_number \"KN-#{grip[0].upcase}\"",
            ),
        ),
        (
            "an argument after the first sketch",
            "arg :a, 1.mm\npart_number \"A#{a}\"\nk = extrude sketch(:xy) { |s| s.circle([0, 0], radius: 10.mm) }, 5.mm\narg :b, 2.mm\n".into(),
        ),
        (
            "a part number after the first sketch",
            "k = extrude sketch(:xy) { |s| s.circle([0, 0], radius: 10.mm) }, 5.mm\npart_number \"A\"\n".into(),
        ),
        (
            "a whole number given 2.5",
            with_head("arg :count, 2.5, kind: :whole\npart_number \"C#{count}\""),
        ),
        (
            "a range on text",
            with_head("arg :label, \"A\", range: 1..3\npart_number label"),
        ),
        (
            "a range written with three dots",
            with_head("arg :d, 5.mm, range: 1.mm...9.mm\npart_number \"D#{d}\""),
        ),
        (
            "an argument named as a function",
            with_head("arg :fillet, 2.mm\npart_number \"F#{fillet}\""),
        ),
        (
            "a default out of its range",
            with_head("arg :d, 70.mm, range: 20.mm..60.mm\npart_number \"D#{d}\""),
        ),
    ] {
        let (_, algo) = part(&mut e, &script);
        let refused = algo["run"]["outcome"] != json!("built");
        println!("    {what}: {} {}", run_said(&algo), verdict(refused));
    }
    let (_, algo) = part(&mut e, "# nothing yet\n");
    println!(
        "    an empty script needs no part number: {} {}",
        run_said(&algo),
        verdict(algo["run"]["outcome"] == json!("built"))
    );
    let (_, algo) = part(
        &mut e,
        &with_head(
            "arg :diameter, 32.mm\narg :height, 18.mm\npart_number \"KN-%04x\" % ((diameter * 7919 + height * 104729).to_i % 65536)",
        ),
    );
    println!(
        "    a part number that hashes every argument is taken: {}, {} {}",
        run_said(&algo),
        algo["part_number"],
        verdict(algo["run"]["outcome"] == json!("built"))
    );

    println!("5. One key for sets the same to the user");
    let script = with_head(
        "arg :width, 20.mm\narg :count, 6\narg :grip, :smooth, one_of: [:smooth, :knurled]\npart_number \"W#{width}-#{count}-#{grip}\"",
    );
    let (doc, _) = part(&mut e, &script);
    let key = |e: &mut Engine, values: Value| {
        call(e, "algo.declared", json!({"doc": doc, "values": values})).expect("declared")["key"]
            .clone()
    };
    let a = key(&mut e, json!({"width": 20, "count": 6, "grip": "smooth"}));
    let b = key(
        &mut e,
        json!({"width": 20.0, "count": 6.0, "grip": ":smooth"}),
    );
    let c = key(&mut e, json!({}));
    let d = key(&mut e, json!({"width": 20.0000001}));
    let other = key(&mut e, json!({"width": 21}));
    println!(
        "    20 and 20.0, 6 and 6.0, smooth and :smooth, defaults, 20.0000001: {a} {b} {c} {d}; 21: {other} {}",
        verdict(a == b && b == c && c == d && a != other)
    );
    call(
        &mut e,
        "algo.set_arguments",
        json!({"doc": doc, "values": {"width": 20.0}}),
    )
    .expect("set");
    let id = serde_json::from_value(doc.clone()).unwrap();
    let built = {
        let d = e.docs.get_mut(&id).unwrap();
        d.model.doc.attr("algo.stamp").cloned()
    };
    println!(
        "    the stamp keyed by the set: {} {}",
        built
            .as_ref()
            .map_or(Value::Null, |s| s["arguments"].clone()),
        verdict(built.is_some_and(|s| s["arguments"] == a))
    );

    let showing =
        call(&mut e, "algo.declared", json!({"doc": doc})).expect("declared")["key"].clone();
    let defaults = key(&mut e, json!({}));
    println!(
        "    with 20.0 showing, no values is the set showing, values the whole set: {showing} {defaults} {}",
        verdict(showing == a && defaults == a)
    );
    call(
        &mut e,
        "algo.set_arguments",
        json!({"doc": doc, "values": {"width": 25.0}}),
    )
    .expect("set");
    let showing =
        call(&mut e, "algo.declared", json!({"doc": doc})).expect("declared")["key"].clone();
    let defaults = key(&mut e, json!({}));
    println!(
        "    with 25 showing: {showing}, values {{}} still the defaults' {defaults} {}",
        verdict(showing == key(&mut e, json!({"width": 25})) && defaults == a)
    );

    println!("6. The declarations read from a file alone");
    let (doc, _) = part(&mut e, KNOB);
    call(&mut e, "doc.save", json!({"doc": doc, "path": path})).expect("saved");
    call(&mut e, "doc.close", json!({"doc": doc})).expect("closed");
    let mut fresh = Engine::new(0);
    let decl = call(&mut fresh, "algo.declared", json!({"path": path}));
    println!(
        "    a fresh engine, nothing open: {} arguments, part number {} {}",
        decl.as_ref()
            .map_or(0, |d| d["declared"].as_array().map_or(0, Vec::len)),
        decl.as_ref()
            .map_or(Value::Null, |d| d["part_number"].clone()),
        verdict(
            decl.as_ref().is_ok_and(
                |d| d["part_number"] == json!("KN-32x18-FP-VOL") && fresh.docs.is_empty()
            )
        )
    );
    let (meta, _) = cad_files::read_meta(&path).expect("its manifest");
    let props = cad_files::read(&path).expect("the file").properties;
    println!(
        "    the file's properties: part_number {:?}, description {:?} (kind {}) {}",
        props.get("part_number"),
        props.get("description"),
        meta.kind,
        verdict(props.get("part_number").map(String::as_str) == Some("KN-32x18-FP-VOL"))
    );
    let bin = std::env::var("CAD_ENGINE_BIN").unwrap_or_else(|_| "target/debug/cad-engine".into());
    match std::process::Command::new(&bin)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            let mut input = child.stdin.take().unwrap();
            let mut out = BufReader::new(child.stdout.take().unwrap());
            // its name, then the line that says it is ready
            let mut ready = String::new();
            while out.read_line(&mut ready).is_ok_and(|n| n > 0)
                && !ready.starts_with(cad_protocol::READY_SENTINEL)
            {
                ready.clear();
            }
            let ask = Envelope::Request {
                id: 1,
                method: "algo.declared".into(),
                params: json!({"path": path, "values": {"diameter": 40.0, "label": "TONE"}}),
                attachments: vec![],
            };
            write_frame(&mut input, &ask, &[]).expect("sent");
            let answer = loop {
                match read_frame(&mut out) {
                    Ok(f) => match f.envelope {
                        Envelope::Response { id: 1, result, .. } => break Ok(result),
                        Envelope::Error { id: 1, error } => break Err(error.message),
                        _ => continue,
                    },
                    Err(err) => break Err(err.to_string()),
                }
            };
            drop(input);
            let _ = child.wait();
            println!(
                "    the engine's own program, Diameter 40 mm and Label TONE: {} {}",
                answer
                    .as_ref()
                    .map_or_else(|e| e.clone(), |d| d["part_number"].to_string()),
                verdict(answer.is_ok_and(|d| d["part_number"] == json!("KN-40x18-FP-TONE")))
            );
        }
        Err(err) => println!("    the engine's own program: {bin} did not start ({err}) FAIL"),
    }

    println!("7. Two sets that come to one part number are refused");
    let decl = |e: &mut Engine, path: &std::path::Path, values: Value| -> Declaration {
        serde_json::from_value(
            call(e, "algo.declared", json!({"path": path, "values": values})).expect("declared"),
        )
        .expect("a declaration")
    };
    let a = decl(&mut fresh, &path, json!({"diameter": 32.0}));
    let b = decl(&mut fresh, &path, json!({"diameter": 32.4}));
    let same = decl(&mut fresh, &path, json!({"diameter": 32}));
    let said = clash(&a.declared, &a, &b).map(|t| t.english());
    println!(
        "    a value rounded into it, 32 mm and 32.4 mm: {} {}",
        said.as_deref().unwrap_or("no clash"),
        verdict(said.is_some() && clash(&a.declared, &a, &same).is_none())
    );
    let hashing = with_head(
        "arg :diameter, 32.mm, range: 20.mm..60.mm\narg :height, 18.mm\npart_number \"KN-%02d\" % ((diameter * 7 + height * 13).to_i % 50)",
    );
    let (doc, algo) = part(&mut e, &hashing);
    let base: Declaration = serde_json::from_value(
        call(&mut e, "algo.declared", json!({"doc": doc})).expect("declared"),
    )
    .expect("a declaration");
    let mut found = None;
    for tenth in 200..=600 {
        let d = f64::from(tenth) / 10.0;
        let other: Declaration = serde_json::from_value(
            call(
                &mut e,
                "algo.declared",
                json!({"doc": doc, "values": {"diameter": d}}),
            )
            .expect("declared"),
        )
        .expect("a declaration");
        if let Some(said) = clash(&base.declared, &base, &other) {
            found = Some(said.english());
            break;
        }
    }
    println!(
        "    a script that hashes its arguments (run {}): {} {}",
        run_said(&algo),
        found.as_deref().unwrap_or("no clash found"),
        verdict(found.is_some() && algo["run"]["outcome"] == json!("built"))
    );
}
