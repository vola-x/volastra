//! What the actions' own lines cannot say: how a sketch is drawn, how things
//! are picked, mated and valued, and how a program works with a user's
//! model. Every command in here was run as it is written.

use crate::elements::WORDS;
use crate::sketch::{DIMENSIONS, RELATIONS};
use cad_brand::{APP, APP_ID, DRAWING_EXT, PART_EXT, PDM};
use std::fmt::Write as _;

/// The topics help has besides the actions, each with its line.
pub const TOPICS: &[(&str, &str)] = &[
    ("sketches", "How a sketch is drawn"),
    ("picks", "How a face, an edge or anything else is named"),
    ("values", "Numbers, units and expressions"),
    ("mates", "How two components are mated"),
    (
        "drawings",
        "How a drawing is made: sheets, views, dimensions, notes, a bill of materials",
    ),
    (
        "merging",
        "How two branches of a part, an assembly or a drawing are merged, and who does what",
    ),
    (
        "show",
        "How to show the user how to do something, step by step, in the app",
    ),
    (
        "algorithmic",
        "An algorithmic part: how its script is written, and every function it has",
    ),
    (
        "freeform",
        "A part with no feature tree: converting, drawing into the Curves, editing a body",
    ),
];

/// A topic, whole.
pub fn topic(name: &str) -> Option<String> {
    let name = name.to_lowercase();
    let name = name.strip_suffix('s').unwrap_or(&name);
    let text = match name {
        "sketche" | "sketch" => sketches(),
        "pick" => picks(),
        "value" => VALUES.to_owned(),
        "mate" => MATES.to_owned(),
        "drawing" => DRAWINGS
            .replace("{part_ext}", PART_EXT)
            .replace("{drawing_ext}", DRAWING_EXT),
        "merging" | "merge" => MERGING.replace("{pdm}", PDM),
        "show" => crate::show_me::HOW.to_owned(),
        "algorithmic" | "algo" | "script" => crate::algo::topic(),
        "freeform" | "free" | "curve" => FREEFORM.to_owned(),
        _ => return None,
    };
    Some(text.replace("{cli}", APP_ID))
}

/// What the topics say, a passage at a time, each with its topic: what a
/// search looks in. Not the commands they show, nor the
/// two that are read whole (a guide's plan, an algorithmic part's script).
pub fn passages() -> Vec<(&'static str, String)> {
    let mut out = vec![];
    for (name, _) in TOPICS {
        if matches!(*name, "show" | "algorithmic") {
            continue;
        }
        let text = topic(name).unwrap_or_default();
        out.extend(
            text.lines()
                .filter(|l| !l.trim().is_empty() && !l.starts_with("  "))
                .filter(|l| !l.trim_end().ends_with(':'))
                .map(|l| (*name, l.trim().to_owned())),
        );
    }
    out
}

fn sketches() -> String {
    let mut out = String::from(SKETCHES);
    out.push_str("\nRelations, each an object of one, {\"parallel\": [\"a\", \"b\"]}:\n\n");
    for (word, _, _, of) in RELATIONS {
        let _ = writeln!(out, "- {word}: {of}");
    }
    let words: Vec<&str> = DIMENSIONS.iter().map(|(w, _)| *w).collect();
    let _ = write!(
        out,
        "\nDimensions, each an object of one, {{\"distance\": \"a\", \"value\": 40}}: {}. A distance is a line's length, or between two things. A value is on the side drawn, so nothing turns over; a negative distance_x, distance_y or angle says the other side itself, the second thing from the first. One line's angle is from x_axis to the way it was drawn, start to end. \"driving\": false makes a reference.\n",
        words.join(", ")
    );
    out.push_str(SKETCHES_AFTER);
    out
}

const MERGING: &str = r#"A part, an assembly or a drawing in {pdm} can have several branches. Merging takes what one branch changed since the two parted into another. What only one of them changed is taken by itself; only what both changed is a conflict, and only a conflict asks for anything.

  {cli} merge.branches                               what can be merged into the branch shown
  {cli} merge.begin from=longer-flange               the merge starts, and shows in the app
  {cli} merge.answer conflict=Flange take=from       the other branch's Flange, whole
  {cli} merge.answer conflict=Flange setting=Length take=into
                                                     one setting of it from the branch merged into
  {cli} merge.answer conflict=Holes take=both        what each branch changed of it
  {cli} merge.finish                                 the merged part, as any part is

into is the branch merged into, from the one merged. Every answer is the whole merge as it stands, as merge.state gives it: `left` counts the conflicts not resolved, `failing` lists what does not build in the merge though it does in its branch. A setting's `takes` is null until it is chosen.

- Which side is right is the user's to say. Resolve what they told you, or what follows from it; ask about the rest, naming the two values. merge.answer take=into or take=from with no conflict settles all that is left at once: only when they said so.
- `failing` after an answer: try the other side, or finish and put the feature right with feature.change.
- `uncommitted_changes_left_out` on a branch: a merge takes versions, so what the user has not committed there does not come with it. Tell them before you begin.
- `not_merged` names what that branch changed and a merge leaves out, such as its display states: tell the user, who can set them again in the merged part.
- In a part with several configurations a feature's conflict is one for all of them; a value that varies has one in each, resolved in every one that asks the same (`also_in`) with the first, and by itself after with configuration="80 mm". `configurations` says how many are left in each; merge.configuration shows another, and every one is built once all is resolved.
- An assembly's rows are its components, mates and component patterns. Its parts are not merged: a component asks which version of its part it uses. A component one branch deleted and the other mated asks whether it is kept; deleted, its mates go with it (`left_out`). `failing` names the mates that cannot be met together: finish, then change or delete one with mate.change or mate.delete.
- An algorithmic part's script is merged line by line: a conflict is a run of lines called by where it is ("Lines 12 to 15"), its text in `lines`, and take=both keeps what each branch changed. The merged script runs at each answer; `failing` says the line it fails at. Finish, then change the script with algo.set.
- A drawing is merged by sheet and by view. A view only one branch changed or added is taken with its dimensions; one both changed, or that one deleted, is a conflict. take=into and take=from keep that branch's view as it has it, dimensions too; take=both keeps the dimensions and notes each added. `sheets` says how many are left on each; merge.configuration shows another.
- Nothing else can change the document until merge.finish or merge.cancel.
- merge.finish does not commit, and there is no action that does. The merged part shows as one step of Undo: check it (doc.tree, picture), change what the user wants changed, then tell them to look it over and commit.
- The user sees the merge as you make it and may answer, finish or cancel it themselves: go by the last answer, not by what you did.
"#;

const FREEFORM: &str = r#"A part is in Features mode or in Freeform. In Freeform it is its bodies and its curves alone: no feature tree, no rollback bar, no sketches on planes. Every tool still runs, by feature.make as in Features mode, and folds into the bodies once it is done: a body it makes is named after the tool (Loft1) and the feature is gone. doc.tree says `mode`.

Converting:

  {cli} part.mode mode=free ask=true     what it would keep and what would go
  {cli} part.mode mode=free              every feature folded into the bodies, one step of Undo
  {cli} part.mode mode=features          back: the bodies stay, new features come after them

The curves of the sketches that show go into the Curves (body.show shows a sketch; keep names them instead); their relations and dimensions go. It is refused while the part has several configurations or the rollback bar is not at the end.

The Curves are all of a Freeform part's curves, one 3D sketch. doc.tree lists them under `curves`; sketch.get sketch=Curves says where each is, [x, y, z]. A tool takes one as Curves:Geo3, an end of one as Curves:Geo3.start.

sketch.make draws into the Curves (sketch.change sketch=Curves is the same), and makes a 3D sketch in Features mode with on=space:

- On a plane: on is a plane's name, or {"origin": [x, y, z], "normal": [x, y, z], "x": [x, y, z]}. Shapes are given [x, y] on it, every shape help sketches lists, and relations and dimensions are read on it as on a sketch. An ellipse becomes the exact control point curve it is.

  {cli} sketch.make on="Right Plane" shapes='[{"circle": [0, 300], "radius": 20, "name": "head"}]'
  {cli} sketch.make on='{"origin": [0, 0, 500], "normal": [0, 0.6, 0.8]}' shapes='[{"ellipse": {"centre": [0, 0], "major": 30, "minor": 18}}]'

- In space: no on. Shapes are given [x, y, z]: point, line, polyline, spline ({"points": [...], "degree": 3} by its control points, or {"through": [...]}), arc ({"start", "through", "end"}, or {"centre", "start", "end", "normal"}) and circle ({"centre", "radius", "normal"}).

  {cli} sketch.make shapes='[{"spline": {"through": [[0, 0, 0], [40, 10, 30], [80, 0, 60]]}, "name": "guide"}]'

Ends drawn at one place are joined, as on a plane. In space a curve has no horizontal or vertical, and a length is a distance. on_plane holds points and curves on the plane the request draws on; flow joins two ends as smoothly as two curves can meet (G3). Each request is one step of the part's Undo, as each gesture in the Curves is.

The Curves' own operations, each in a request of its own (sketch.change sketch=Curves):

- transform: {"curves": ["Geo1", "Geo2.end"], "move": [0, 0, 10], "rotate": {"axis": [0, 0, 1], "angle": 15}, "scale": 1.5, "about": [x, y, z], "copy": true}: about is their middle unless given, and copy leaves them and adds the copies.
- trim: [{"curve": "Geo3", "near": [x, y, z]}]: the piece near the point cut off where other curves cross it, seen square on to on (the Top Plane's way).
- fit: {"curves": ["Geo1", "Geo2"], "tolerance": 0.01, "degree": 3}: curves that run end to end made one control point curve.

join_curves=[["Geo1", "Geo2"]] makes curves that run end to end one curve, picked and built as one, and unjoin_curves parts them. project copies model edges into the Curves where they are, free of the model. delete takes curves away. body.show bodies='["Curves:Geo3"]' show=false hides a curve, as H does in the app, which changes nothing to save.

Bodies: feature.make makes them, its inputs the bodies, their faces and edges, and the Curves' curves. A loft or a boundary through curves makes a surface; knit closes surfaces into a solid. Faces and edges are numbered across the part, as in Features mode: Edge15, or Loft1:Edge15 where it must be Loft1's (element.list body=Loft1 lists its own).

  {cli} feature.make tool=loft profiles='["Curves:Geo0", "Curves:Geo1"]' result=surface

A body a tool made new and nothing changed since keeps a note of how (doc.tree's bodies say `made`): feature.get and feature.change name it by the body and reach that tool's values and picks, and the change folds in again, the body keeping its name and looks. feature.change with only the body's name builds it again from what it picks as they are now: after its curves move, the body follows them (the app's Update). A tool that changes a body, or takes one away, leaves no note.

Refused in Freeform: sketches on planes and faces (draw into the Curves), feature.roll, feature.move, feature.suppress, configurations, sheet metal, Split Surface and Projected Curve.
"#;

const SKETCHES: &str = r#"sketch.make draws a whole sketch at once. `on` is a plane by name (Front Plane, Top Plane, Right Plane, or one made) or a flat face (`help picks`). Coordinates are [x, y] in mm on that plane; the answer's `plane` says which way its x and y go in the model: on Top Plane x is X and y is Y, on Front Plane x is X and y is Z, on Right Plane x is Y and y is Z.

Shapes, each an object of one, with a `name` to call it by and `"construction": true` where it is:

- {"point": [x, y]}
- {"line": [[x, y], [x, y]]}
- {"polyline": [[x, y], [x, y], [x, y]], "closed": true}: its lines are name.1, name.2 and on
- {"rectangle": [[x, y], [x, y]]}, two corners, or {"rectangle": {"corner": [x, y], "size": [w, h]}}, or {"rectangle": {"centre": [x, y], "size": [w, h]}}: its lines are name.bottom, name.right, name.top, name.left; by its centre it has name.centre
- {"circle": {"centre": [x, y], "radius": r}}, or "diameter"
- {"arc": {"centre": [x, y], "radius": r, "from": 0, "to": 90}}, degrees, counter-clockwise; or {"arc": {"centre": [x, y], "start": [x, y], "end": [x, y]}}, counter-clockwise too; or {"arc": {"start": [x, y], "through": [x, y], "end": [x, y]}}
- {"ellipse": {"centre": [x, y], "major": a, "minor": b, "angle": 0}}
- {"slot": {"from": [x, y], "to": [x, y], "radius": r}}: its lines are name.1 and name.2, its ends name.start and name.end
- {"polygon": {"centre": [x, y], "radius": r, "sides": 6}}: its lines are name.1, name.2 and on, its circle name.circle
- {"spline": [[x, y], ...]}, a curve by its control points: it passes through the first and the last, and only near the rest; {"spline": {"points": [...], "degree": 5}}; or {"spline": {"through": [[x, y], ...]}}, a smooth curve that passes through every one
- {"text": "ABC", "at": [x, y], "height": 10, "angle": 0}: letters to extrude or cut, capitals `height` mm tall, the baseline starting at `at`; each letter's outlines are its curves, name.1.1, name.1.2 and on, outline by outline (IBM Plex Sans, the drawings' font)

Ends drawn at one place become one point (a spline's own two too), and a centre drawn on the origin is held there; centres drawn anywhere else are held to nothing. Draw at the size you mean: relations and dimensions then hold it.

Relations and dimensions name a curve by its name, a point of it as name.start, name.end or name.centre, a spline's control points as name.1, name.2 and on, and the sketch's own origin, x_axis and y_axis. A loose spline moves when what is round it does: dimension its control points.
"#;

const SKETCHES_AFTER: &str = r#"
`project` brings edges and vertices of the model in, held to the model: a list of picks, or {"pick": "Edge3", "name": "e", "construction": false}. They are construction unless it says false.

The answer's `defined` says whether the sketch is fully defined, how many ways it is still free (`under`), or that it says something twice (`over`, with which relations and dimensions). Make it fully defined unless the user wants it loose: a sketch that is not can be dragged out of shape, and one that is over-defined can fail when a value changes.

Curves that share an end are made tangent there by their names alone, {"tangent": ["a", "b"]}: that joins the ends too.

Once made, a sketch's curves are Geo0, Geo1 and on, and its relations and dimensions have numbers: sketch.get lists them. sketch.change uses those: {"sketch": "Base", "set": {"8": 60}} changes dimension 8, "delete": ["Geo4"] a curve, "remove": [5] a relation. A spline's control points are Geo0.1, Geo0.2 and on; an arc there runs counter-clockwise from its start to its end.

    {cli} sketch.make '{"on": "Top Plane", "name": "Base", "shapes": [{"rectangle": {"centre": [0, 0], "size": [80, 40]}, "name": "r"}], "dimensions": [{"distance": "r.bottom", "value": 80}, {"distance": "r.left", "value": 40}]}'
"#;

fn picks() -> String {
    let mut out = String::from(PICKS);
    for (word, what) in WORDS {
        let _ = writeln!(out, "- {word}: {what}");
    }
    out.push_str(PICKS_AFTER);
    out
}

const PICKS: &str = r#"Wherever an action takes a pick, it is one of:

- the name of a whole thing, as doc.tree lists it: "Base" (a sketch), "Top Plane", "Block" (a feature, or a body of that name)
- an element by the name element.list gives it: "Face3", "Edge7", "Vertex2"; a sketch's curve "Base:Geo0" (a point there is too), and a point of a curve "Base:Geo0.start", .end or .centre; the curve a Projected Curve makes "Wire:Edge1", by its edges only (its ends are not picked on their own: a plane normal to it takes the edge alone and stands at its start)
- what to find: {"find": {"form": "cylinder", "radius": 5}}

or a list of them. One region of a sketch of several is {"object": "Base", "inside": [x, y]}, a point in it (sketch.get lists the regions). A place on a face is {"element": "Face3", "at": [x, y, z]}. Where an input's picks each have a choice (how a surface meets the face beside an edge), it goes with the pick, {"element": "Edge7", "choice": "tangent"} (any element as a text names it: "Base:Geo0", "Curves:Geo2") or {"find": {...}, "choice": "tangent"}, or once for them all by its id, contact=tangent.

An element's name can be another's after the model changes. Find by what it is and where, or ask element.list just before.

A find takes any of these, all of which must be true of it:

"#;

const PICKS_AFTER: &str = r#"
    {cli} element.list kind=face normal=z largest=1
    {cli} feature.make '{"tool": "fillet", "edges": {"find": {"along": "z"}}, "radius": 5}'
"#;

const VALUES: &str = r#"Lengths are millimetres and angles degrees wherever a plain number is given. A text may carry its unit ("1 in", "30 deg") or be an expression. Begin it with = and it goes on following its variables; without, it is worked out once.

    {cli} variable.set name=width value=80
    {cli} variable.set name=height value="=width/2"
    {cli} feature.change feature=Block distance="=width/8"

A field that follows a variable changes with the variable, so change the variable (doc.tree lists them) rather than type over it.
"#;

const MATES: &str = r#"mate.make holds two components together. `first` moves onto `second`. A side is one of:

- "Plate<1>:Face3", an element of a component as element.list component="Plate<1>" names it
- "Plate<1>:Top Plane", a component's plane, axis or origin: Front Plane, Top Plane, Right Plane, X Axis, Y Axis, Z Axis, Origin
- "Top Plane", the assembly's own
- {"component": "Plate<1>", "find": {"form": "cylinder", "radius": 6}}, in the part's own frame: it must find one
- "Plate<1>" alone, for lock

Kinds: coincident (faces, edges, points, planes), concentric (cylinders, cones, round edges, axes), distance and angle (with `value`), parallel, perpendicular, tangent, lock (the two as they are).

A distance or an angle with `limits` ({"minimum": 0, "maximum": 90}, one end or both) lets the component move between them. Its `value` is then where the component is, and giving one moves it there.

`align` is aligned or anti_aligned; without it, whichever is nearer how they sit. For two faces that should touch, it is anti_aligned.

A mate that cannot be met with the others is taken back and says why. A component's `free` is how many ways it can still move: 0 is fully mated. Fix one component, and mate the rest to it.

    {cli} mate.make '{"kind": "concentric", "first": {"component": "Pin<1>", "find": {"form": "cylinder"}}, "second": {"component": "Plate<1>", "find": {"form": "cylinder"}}}'
    {cli} mate.make '{"kind": "distance", "value": 5, "first": "Pin<1>:Top Plane", "second": "Plate<1>:Top Plane"}'
"#;

const DRAWINGS: &str = r#"A drawing is a document like a part: doc.new kind=drawing of=<part or assembly> makes one, Standard 3 View on its first sheet unless views=none, and --doc names it ("Plate Drawing"). What it draws is saved before it is.

Places on a sheet are [x, y] in mm from its top left corner, y down; sheet.get says its size, its `room` (inside the border, clear of the title block) and its title block's fields. A view's `at` is the middle of what it draws. Inside a view, points are mm of the model from its origin as the view sees it, x right and y up (view.get's x, y and toward say which way those are in the model). Sheets, views, models and annotations share one count of ids; their names work too.

Views: view.make kind=front, back, top, bottom, left, right or isometric; standard3 lays out an empty sheet; projected, section and detail are made from another (from=). A section cuts along `cut`, two points in the view it cuts, or `through` a point `along` x or y, and is put on the side `direction` says, which is the side it is seen from. scale is the sheet's unless given; a detail's is twice its parent's.

Edges: view.elements lists what a view shows. Edge12 there is element.list's Edge12 of the part; in an assembly's view, Pin<1>:Edge12. Vertex3 is a corner; Edge12.centre, .start, .end, .top, .bottom, .left and .right are points of one. Where a name is asked, {"find": {...}} takes view.elements' words instead: kind, form, component, along, x, y, radius, length, near, within, largest, smallest, first. Numbers change as the model does: find again rather than keep them.

Dimensions, notes, marks and balloons follow the model. Without `at` each goes beside what it is on, clear of the rest: look at a sheet.picture, and annotation.move what is not where you want it. Dimensions and marks do not go on an assembly's lines yet: model.add the part too, and dimension a view of it.

A part's drawing (the part saved as Plate.{part_ext}):

    {cli} doc.new kind=drawing of=Plate views=none paper=A3
    {cli} --doc "Plate Drawing" view.make kind=top at='[110,100]'
    {cli} --doc "Plate Drawing" view.make kind=projected from="Drawing View1" direction=down
    {cli} --doc "Plate Drawing" view.make kind=section from="Drawing View1" through='[0,0]' along=y direction=right
    {cli} --doc "Plate Drawing" view.make kind=detail from="Drawing View1" centre='[40,20]' radius=8 at='[300,80]'
    {cli} --doc "Plate Drawing" view.elements "Drawing View1" form=circle
    {cli} --doc "Plate Drawing" dimension.make view="Drawing View1" on='{"find": {"along": "x", "largest": 1}}'
    {cli} --doc "Plate Drawing" dimension.make view="Drawing View1" on='{"find": {"along": "y", "largest": 1}}' side=left
    {cli} --doc "Plate Drawing" dimension.make view="Drawing View1" on='{"find": {"form": "circle"}}' tolerance=+0.1/0
    {cli} --doc "Plate Drawing" mark.make kind=centre_mark view="Drawing View1" on='{"find": {"form": "circle"}}'
    {cli} --doc "Plate Drawing" note.make text='NOTES:\n1. BREAK SHARP EDGES' at='[30,220]'
    {cli} --doc "Plate Drawing" sheet.change fields='{"title": "Plate", "part_number": "PL-001"}'
    {cli} --doc "Plate Drawing" drawing.check
    {cli} --doc "Plate Drawing" sheet.picture
    {cli} --doc "Plate Drawing" drawing.export path=Plate.pdf
    {cli} --doc "Plate Drawing" doc.save path="Plate Drawing.{drawing_ext}"

An assembly's: a bill of materials and balloons keyed to it.

    {cli} doc.new kind=drawing of=Assembly1 views=none
    {cli} --doc "Assembly1 Drawing" view.make kind=isometric at='[150,150]'
    {cli} --doc "Assembly1 Drawing" table.make kind=bom
    {cli} --doc "Assembly1 Drawing" balloon.make view="Drawing View1" on='["Plate<1>", "Pin<1>"]'
    {cli} --doc "Assembly1 Drawing" table.change table=4 rows='{"1": {"description": "Base plate"}}'

More sheets: sheet.make name=Details, then sheet=Details on view.make. drawing.check says what is wrong; sheet.picture shows what it looks like.
"#;

/// A part made from nothing, and an assembly, as the skill shows them.
const PART: &str = r#"    {cli} variable.set name=width value=80
    {cli} sketch.make '{"on": "Top Plane", "name": "Base", "shapes": [{"rectangle": {"centre": [0, 0], "size": [80, 40]}, "name": "r"}], "dimensions": [{"distance": "r.bottom", "value": "=width"}, {"distance": "r.left", "value": 40}]}'
    {cli} feature.make tool=extrude profile=Base distance=12 name=Block
    {cli} feature.make '{"tool": "fillet", "edges": {"find": {"along": "z"}}, "radius": 5}'
    {cli} sketch.make '{"on": {"find": {"normal": "z", "largest": 1}}, "name": "Hole", "shapes": [{"circle": {"centre": [0, 0], "diameter": 10}, "name": "c"}], "dimensions": [{"diameter": "c", "value": 10}]}'
    {cli} feature.make tool=extrude profile=Hole operation=cut end=through_all distance=-10
    {cli} body.material bodies=Block material=Aluminium
    {cli} part.mass
    {cli} variable.set name=width value=100
    {cli} picture
"#;

const ASSEMBLY: &str = r#"    {cli} doc.new kind=assembly
    {cli} --doc Assembly1 component.insert part=Plate
    {cli} --doc Assembly1 component.insert part=Pin
    {cli} --doc Assembly1 element.list component="Pin<1>"
    {cli} --doc Assembly1 mate.make '{"kind": "concentric", "first": {"component": "Pin<1>", "find": {"form": "cylinder"}}, "second": {"component": "Plate<1>", "find": {"form": "cylinder", "near": [0, 0, 0], "first": 1}}}'
    {cli} --doc Assembly1 mate.make '{"kind": "coincident", "align": "anti_aligned", "first": {"component": "Pin<1>", "find": {"normal": "-z"}}, "second": {"component": "Plate<1>", "find": {"normal": "z"}}}'
    {cli} --doc Assembly1 doc.tree
"#;

/// The skill: what an agent in a terminal is told. Kept short: an agent reads
/// all of it before it starts. Every tool by what it is for, what a part is
/// made with as commands to run, what agents got wrong; what one tool or
/// action takes, and all of an algorithmic part's, is asked for when it is
/// wanted.
pub fn skill() -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        "---
name: {APP_ID}
description: Read, make and change the parts, assemblies and drawings open in {APP}, the CAD app this terminal is part of (sketches, features, variables, configurations, materials, finishes, components, mates, drawings with views, dimensions and bills of materials, algorithmic parts written as a script, pictures, export). Use it for anything asked about the user's part, assembly, drawing or model.
---

# {APP}

This terminal is a panel of {APP}, a CAD app. The `{APP_ID}` command reads and changes the part or assembly the user has open, while they watch. Each change is one step they can undo.

    {APP_ID} doc.tree                 what is there, by name: start here
    {APP_ID} find engrave text        how to do what you have in mind, in your own words
    {APP_ID} tool.get extrude         what a feature tool takes, what each means, an example
    {APP_ID} help sketches            how a sketch is drawn; also picks, values, mates, drawings, freeform
    {APP_ID} help mate.make           one action, whole

Look a thing up when you come to it: find, then tool.get. Do not read all the help first. A refusal changes nothing and says what to give instead, so trying is safe.

## Making a part

1. Put the sizes that matter in variables.
2. sketch.make draws a closed outline on a plane or a flat face, drawn at its size, then dimensioned until `defined` says fully.
3. feature.make turns it into a shape. Do rounds, chamfers and shells last.
4. Read each answer: it lists the bodies made, changed and gone, and `operation` says whether it added or cut. Then `{APP_ID} picture` writes a PNG: look at it.

"
    );
    out.push_str(&PART.replace("{cli}", APP_ID));
    let _ = write!(
        out,
        "
## Commands

- Arguments are name=value, or one JSON object in single quotes. Quote a value with a space, a # or a bracket. Lengths are mm, angles degrees.
- Answers are JSON. Lists of what there is are text; `--json` makes them JSON too.
- A command is about the document this terminal is of. `--doc <name>` names another (doc.list). The terminal shows only while its document does, so doc.show and show=true take the user away from you.
- For many steps, write them to a file, a line each as {{\"do\": \"variable.set\", \"args\": {{...}}}}, and `{APP_ID} run steps.jsonl`: it stops at the first refused.

## What goes wrong

- An extrude goes the way its sketch's plane faces. On a face that is out of the body, so a cut from a sketch on a face needs a negative distance.
- Say operation=add or operation=cut: with neither, an extrude cuts where it starts inside a body and adds elsewhere. It changes every body it meets: only=[names] limits it, merge=false keeps it a body of its own.
- Face3 and Edge7 can be other faces and edges after a change. Pick by what it is, {{\"find\": {{\"normal\": \"z\", \"largest\": 1}}}}, and check what a find comes to with element.list, which takes the same words.
- A body is named after the feature that made it, then the last that changed it where the answer says `renamed`: body.rename first keeps a name.
- \"Its relations and dimensions cannot all hold\" means one says again what another does. A rectangle is level already, and one drawn by its centre on the origin is held there: two dimensions define it.
- Put a dimension on what was drawn at that size: a shape drawn far from its size can turn over as it is solved.

## The user's model

- Change what is there rather than make it again: variable.set, sketch.change, feature.change. Do not delete or rename the user's own features unless asked.
- edit.undo takes back the last step, the user's too if that was last (`undo` in doc.tree). A change finishes whatever the user has open, as OK does.
- Ask before you save, close, export over a file, or delete with break=true.
- A document of {PDM}'s that is not locked here cannot be changed: tell the user.
- Asked to merge two branches of a part or an assembly in {PDM}: `{APP_ID} help merging`.
- Asked how to do something (\"show me how …\"), show the user in the app instead of doing it: `{APP_ID} help show`.

## Feature tools

feature.make tool=<one of these>; feature.change changes one made. tool.get says what each takes.
"
    );
    for line in crate::tools::listed().lines() {
        match line.strip_prefix("  ") {
            Some(tool) => {
                let (id, what) = tool.split_once(' ').unwrap_or((tool, ""));
                let _ = writeln!(out, "- {id}: {}", what.trim());
            }
            None => {
                let _ = writeln!(out, "\n{line}:");
            }
        }
    }
    let _ = write!(
        out,
        "
There is no box, cylinder, sphere, helix, thread, wrap, rib or text tool: `{APP_ID} find <it>` says what to do instead.

## An assembly

The parts are saved first (`doc.save path=Plate.{PART_EXT}`). `--doc` is the name doc.new answers: Assembly1 the first time. `help mates` says how two components are held together; interference says which overlap.

"
    );
    out.push_str(&ASSEMBLY.replace("{cli}", APP_ID));
    let _ = write!(
        out,
        "
## A drawing, and a part written as a script

A drawing is a document like the rest: doc.new kind=drawing of=…, and --doc names it. `{APP_ID} help drawings` says how one is made; drawing.check and sheet.picture check it.

An algorithmic part is made by a script in Ruby with arguments of its own, for a part that comes in many sizes: doc.new kind=algorithmic, then algo.get, algo.set and algo.arguments. Read `{APP_ID} help algorithmic` before you write one, or change a part whose doc.tree says `algorithmic`: sketch.make, feature.make and variable.set are refused on it.

If the shell has no `{APP_ID}`, `\"${}\"` is the same command.
",
        crate::CLI_VAR
    );
    out
}
