//! A demonstration, an example and not a test: every tool's
//! function in its smallest call, each built or refused with the engine's
//! sentence, then some scripts, each saved as a part to look
//! at in the app (a plain part, so the app of today opens it).
//!
//!     cargo run -p cad-engine --example script_functions -- [folder]
//!     cargo run -p cad-engine --example script_functions -- --reference

use cad_core::ids::DocId;
use cad_engine::Engine;
use cad_engine::part::Upto;
use cad_engine::script;
use serde_json::json;

/// What every call below starts from: a block.
const BASE: &str = r#"part_number "T-1"
base = sketch(:xy, name: "Base") { |s| s.rectangle([0, 0], [60.mm, 40.mm]) }
block = extrude base, 20.mm, name: "Block"
"#;

/// A second body, beside the block.
const OTHER: &str = "other = extrude sketch(:xy) { |s| s.circle([60.mm, 20.mm], radius: 10.mm) }, 30.mm, merge: false\n";

/// A surface body.
const SURFACE: &str = "wall = extrude sketch(:xy) { |s| s.line([100.mm, 0], [140.mm, 0]) }, 10.mm, result: :surface\n";

/// A hole through the block.
const HOLE: &str = "h = extrude sketch(:xy) { |s| s.circle([10.mm, 10.mm], radius: 3.mm) }, 5.mm, operation: :cut, end: :through_all\n";

const CASES: &[(&str, &str, &str)] = &[
    (
        "revolve",
        "",
        "p = sketch(:xz) { |s| s.rectangle([70.mm, 0], [80.mm, 10.mm]) }\nrevolve p, :z, 90",
    ),
    ("fillet", "", "fillet block.edges(along: :z), 2.mm"),
    ("cut", "", "cut plane(:yz, 30.mm), block"),
    (
        "loft",
        "",
        "top = plane :xy, 50.mm\na = sketch(:xy) { |s| s.circle([100.mm, 0], radius: 10.mm) }\nb = sketch(top) { |s| s.circle([100.mm, 0], radius: 5.mm) }\nloft [a, b]",
    ),
    (
        "extrude",
        "",
        "extrude block.faces(normal: :z, z: 20.mm), 5.mm",
    ),
    (
        "boundary",
        "",
        "top = plane :xy, 30.mm\na = sketch(:xy) { |s| s.line([100.mm, 0], [140.mm, 0]) }\nb = sketch(top) { |s| s.line([100.mm, 10.mm], [140.mm, 10.mm]) }\nboundary [a, b]",
    ),
    (
        "velar",
        "",
        "delete_face block.faces(normal: :z, z: 20.mm)\nvelar find(kind: :edge, z: 20.mm)",
    ),
    (
        "knit",
        SURFACE,
        "b = extrude sketch(:xy) { |s| s.line([140.mm, 0], [140.mm, 30.mm]) }, 10.mm, result: :surface\nknit [wall, b], knit_result: :surface",
    ),
    (
        "sweep",
        "",
        "c = sketch(:xz) { |s| s.circle([100.mm, 0], radius: 3.mm) }\npath = sketch(:xy) { |s| s.line([100.mm, 0], [100.mm, 50.mm]) }\nsweep c, path",
    ),
    ("draft", "", "draft :xy, block.faces(normal: :x), 3"),
    ("shell", "", "shell block.faces(normal: :z, z: 20.mm), 2.mm"),
    (
        "projected_curve",
        "",
        "a = sketch(:xy) { |s| s.line([0, -10.mm], [60.mm, 50.mm]) }\nb = sketch(:xz) { |s| s.line([0, 0], [60.mm, 30.mm]) }\nprojected_curve [a, b]",
    ),
    ("thicken", SURFACE, "thicken wall, 2.mm"),
    (
        "offset_surface",
        "",
        "offset_surface block.faces(normal: :z, z: 20.mm), 5.mm",
    ),
    (
        "extend_surface",
        SURFACE,
        "extend_surface wall.edges(z: 10.mm), 5.mm",
    ),
    (
        "delete_face",
        "",
        "delete_face block.faces(normal: :x, x: 60.mm)",
    ),
    (
        "split_surface",
        "",
        "l = sketch(:xy) { |s| s.line([30.mm, -10.mm], [30.mm, 50.mm]) }\nsplit_surface l, block.faces(normal: :z, z: 20.mm)",
    ),
    ("axis", "", "axis block.edges(along: :z, first: 1)"),
    ("point", "", "point block.vertices(first: 1)"),
    ("plane", "", "plane :xy, 30.mm"),
    ("mirror", "", "mirror [block], :yz"),
    ("combine", OTHER, "combine block, other, combine: :subtract"),
    ("delete_body", OTHER, "delete_body other"),
    (
        "hole",
        "",
        "hole block.faces(normal: :z, z: 20.mm).first.at([15.mm, 15.mm, 20.mm]), 10.mm",
    ),
    (
        "linear_pattern",
        HOLE,
        "linear_pattern [h], :x, 15.mm, count: 3",
    ),
    ("circular_pattern", HOLE, "circular_pattern [h], :z, 4"),
    ("move_bodies", OTHER, "move_bodies other, dx: 10.mm"),
    ("scale", OTHER, "scale other, 2"),
    ("base_flange", "", "base_flange base"),
    ("import", "", "import"),
    ("bridge_curve", "", "bridge_curve"),
    ("mate", "", "mate"),
];

/// The .3 demonstration, rewritten with the real functions.
const PLATE: &str = r#"arg :length, 80.mm
arg :width, 50.mm
arg :thickness, 8.mm
arg :holes, 4
arg :hole_d, 6.mm
part_number "PL-#{length.to_i}x#{width.to_i}x#{thickness.to_i}-#{holes}x#{hole_d.to_i}"
outline = sketch(:xy, name: "Outline") { |s| s.rectangle([0, 0], [length, width]) }
plate = extrude outline, thickness, name: "Plate"
fillet plate.edges(along: :z), 4.mm

holes.times do |i|
  spot = sketch(:xy) { |s| s.circle([12.mm + i * 11.mm, width / 2], radius: hole_d / 2) }
  extrude spot, thickness, operation: :cut, end: :through_all
end

boss = sketch(:xy) { |s| s.circle([length + 30.mm, width / 2], radius: 10.mm) }
extrude boss, 20.mm, merge: false, name: "Boss"
body plate, name: "Plate", material: "Aluminium"
"#;

/// A loft through three written sections, a surface body.
const LOFT: &str = r#"arg :height, 60.mm
part_number "VS-#{height.to_i}"
middle = plane :xy, height / 2, name: "Middle"
top = plane :xy, height, name: "Top"
base = sketch(:xy, name: "Base") { |s| s.circle([0, 0], radius: 30.mm) }
waist = sketch(middle, name: "Waist") { |s| s.ellipse(centre: [0, 0], major: 20.mm, minor: 12.mm) }
crown = sketch(top, name: "Crown") { |s| s.circle([0, 0], radius: 25.mm) }
shell = loft [base, waist, crown], result: :surface, name: "Vase"
body shell, name: "Vase"
"#;

/// A revolve with a pattern of holes about its axis.
const WHEEL: &str = r#"arg :holes, 6
arg :radius, 50.mm
part_number "WH-#{holes}-#{radius.to_i}"
profile = sketch(:xz, name: "Profile") do |s|
  s.polyline([[10.mm, 0], [radius, 0], [radius, 8.mm], [20.mm, 8.mm], [20.mm, 20.mm], [10.mm, 20.mm]], closed: true)
end
hub = revolve profile, :z, 360, name: "Hub"
spot = sketch(:xy, name: "Spot") { |s| s.circle([radius * 0.7, 0], radius: 5.mm) }
hole = extrude spot, 10.mm, operation: :cut, end: :through_all, name: "Hole"
circular_pattern [hole], :z, holes, name: "Holes"
"#;

/// One body cut by another.
const BORED: &str = r#"part_number "BR-1"
base = sketch(:xy, name: "Base") { |s| s.rectangle(centre: [0, 0], size: [80.mm, 50.mm]) }
block = extrude base, 30.mm, name: "Block"
tunnel = sketch(:xz, name: "Tunnel") { |s| s.circle([0, 15.mm], radius: 10.mm) }
rod = extrude tunnel, 70.mm, end: :mid_plane, merge: false, name: "Rod"
combine block, rod, combine: :subtract, name: "Bored"
top = block.faces(normal: :z, z: 30.mm).first
fillet top, 3.mm
"#;

fn new_part(e: &mut Engine) -> DocId {
    let (v, _) = e
        .handle("doc.new", json!({"label": "Part", "part": true}))
        .expect("a new part");
    serde_json::from_value(v["id"].clone()).expect("its id")
}

/// Each body: its name, solid or surface, and how many faces.
fn bodies(e: &Engine, doc: DocId) -> Vec<String> {
    let d = &e.docs[&doc];
    d.bodies(Upto::Bar)
        .iter()
        .map(|b| {
            let t = &b.shape.topology;
            format!(
                "{} ({}, {} faces)",
                cad_engine::part::body_id_name(&d.model.doc, b.id).as_str(),
                if t.solids > 0 { "solid" } else { "surface" },
                t.faces.len()
            )
        })
        .collect()
}

fn verdict(ok: bool) -> &'static str {
    if ok { "PASS" } else { "FAIL" }
}

/// Each body's record, as `body:<id> {...}`.
fn records(e: &Engine, doc: DocId) -> Vec<String> {
    e.docs[&doc]
        .model
        .doc
        .attrs()
        .iter()
        .filter(|(k, _)| k.starts_with("body:"))
        .map(|(k, v)| format!("{k} {v}"))
        .collect()
}

fn main() {
    if std::env::args().any(|a| a == "--reference") {
        print!("{}", script::reference());
        return;
    }
    let folder = std::env::args().nth(1);
    println!("1. Every tool's function in its smallest call");
    let (mut built, mut refused) = (0, 0);
    for (name, before, call) in CASES {
        let mut e = Engine::new(0);
        let doc = new_part(&mut e);
        let source = format!("{BASE}{before}{call}\n");
        let r = script::run(&mut e, doc, &source, &json!({}));
        match &r.outcome {
            Ok(()) => {
                built += 1;
                println!("    {name}: built: {}", bodies(&e, doc).join(", "));
            }
            Err(err) => {
                refused += 1;
                println!("    {name}: REFUSED: {err}");
            }
        }
    }
    println!("    {built} built, {refused} refused");

    println!("2. The demonstrations");
    for (title, file, source) in [
        ("The plate of .3", "Plate", PLATE),
        (
            "A loft through three sections, a surface body",
            "Vase",
            LOFT,
        ),
        ("A revolve with a pattern", "Wheel", WHEEL),
        ("A cut of one body by another", "Bored", BORED),
    ] {
        let mut e = Engine::new(0);
        let doc = new_part(&mut e);
        let r = script::run(&mut e, doc, source, &json!({}));
        println!(
            "    {title}: {} in {:.1} ms (script {:.1} ms): {}",
            match &r.outcome {
                Ok(()) => "built".to_owned(),
                Err(err) => format!("FAILED: {err}"),
            },
            (r.script + r.building).as_secs_f64() * 1000.0,
            r.script.as_secs_f64() * 1000.0,
            bodies(&e, doc).join(", ")
        );
        if !r.printed.is_empty() {
            println!("      printed: {}", r.printed.trim_end());
        }
        let looks = records(&e, doc);
        if !looks.is_empty() {
            println!("      bodies' records: {}", looks.join("; "));
        }
        if let Some(folder) = &folder {
            let path = std::path::Path::new(folder).join(format!("{file}.{}", cad_brand::PART_EXT));
            match e.handle("doc.save", json!({"doc": doc, "path": path})) {
                Ok(_) => println!("      saved to {}", path.display()),
                Err(err) => println!("      not saved: {}", err.message),
            }
        }
    }

    println!("3. What a script is refused, and what it keeps");
    let mut e = Engine::new(0);
    let doc = new_part(&mut e);
    let run = |e: &mut Engine, source: &str| script::run(e, doc, source, &json!({}));
    let said = |r: &script::Report| {
        r.outcome
            .as_ref()
            .err()
            .map_or_else(|| "built".to_owned(), ToString::to_string)
    };
    let r = run(&mut e, "arg :scale, 2\npart_number \"S#{scale}\"\n");
    println!(
        "    an argument called as a function is: {} {}",
        said(&r),
        verdict(said(&r).contains("is the name of a function"))
    );
    let r = run(
        &mut e,
        &format!("{BASE}plane :xy, 5.mm, name: \"XY_Plane\"\n"),
    );
    println!(
        "    a feature called as the part's own plane: {} {}",
        said(&r),
        verdict(said(&r).contains("the part's own"))
    );
    let r = run(
        &mut e,
        &format!("{BASE}e = block.edges(along: :z, first: 1)\nfillet e, 2.mm\nfillet e, 1.mm\n"),
    );
    println!(
        "    an edge held past the fillet that took it: {} {}",
        said(&r),
        verdict(
            r.outcome.as_ref().err().and_then(|e| e.line()) == Some(6)
                && said(&r).contains("no longer on the part")
        )
    );
    let r = run(
        &mut e,
        &format!(
            "{BASE}p 1.in, sin(30), sqrt(16), vec(1, 2) + vec(0, 0, 3), atan2(1, 1)\nextrude sketch(:xy) {{ |s| s.circle(vec(cos(30) * 1.in, sin(30) * 1.in), radius: sqrt(16)) }}, 10.mm, merge: false\n"
        ),
    );
    println!(
        "    units and maths: {}, printed {} {}",
        said(&r),
        r.printed.trim_end().replace('\n', " | "),
        verdict(
            r.outcome.is_ok()
                && r.printed.contains("25.4")
                && r.printed.contains("Vec3(1.0, 2.0, 3.0)")
        )
    );
    let named = format!("{BASE}body block, name: \"Slab\", material: \"Steel\"\n");
    run(&mut e, &named);
    let with = records(&e, doc);
    run(&mut e, BASE);
    let without = records(&e, doc);
    println!(
        "    a body's name and material: {with:?}, gone with the call: {without:?} {}",
        verdict(with.len() == 1 && with[0].contains("Steel") && without.is_empty())
    );
    let r = run(
        &mut e,
        &format!(
            "{BASE}top = block.faces(normal: :z, z: 20.mm).first\nboss = sketch(top) {{ |s| s.circle([30.mm, 20.mm], radius: 8.mm) }}\nextrude boss, 10.mm\n"
        ),
    );
    let d = &e.docs[&doc];
    let tall = d
        .bodies(Upto::Bar)
        .iter()
        .flat_map(|b| b.shape.topology.vertices.iter().map(|p| p[2]))
        .fold(f64::MIN, f64::max);
    println!(
        "    a sketch on a face found: {}, the part as tall as 30: {tall:.3} {}",
        said(&r),
        verdict(r.outcome.is_ok() && (tall - 30.0).abs() < 1e-6)
    );
    let r = run(
        &mut e,
        "part_number \"R-1\"\ntwo = sketch(:xy) { |s| s.circle([0, 0], radius: 10.mm).circle([40.mm, 0], radius: 5.mm) }\nextrude two.region([40.mm, 0]), 7.mm, name: \"Small\"\n",
    );
    let faces: usize = e.docs[&doc]
        .bodies(Upto::Bar)
        .iter()
        .map(|b| b.shape.topology.faces.len())
        .sum();
    println!(
        "    a region of a sketch: {}, {} body of {faces} faces {}",
        said(&r),
        e.docs[&doc].bodies(Upto::Bar).iter().count(),
        verdict(
            r.outcome.is_ok() && faces == 3 && e.docs[&doc].bodies(Upto::Bar).iter().count() == 1
        )
    );
}
