//! An algorithmic part, as the command line's help and the skill tell of it: how one is made, read, changed and run, how
//! its script is written, and every function the script has. The reference
//! of the functions is the engine's too (`cad_engine::script`, the
//! Script panel's help): one text, made from the tool contracts
//! (`cad_tools::script`), so none says what the engine does not do.
//! Every example in here was run as it is written.

use crate::elements::WORDS;
use crate::sketch::SHAPES;
use cad_brand::PDM;

/// How an algorithmic part is made and changed from the command line, and
/// a script that builds. `{cli}` is the command.
const HOW: &str = r##"An algorithmic part is a part its script makes: a program in Ruby (mruby 4.1) that declares the part's arguments and calls a function for each sketch and feature. The same arguments always make the same part. Its file is the script alone, plain text.

    {cli} doc.new kind=algorithmic                          a new one, with a starting script, built
    {cli} --doc Part1 algo.get                              its script, its arguments and how the last run went
    {cli} --doc Part1 algo.set script=@plate.rb             the whole script, from a file, run
    {cli} --doc Part1 algo.set replace="radius: 3.mm" with="radius: 4.mm"   one piece of it replaced, run
    {cli} --doc Part1 algo.arguments length=120 holes=5     the values its arguments show, built

--doc names it as doc.new answered: "name": "Part1" here.

Write the script to a file and send it with script=@file: on one line, quotes and #{} are hard to get right. replace must be there once in the script; a value that starts with @ is read from a file, so pass one in JSON: '{"replace": "@x", "with": "@y"}'.

algo.set answers when the run ends: {"run": "built", "bodies": [...], "part_number": ...}, or {"run": "failed", "line": 12, "message": "..."}. A script that fails is kept, the part built up to the line before the failing one: fix it with another algo.set (algo.get shows it), or edit.undo. Each algo.set and algo.arguments is one step of Undo.

The script makes the part's sketches, features and bodies, so sketch.make, feature.make, variable.set, configuration.make, body.material and the like are refused on it. picture, measure, element.list, interference, part.mass, doc.export and doc.save work as on any part. Look at it with picture once it builds.

A script:

    arg :length, 80.mm, range: 40.mm..200.mm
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

- Every argument is declared first with arg, then base_number, base_description, part_number (required) and description; then the sketches and features. An argument is then a value by its name (length, holes).
- base_number is the part number of the part itself, whatever its arguments: write it without arguments. It is needed to add the part to {pdm}, where it is the part's part number. base_description describes the part itself there, also without arguments. part_number and description are for one set of arguments.
- part_number must change with every argument: two sets that differ in an argument it leaves out would share a part number, and that is refused. Write a length or a number in it with "%g" % length: 80 for 80 mm, 2.5 for 2.5 mm. Never length.to_i: it drops what is after the point, so 2.5 mm and 2.7 mm would share a part number.
- Lengths are millimetres and angles degrees: 80.mm is 80, so length * 2 and length / 2 are lengths too, and a bare number is mm. 45.deg is 45.
- A sketch is drawn at its size, by its shapes: s.rectangle([x, y], [x, y]) by two corners, or rectangle(centre: [x, y], size: [w, h]); s.circle(centre: [x, y], radius: r); s.polyline([[x, y], [x, y], [x, y]], closed: true); s.line([x, y], [x, y]); s.arc(centre: [x, y], radius: r, from: 0, to: 90); s.polygon(centre: [x, y], radius: r, sides: 6), r to its corners (a hexagon across flats f has r = f / 2 / cos(30)); s.slot(from: [x, y], to: [x, y], radius: r); s.ellipse(centre: [x, y], major: a, minor: b). On :xy, x is X and y is Y; on :xz, x is X and y is Z; on :yz, x is Y and y is Z.
- A sketch on a plane above the origin: top = plane :xy, 30.mm, then sketch(top) { ... }.
- A tool takes a sketch whole, every closed region of it; one region is sk.region([x, y]), a point inside it.
- A tool's function answers its feature: feature.faces(normal: :z, z: 6.mm), feature.edges(along: :z), feature.vertices find its own faces, edges and vertices; find(...) finds the whole part's. Each answers a list: .first is one.
- extrude goes the way its sketch's plane faces (+Z from :xy); a negative distance goes the other way. Say operation: :add or operation: :cut: with neither, it cuts where its sketch starts inside a body and adds elsewhere, so a wall drawn on the face a plate stands on is cut out of the plate. end: :through_all goes through everything. revolve, loft and sweep take operation: too.
- A hole goes on a place on a face: hole face.at([x, y, z]), depth, hole: :tapped, size: "M6". A row or a ring of copies: linear_pattern [feature], :x, spacing, count: 4; circular_pattern [feature], :z, count.
- A loft goes through sketches on planes one above the other: loft [a, b, c]. revolve profile, :z, 360 turns a sketch on :xz about the Z axis; draw it on the positive x side.
- Ruby's own: each, times, map, if, case, string interpolation "#{x}", methods with def. Nothing outside the script is in reach: no files, no network, no time.
"##;

/// What a script reads before the tools' functions: arguments, sketches,
/// queries, bodies, units and maths.
const REFERENCE: &str = r#"arg(name, default, range: nil, one_of: nil, label: nil, kind: nil): declares an argument the part is made with, its value the one showing, else default. Its kind is its default's: a length (32.mm), an angle (45.deg), a whole number (6), a number (0.5), text ("M6", or a symbol, :fluted) or yes or no (true); kind: :length, :angle, :number or :whole says it where the default does not. range: 20.mm..60.mm limits a number, one_of: [...] lists what it takes; label: is what a person reads, else the name written out. A value outside them is refused. No argument takes geometry, a file or another document. A name a function has is refused.

base_number(text): the part number of the part itself, which stands for every set of its arguments: refused where an argument changes it or where it is a set's part number too. Needed to add the part to {pdm}. Without arguments, the part number is used. base_description(text): the description of the part itself, in {pdm} too: refused where an argument changes it.

part_number(text): the part number of one set of arguments, worked out from the arguments: required, and refused unless every argument changes it (two parts that differ in one it leaves out would share a part number). description(text): the part's description. Both are the part's properties.

The arguments, numbers and descriptions come before the part's first sketch or feature: they are read without building the part.

sketch(on = :xy, name: nil) { |s| ... }: a sketch on :xy, :xz or :yz, a plane the script made, or a flat face it found; it answers a sketch, which a tool takes whole, or a region of it by a point in it: sk.region([x, y]). Its shapes, each with name: and construction: if wanted, written as the sketch command takes them:
{shapes}

find(**words): the faces, edges and vertices of the part as it stands, each an element with kind, form, position, direction, radius, length, area, made_by and body; a feature's or a body's own with feature.find, .faces, .edges, .vertices. The words, all of which must hold:
{words}
An element found is held to what it was: used after a call that changed it, it is refused. face.at([x, y, z]) is a place on it (where a hole goes); edge.meets(:tangent) says how a surface meets the face beside it.

A tool's function answers its feature: feature.body, feature.bodies, feature.find. A feature given where bodies are taken stands for the bodies it made or changed, and a face found for the body it is on; a sketch given where single curves are taken stands for each of its curves.

body(b, name:, material:, finish:): names a body and gives it a material or a finish from the library, by name. Taken out of the script, they go.

:xy, :xz, :yz are the standard planes, :x, :y, :z the axes, :origin the origin.

Units: millimetres and degrees inside: 10.mm, 2.cm, 1.m, 1.in, 45.deg, 1.rad. vec(x, y, z = 0) is a point or a vector, with +, -, *, dot, cross and length. sin, cos, tan take degrees; asin, acos, atan, atan2 give degrees; sqrt, pi.

"#;

/// Every function a script has, as a person reads it: [`REFERENCE`] with
/// the shapes and the query words filled in, then each tool's function
/// (`cad_tools::script::reference`).
pub fn reference() -> String {
    let words: Vec<String> = WORDS
        .iter()
        .map(|(w, what)| format!("- {w}: {what}"))
        .collect();
    let mut out = REFERENCE
        .replace("{shapes}", &SHAPES.join(", "))
        .replace("{words}", &words.join("\n"))
        .replace("{pdm}", PDM);
    out.push_str(
        "Each tool's function: what it takes by place, then by name. An option given by name \
         can change what it takes by place, as each says (with of: :bodies, a mirror takes its \
         bodies first); what is given by name is not taken by place.\n\n",
    );
    out.push_str(&cad_tools::script::reference());
    out
}

/// `help algorithmic`: how, then every function.
pub fn topic() -> String {
    let mut out = HOW.replace("{pdm}", PDM);
    out.push_str("\n# Every function\n\n");
    out.push_str(&reference());
    out
}
