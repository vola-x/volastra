//! Everything that can be asked, as a table. The app answers each by its id
//! (`cad-ui`'s `app_script`); the help, the reference and the skill are
//! made from it ([`crate::reference`]).

/// What an action is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    /// The app: no document named.
    App,
    /// A part or an assembly.
    Document,
    Part,
    Assembly,
    Drawing,
    /// Any document: a part, an assembly or a drawing.
    Any,
}

/// One argument.
#[derive(Clone, Copy, Debug)]
pub struct Arg {
    pub name: &'static str,
    /// What goes in it, in a word or two: `text`, `number`, `[x, y, z]`.
    pub takes: &'static str,
    pub required: bool,
    pub what: &'static str,
}

/// One thing that can be asked.
#[derive(Clone, Copy, Debug)]
pub struct Action {
    pub id: &'static str,
    /// The line in a list.
    pub what: &'static str,
    /// What else there is to know of it; empty where nothing.
    pub more: &'static str,
    pub of: Of,
    /// It changes the document (a step of its Undo): what is open there
    /// finishes first, and an Imbrex document not locked here refuses it.
    pub changes: bool,
    /// It changes only what shows: what is open finishes first, and it is
    /// done in a document that cannot be changed here too.
    pub shows: bool,
    /// What it takes besides its arguments, as its signature says it
    /// (what its tool does, an algorithmic part's arguments by name); empty
    /// where nothing.
    pub open: &'static str,
    pub args: &'static [Arg],
    /// What it answers.
    pub answers: &'static str,
}

pub(crate) const fn need(name: &'static str, takes: &'static str, what: &'static str) -> Arg {
    Arg {
        name,
        takes,
        required: true,
        what,
    }
}

pub(crate) const fn may(name: &'static str, takes: &'static str, what: &'static str) -> Arg {
    Arg {
        name,
        takes,
        required: false,
        what,
    }
}

impl Action {
    pub(crate) const fn new(id: &'static str, of: Of, what: &'static str) -> Action {
        Action {
            id,
            what,
            more: "",
            of,
            changes: false,
            shows: false,
            open: "",
            args: &[],
            answers: "",
        }
    }

    pub(crate) const fn changes(mut self) -> Action {
        self.changes = true;
        self
    }

    pub(crate) const fn shows(mut self) -> Action {
        self.changes = true;
        self.shows = true;
        self
    }

    pub(crate) const fn open(mut self) -> Action {
        self.open = "what the tool takes";
        self
    }

    /// It takes `what` besides its arguments, by names of its own.
    pub(crate) const fn open_to(mut self, what: &'static str) -> Action {
        self.open = what;
        self
    }

    pub(crate) const fn args(mut self, args: &'static [Arg]) -> Action {
        self.args = args;
        self
    }

    pub(crate) const fn more(mut self, more: &'static str) -> Action {
        self.more = more;
        self
    }

    pub(crate) const fn answers(mut self, answers: &'static str) -> Action {
        self.answers = answers;
        self
    }
}

/// The action called `id`.
pub fn find(id: &str) -> Option<&'static Action> {
    ALL.iter().find(|a| a.id == id)
}

/// An action's arguments with those named nearly right named as it takes
/// them: one for several or several for one (`tools` for `tool`), and `name`
/// for the thing the action is of (`configuration.show name=Long`), where
/// nothing else could be meant.
pub fn named_right(action: &Action, args: &mut serde_json::Value) {
    let Some(o) = args.as_object_mut() else {
        return;
    };
    let takes = |k: &str| action.args.iter().any(|a| a.name == k);
    let wrong: Vec<String> = o.keys().filter(|k| !takes(k)).cloned().collect();
    // what a tool takes is not the action's to name
    for k in wrong.iter().filter(|_| action.open.is_empty()) {
        let twin = action.args.iter().find(|a| {
            a.name.strip_suffix('s') == Some(k.as_str()) || k.strip_suffix('s') == Some(a.name)
        });
        let own = action
            .args
            .first()
            .filter(|a| k == "name" && a.required && a.takes == "name");
        if let Some(a) = twin.or(own).filter(|a| !o.contains_key(a.name))
            && let Some(v) = o.remove(k)
        {
            o.insert(a.name.to_owned(), v);
        }
    }
}

/// The headings the actions are listed under, in order, each with how its
/// actions' ids begin.
pub const GROUPS: &[(&str, &[&str])] = &[
    ("The app and its documents", &["find", "app.", "doc."]),
    (
        "Looking",
        &[
            "element.",
            "measure",
            "interference",
            "part.mass",
            "part.performance",
            "picture",
            "selection.",
        ],
    ),
    ("Sketches", &["sketch."]),
    ("Freeform: a part with no feature tree", &["part.mode"]),
    ("Features", &["tool.", "feature."]),
    ("Algorithmic parts: a part written as a script", &["algo."]),
    (
        "Variables and configurations",
        &["variable.", "configuration."],
    ),
    (
        "Bodies, materials and finishes",
        &["body.", "material.", "finish."],
    ),
    ("Display states", &["display_state."]),
    ("Assemblies", &["component.", "mate."]),
    crate::drawing::GROUPS[0],
    crate::drawing::GROUPS[1],
    ("Properties", &["property."]),
    (
        "Merging the branches of a part, an assembly or a drawing",
        &["merge."],
    ),
    ("Showing the user how", &["guide."]),
    ("Undo, and the app's own commands", &["edit.", "command."]),
];

pub const ALL: &[Action] = &crate::drawing::joined::<
    { MODELS.len() + crate::drawing::ACTIONS.len() },
>(MODELS, crate::drawing::ACTIONS);

const MODELS: &[Action] = &[
    // ------------------------------------------------- app and documents
    Action::new("app.info", Of::App, "What is running, and its versions")
        .answers("{app, version, api, engine, process}"),
    Action::new("find", Of::App, "Find what there is by words")
        .more("Say what you want in your own words: hollow, bevel, engrave text, clash. It looks in the feature tools, the actions, what help says, materials, finishes and the app's commands, says what to do where there is no such tool, and answers the best few, the best tool whole.")
        .args(&[need("words", "text", "any of them")])
        .answers("{found: [{kind, id, text}], more}"),
    Action::new("doc.list", Of::App, "The parts, assemblies and drawings open")
        .answers("[{doc, name, kind: part|assembly|drawing|algorithmic, path, changed, showing, open}]; open is the tool or sketch the user has open there; a drawing's `of` is what it draws"),
    Action::new("doc.tree", Of::Any, "What a part, an assembly or a drawing holds")
        .more(
            "Everything else names things as this lists them. A feature that does not build has `failing`, which says why.",
        )
        .answers(
            "a part: {features, bodies, planes, variables, configurations, properties, interface, undo}, interface what it offers other parts, its copies of theirs and, while it is edited in an assembly (command.run assembly.edit_in_context), what they offer it, each `item` what command.run interface.use takes, unless `refused` says why it cannot; an assembly: {components, mates, definition, variables, configurations, properties, undo}; a drawing: {sheets, views, models, standard, projection, units, variables, wrong, undo}",
        ),
    Action::new("doc.new", Of::App, "Make a new part, assembly or drawing")
        .more("It opens in a tab and has no file until doc.save. A drawing's first sheet is as its template has it; drawing.set and sheet.set change it after.")
        .args(&[
            may("kind", "part|assembly|drawing|algorithmic", "which (part); algorithmic: a part its script makes (help algorithmic)"),
            may("name", "text", "what to call it until it is saved (Part1 and on); not a drawing's"),
            may("show", "true", "show it to the user"),
            may("of", "name or number", "a drawing: the open part or assembly it draws; without, a blank one"),
            may("template", "name", "a drawing: its sheet template (template.list; the standard's own)"),
            may("paper", "A4|A3|A2|A1|A0|ANSI A to ANSI E|custom", "a drawing: its first sheet's (as Settings has it)"),
            may("orientation", "landscape|portrait", "a drawing: its first sheet's (landscape)"),
            may("custom", "[w, h]", "a drawing on custom paper: its size, mm"),
            may("views", "standard3|none", "a drawing: the standard three views, scaled to fit, or none yet (standard3)"),
        ])
        .answers("{doc, name, kind, path, changed, showing}; a drawing's sheet and views too"),
    Action::new("doc.open", Of::App, "Open a file")
        .more("A part, an assembly, a drawing (what it draws opens with it), or a STEP file. A STEP file makes a new part with its Import open: the next change finishes it.")
        .args(&[
            need("path", "path", "the file"),
            may("show", "true", "show it to the user"),
        ])
        .answers("{doc, name, kind, path, changed, showing}"),
    Action::new("doc.show", Of::Any, "Show a document to the user")
        .more("Nothing else switches the user's tab."),
    Action::new("doc.save", Of::Any, "Save")
        .more(
            "With another path than its own it is saved there from then on, as Save As does. A part must have a file before it goes into an assembly, and what a drawing draws must before the drawing is saved; those changed are saved with it. A document of the product data server's is saved to this computer, never committed.",
        )
        .args(&[
            may("path", "path", "where; needed the first time"),
            may("copy", "true", "write a copy to path: the document keeps its own file and name, its unsaved changes still unsaved (a part or an assembly)"),
            may("replace", "true", "write over a file that is there"),
            may(
                "parts",
                "all|none",
                "an assembly: also save its parts that have changed (none)",
            ),
        ])
        .answers("{doc, name, kind, path, changed, showing}"),
    Action::new("doc.close", Of::Any, "Close a document")
        .more("Refused while it has unsaved changes.")
        .args(&[may("discard", "true", "lose its unsaved changes")]),
    Action::new("doc.export", Of::Document, "Write STEP, STL, 3MF or a flat DXF")
        .more("An assembly is written as STEP. A flat DXF is a sheet metal body's.")
        .args(&[
            need("path", "path", "the file to write"),
            may(
                "format",
                "step|stl|3mf|dxf",
                "as the file's name ends, where this is not given",
            ),
            may("bodies", "names", "which bodies (all)"),
            may("quality", "coarse|standard|fine", "of a mesh (standard)"),
            may("per_body", "true", "STL: a file for each body"),
            may("replace", "true", "write over files that are there"),
        ])
        .answers("{files, bodies, skipped}"),
    // ------------------------------------------------------------ looking
    Action::new(
        "element.list",
        Of::Document,
        "Faces, edges and vertices, by what they are and where",
    )
    .more(
        "With no arguments, all of them. In an assembly, component says whose, and lengths are in that part's own frame.",
    )
    .args(FIND)
    .answers(
        "[{element, form, body, area, length, radius, normal|along, position, box, made_by}]",
    ),
    Action::new("measure", Of::Part, "What an element or a body is, or how far two are apart")
        .args(&[
            need("a", "element, find or body", "a face, an edge or a vertex, or a body by name; a curve's edge or vertex as Projected Curve1:Edge1"),
            may("b", "element, find or body", "another"),
        ])
        .answers("one: as element.list says it, or a body's {body, volume, area, centre}; two: {distance, between, angle, a, b}, and two bodies 0 apart their overlap, in mm3"),
    Action::new("interference", Of::Document, "Which bodies or components overlap: clash, collision, clearance")
        .more("A part's solid bodies, or an assembly's components at its top level: a sub-assembly is one, and nothing inside a component is compared with the rest of it. Hidden ones too; none left out of the configuration. Many take some seconds; when not all are compared, the answer says what to go on from.")
        .args(&[
            may("among", "names", "bodies or components. One: against every other; several: against one another (all of them)"),
            may("near", "number", "also those this close or closer, touching ones too; 0 only those that touch (none)"),
            may("from", "number", "where to go on from, as an answer said"),
        ])
        .answers("{interferences: [{a, b, overlap, box, bodies: [{a, b, overlap}], more_bodies} or {a, b, distance, between}], compared, not_compared: [{a, b, why}]}, overlap in mm3; two components' bodies that overlap, the most first; a pair not compared (one taking too long) is in not_compared, not in interferences or the count"),
    Action::new(
        "part.mass",
        Of::Part,
        "Volume, area, centre and mass of each body",
    )
    .more("A solid with no material has no mass, and then the part's mass is not said: no_material names those solids. A surface has no volume, so no mass unless one is typed for it in Mass Properties: surfaces_not_weighed names those, and the part's mass is the rest's.")
    .answers("{bodies: [{body, material, volume, area, centre, mass}], mass, no_material, surfaces_not_weighed}, in mm and kg"),
    Action::new(
        "part.performance",
        Of::Part,
        "Each feature's rebuild time, and how many triangles draw each body",
    )
    .more("The part is rebuilt whole, each feature, sketch and plane timed, as Part Performance's Time Rebuild does: as long as a Rebuild takes. Nothing of the part changes. Features build side by side where they can, so their times added up are more than the rebuild's.")
    .answers("{total, added, features: [{feature, seconds, failed}], triangles, bodies: [{body, triangles}]}, the features slowest first, in s"),
    Action::new("picture", Of::Document, "A picture of the model, as a PNG file")
        .more("Look at it to check what you made. It shows the bodies in their materials and finishes unless you ask otherwise here: the user's own Edges, Render, Shadows and Ground change nothing in it, and planes are not in it, nor sketches unless sketches says so. For any other angle, turn the user's view (command.run view.rotate_right, view.fit and the like) and take view=camera.")
        .args(&[
            may(
                "view",
                "isometric|front|back|left|right|top|bottom|camera",
                "from where; camera is as the user looks at it (isometric)",
            ),
            may("look", "materials|plain|zebra", "how the faces are drawn (materials)"),
            may("edges", "true|false", "the bodies' edges (true)"),
            may("shadows", "true", "shadows, and corners darkened"),
            may("ground", "true", "a floor under it, to catch shadows"),
            may(
                "sketches",
                "true",
                "the Curves and the sketches shown, as the view draws them; with no body, the picture is of them alone",
            ),
            may(
                "section",
                "plane or {plane, offset, flip}",
                "cut away in front of a plane of a part, the side its normal points to; offset mm along it; flip cuts the other side away",
            ),
            may("size", "number", "pixels square (1024)"),
            may("path", "path", "where to write it (a temporary file)"),
            may("replace", "true", "write over a file that is there"),
        ])
        .answers("{path, of, size}"),
    Action::new("selection.get", Of::Document, "What the user has selected")
        .answers("[name, or element, or name:element]"),
    Action::new("selection.set", Of::Document, "Select for the user")
        .more("Shows the user what you mean. With no items, selects nothing. Refused while the user has a tool open: a pick would go into it.")
        .args(&[may("items", "picks", "what")])
        .answers("what is selected then"),
    // ----------------------------------------------------------- sketches
    Action::new("sketch.make", Of::Part, "Make a sketch, drawn and dimensioned")
        .changes()
        .more("help sketches says how.")
        .args(SKETCH_MAKE)
        .answers(
            "{sketch, shapes: {name: Geo}, defined: {state: fully|under, free}, plane: {origin, x, y, normal}}",
        ),
    Action::new("sketch.get", Of::Part, "A sketch, whole")
        .more("A 3D sketch, and the Curves in Freeform, are said in space: its shapes' points [x, y, z], a relation read on a plane with `on`, curves joined into one with the same `joined`.")
        .args(&[need("sketch", "name", "the sketch; in Freeform, Curves")])
        .answers("{sketch, shapes, relations, dimensions, defined, plane, regions}; a 3D sketch {sketch, space: true, shapes, relations, dimensions, defined}"),
    Action::new("sketch.change", Of::Part, "Add to a sketch, and change its dimensions")
        .changes()
        .args(SKETCH_CHANGE)
        .answers("as sketch.make"),
    // ----------------------------------------------------------- freeform
    Action::new("part.mode", Of::Part, "Convert the part to Freeform, or back to Features")
        .changes()
        .more("help freeform says how a part in Freeform is modelled. To Freeform, every feature folds into the bodies it made and the curves of the sketches that show go into the Curves, all in one step of Undo; relations, dimensions and links to variables go. Refused while the part has several configurations or the rollback bar is not at the end. Back to Features, the bodies stay as they are and new features are added after them.")
        .args(&[
            need("mode", "free|features", "which"),
            may("keep", "names", "to Freeform: the sketches and curves whose curves go into the Curves (those that show)"),
            may("ask", "true", "to Freeform: only answer what it would keep and what would go, changing nothing"),
        ])
        .answers("{mode, curves, kept: {bodies, curves, planes, axes, points, display_states}, gone: {features, relations, sketches, variable_links, sheet_metal}}: kept.curves are those brought into the Curves from the sketches, and gone.sketches those whose curves go; to Features {mode}"),
    // ----------------------------------------------------------- features
    Action::new("tool.list", Of::App, "The feature tools there are, by what each is for").answers("[{tool, title, what}]"),
    Action::new("tool.get", Of::App, "What feature tools are for and take, with an example")
        .more("Each tool's inputs, values and options are its own. * is what it starts as; what is only with something else given comes under `With`.")
        .args(&[need("tool", "names", "the tools")])
        .answers("{tool, title, what, mind, example, inputs: [{id, takes, how_many}], params: [{id, unit, default}], options: [{id, choices, default, tips}]}"),
    Action::new("feature.make", Of::Part, "Make a feature")
        .changes()
        .open()
        .more(
            "Besides tool and name it takes what tool.get lists, by id. One that does not build is taken back, and the reason answered. An extrude goes the way its sketch's plane faces (along direction, where one is given), and with its distance below 0 the other way; -1 turns one that ends at a face or a vertex round. A plane square to a curve is at the curve's start, unless a point of the curve is picked too. An extrude, revolve, sweep, loft or thicken cuts or merges into every body it meets, or into those `only` names; a linear or circular pattern's or a mirror's copies of features cut or merge into every body they meet as what they copy does, or into those its `only` names; and a hole cuts every body its bores meet, or those `only` names.",
        )
        .args(&[
            need("tool", "text", "the tool"),
            may("name", "text", "what to call it"),
        ])
        .answers("{feature, bodies, params, operation, made, changed, gone, renamed, failing}, and where it says: came_to: [{pick, met, problem}], note; a surface off an edge or a guide by more than 0.01 mm is a problem there, the most it is off by"),
    Action::new("feature.get", Of::Part, "A feature, with what it was made from")
        .args(&[need("feature", "name", "the feature")])
        .answers("{feature, tool, and its inputs, values and options by id}"),
    Action::new("feature.change", Of::Part, "Change a feature")
        .changes()
        .open()
        .more("Give only what changes, by the ids feature.get lists. only=[] lets it reach every body again. An Import's bodies are those it keeps, named as they are now; one left out comes back by edit.undo or in the app. Each change builds the features after it again: for many changes to an early feature of a long part, feature.roll after it first, and to end after.")
        .args(&[
            need("feature", "name", "the feature"),
            may("name", "text", "what to call it"),
        ])
        .answers("{feature, bodies, params, operation, made, changed, gone, renamed, failing}"),
    Action::new("feature.delete", Of::Part, "Delete features and sketches")
        .changes()
        .args(&[
            need("features", "names", "which"),
            may("break", "true", "even where others then fail"),
        ])
        .answers("{broke, bodies}"),
    Action::new("feature.suppress", Of::Part, "Leave features out of the build, or put them back")
        .changes()
        .args(&[
            need("features", "names", "which"),
            may("suppress", "true|false", "false puts them back (true)"),
        ])
        .answers("{suppressed, bodies, failing}"),
    Action::new("feature.move", Of::Part, "Move a feature in the tree")
        .changes()
        .args(&[
            need("feature", "name", "the feature"),
            may("after", "name", "the one it goes after (the start)"),
        ])
        .answers("{feature, bodies, failing}"),
    Action::new("feature.rename", Of::Part, "Rename a feature, sketch, plane or axis")
        .changes()
        .args(&[
            need("feature", "name", "which"),
            need("name", "text", "what to call it"),
        ]),
    Action::new("feature.roll", Of::Part, "Move the rollback bar")
        .changes()
        .args(&[need(
            "after",
            "name|start|end",
            "the feature it goes after",
        )])
        .answers("{after, failing}"),
    // ------------------------------------------------ algorithmic parts
    Action::new("algo.get", Of::Part, "An algorithmic part's script, its arguments and how its last run went")
        .more("help algorithmic says how a script is written, and every function it has.")
        .answers("{script, arguments: [{name, kind, default, range, one_of, label}], values, base_number, base_description, part_number, description, run: {state: built|failed|stopped, line, message, built_to}, lines: {feature: line}}"),
    Action::new("algo.set", Of::Part, "Change an algorithmic part's script, and run it")
        .changes()
        .more("The whole script, or one piece of its text replaced by another (the piece must be there once). It answers when the run ends. A script that fails keeps the part as built up to the failing line: fix it with another algo.set. One step of Undo.")
        .args(&[
            may("script", "text", "the whole script"),
            may("replace", "text", "a piece of the script, there once"),
            may("with", "text", "what goes in its place"),
        ])
        .answers("{run: built, bodies, part_number, description} or {run: failed, line, message, built_to}"),
    Action::new("algo.arguments", Of::Part, "Set the values of an algorithmic part's arguments")
        .changes()
        .more("Each argument as name=value: algo.arguments length=120 holes=5. A length is in mm, an angle in degrees, then text, or true or false. The part is built again with them; any not given keeps its value. A value the script does not take is refused, saying why.")
        .open_to("name=value for each argument")
        .args(&[may("values", "{name: value}", "the same, as one object")])
        .answers("as algo.set"),
    // --------------------------------------- variables and configurations
    Action::new("variable.set", Of::Document, "Make or change a variable")
        .more("It is kept even where features no longer build with it: failing says which and why, and edit.undo takes it back.")
        .changes()
        .args(&[
            need("name", "text", "the variable"),
            may("value", "number or expression", "10, \"25 mm\", \"width/2\""),
            may("rename", "text", "what to call it"),
            may("comment", "text", "what it is for"),
        ])
        .answers("{name, expression, value, failing}"),
    Action::new("variable.delete", Of::Document, "Delete variables nothing uses")
        .changes()
        .args(&[need("names", "names", "which")])
        .answers("the variables left"),
    Action::new("configuration.table", Of::Document, "What varies in each configuration")
        .answers("[{name, default, showing, status, values, left_out, materials, properties}]"),
    Action::new("configuration.make", Of::Document, "Make a configuration")
        .changes()
        .more("A copy of the one showing, changed as you say, and shown.")
        .args(&[
            need("name", "text", "what to call it"),
            may("values", "{variable: value}", "its variables"),
            may("leave_out", "names", "features left out of it; an assembly: components and mates"),
            may("materials", "{body: material}", "its bodies' materials"),
            may("properties", "{property: value}", "its properties"),
            may("show", "true|false", "show it (true)"),
        ])
        .answers("{configurations, failing}"),
    Action::new("configuration.change", Of::Document, "Change a configuration")
        .changes()
        .args(&[
            need("configuration", "name", "which"),
            may("name", "text", "what to call it"),
            may("default", "true", "make it the default"),
            may("values", "{variable: value}", "its variables"),
            may("leave_out", "names", "features left out of it; an assembly: components and mates"),
            may("put_back", "names", "features no longer left out"),
            may("materials", "{body: material}", "its bodies' materials"),
            may("properties", "{property: value}", "its properties"),
        ])
        .answers("{configurations, failing}"),
    Action::new("configuration.show", Of::Document, "Switch to a configuration")
        .shows()
        .more("The document becomes it, and what differs is built.")
        .args(&[need("configuration", "name", "which")])
        .answers("{configurations, failing}"),
    Action::new("configuration.delete", Of::Document, "Delete a configuration")
        .changes()
        .more("In the PDM one that something uses is refused. Outside it, a component of an open assembly that used it then uses the part's default, and says it misses it (missing_configuration in doc.tree): note names those.")
        .args(&[need("configuration", "name", "which; never the default")])
        .answers("{configurations, failing, note}"),
    // -------------------------------------- bodies, materials, finishes
    Action::new("body.material", Of::Part, "Give bodies a material")
        .changes()
        .args(&[
            need("bodies", "names", "which"),
            may("material", "name", "none: no material"),
        ])
        .answers("the bodies"),
    Action::new("body.finish", Of::Part, "Give bodies a finish")
        .changes()
        .more("A finish covers the material's look; the material's density stays.")
        .args(&[
            need("bodies", "names", "which"),
            may("finish", "name", "none: raw"),
        ])
        .answers("the bodies"),
    Action::new("body.show", Of::Part, "Show or hide bodies, sketches, planes and the Curves' curves")
        .shows()
        .more("An assembly shows the part as its display state has it: display_state.update in the part takes this there too. A sketch that shows is what part.mode keeps the curves of.")
        .args(&[
            need("bodies", "names", "which: bodies, sketches, planes, axes, points; in Freeform a curve as Curves:Geo3"),
            may("show", "true|false", "false hides them (true)"),
        ])
        .answers("the bodies"),
    Action::new("body.rename", Of::Part, "Rename a body")
        .changes()
        .args(&[
            need("body", "name", "which"),
            may("name", "text", "none: named after its last feature"),
        ])
        .answers("{bodies, renamed}: renamed, what others are called now where naming one renumbered them"),
    Action::new("material.list", Of::Part, "The materials the part can use")
        .args(&[may("find", "text", "those with this in their name")])
        .answers("[{name, density, color, metal, roughness, clear, coat, in, version_of}]: density is the solid material's. A 3D printed version has walls, infill, top_layers, bottom_layers, layer_height and line_width too, one of a lower density fill_share. A body made of it weighs what is left (part.mass)"),
    Action::new("material.make", Of::Part, "Make a material, in this part")
        .changes()
        .more("With walls or infill it is a 3D printed version of like, and with fill_share one of a lower density.")
        .args(LOOK_MAKE)
        .answers("{name, density, color, metal, roughness}"),
    Action::new("material.change", Of::Part, "Change a material, in this part")
        .changes()
        .more("One of the library's is copied into the part first; the library stays as it is.")
        .args(LOOK_CHANGE)
        .answers("{name, density, color, metal, roughness}"),
    Action::new("material.delete", Of::Part, "Delete a material of this part's own")
        .changes()
        .args(LOOK_DELETE),
    Action::new("finish.list", Of::Part, "The finishes the part can use")
        .args(&[may("find", "text", "those with this in their name")])
        .answers("[{name, color, metal, roughness, clear, coat, in}]"),
    Action::new("finish.make", Of::Part, "Make a finish, in this part")
        .changes()
        .args(FINISH_MAKE)
        .answers("{name, color, metal, roughness}"),
    Action::new("finish.change", Of::Part, "Change a finish, in this part")
        .changes()
        .more("One of the library's is copied into the part first; the library stays as it is.")
        .args(FINISH_CHANGE)
        .answers("{name, color, metal, roughness}"),
    Action::new("finish.delete", Of::Part, "Delete a finish of this part's own")
        .changes()
        .args(LOOK_DELETE),
    // ----------------------------------------------------- display states
    Action::new("display_state.list", Of::Document, "The display states")
        .answers("[{name, default, showing, changes, hidden, finishes, parts}]; changes counts what is shown or hidden otherwise than the state has it"),
    Action::new("display_state.show", Of::Document, "Show a display state")
        .shows()
        .more("What was shown or hidden otherwise than it has goes: showing the one showing puts it back.")
        .args(&[need("state", "name", "which")])
        .answers("the display states"),
    Action::new("display_state.make", Of::Document, "Make a display state of what shows now")
        .changes()
        .more("It shows the new state, so what is hidden or shown after it is held on top of that one.")
        .args(&[need("name", "text", "what to call it")])
        .answers("the display states"),
    Action::new("display_state.update", Of::Document, "Put what shows now into the display state showing")
        .changes()
        .answers("the display states"),
    Action::new("display_state.rename", Of::Document, "Rename a display state")
        .changes()
        .args(&[
            need("state", "name", "which"),
            need("name", "text", "what to call it"),
        ])
        .answers("the display states"),
    Action::new("display_state.default", Of::Document, "Make a display state the default")
        .changes()
        .args(&[need("state", "name", "which")])
        .answers("the display states"),
    Action::new("display_state.delete", Of::Document, "Delete a display state, never the default")
        .changes()
        .args(&[need("state", "name", "which")])
        .answers("the display states"),
    // --------------------------------------------------------- assemblies
    Action::new("component.insert", Of::Assembly, "Put a part or an assembly in")
        .changes()
        .more(
            "The first one in is fixed, the rest float. The part must have a file (doc.save); one open in a tab goes in as it is now.",
        )
        .args(&[
            need("part", "name, number or path", "an open document, or a file"),
            may("at", "[x, y, z]", "where its origin goes, mm (beside what is there)"),
            may("turn", "{axis, angle}", "how it is turned, degrees; several as a list"),
            may("fixed", "true|false", "fixed in place"),
            may("configuration", "name", "which of the part's it uses, in every configuration of the assembly (its default)"),
            may("arguments", "{argument: value}", "an algorithmic part's arguments in this use, as component.arguments takes them (their defaults)"),
            may("name", "text", "what to call it"),
        ])
        .answers("{component, at, turn, fixed, free, shows, configuration, arguments, part_number, definition}"),
    Action::new("component.move", Of::Assembly, "Move or turn a component")
        .changes()
        .more("As far as its mates allow. A fixed one does not move.")
        .args(&[
            need("component", "name", "which"),
            may("at", "[x, y, z]", "where its origin goes"),
            may("by", "[x, y, z]", "how far it goes"),
            may("turn", "{axis, angle}", "how it is turned, from as its part is"),
            may("turn_by", "{axis, angle}", "how much further it is turned"),
        ])
        .answers("the component"),
    Action::new("component.fix", Of::Assembly, "Fix components, or let them float")
        .changes()
        .args(&[
            need("components", "names", "which"),
            may("fixed", "true|false", "false lets them float (true)"),
        ])
        .answers("{components, definition}"),
    Action::new("component.show", Of::Assembly, "Show or hide components")
        .shows()
        .args(&[
            need("components", "names", "which"),
            may("show", "true|false", "false hides them (true)"),
        ])
        .answers("{hidden}"),
    Action::new("component.mesh", Of::Assembly, "How finely components are drawn: Normal or Fast")
        .changes()
        .more("Fast draws a part coarse whatever Settings say: for one used many times over, such as a fastener in a pattern. Each use its own; nothing else changes.")
        .args(&[
            need("components", "names", "which"),
            need("level", "Normal|Fast", "how finely"),
        ])
        .answers("{fast: [component names drawn Fast]}"),
    Action::new("component.configuration", Of::Assembly, "Which configuration of its part a component uses")
        .changes()
        .args(&[
            need("components", "names", "which"),
            may("configuration", "name", "none: the part's default"),
        ])
        .answers("{components}"),
    Action::new("component.arguments", Of::Assembly, "Set the arguments of an algorithmic part in some of its uses")
        .changes()
        .more("Each use takes a set of its own; an argument not given stays as that use has it. A length is in mm, an angle in degrees, then text, or true or false. Text for a length, an angle or a number is an expression of the assembly's variables, which the argument then follows.")
        .args(&[
            need("components", "names", "which"),
            need("values", "{argument: value}", "{\"length\": 1200, \"width\": \"=stair/2\"}"),
        ])
        .answers("{components: [{component, arguments, part_number}]}"),
    Action::new("component.finish", Of::Assembly, "Give components a finish over their parts'")
        .changes()
        .args(&[
            need("components", "names", "which"),
            may("finish", "name", "none: raw"),
            may("part", "true", "as their part has it"),
        ]),
    Action::new("component.replace", Of::Assembly, "Point components at another part")
        .changes()
        .more("Each keeps its place and its mates, which find their elements by name.")
        .args(&[
            need("components", "names", "which"),
            need("part", "name, number or path", "an open document, or a file"),
        ])
        .answers("{components, broken, definition}"),
    Action::new("component.rename", Of::Assembly, "Rename a component")
        .changes()
        .args(&[
            need("component", "name", "which"),
            need("name", "text", "what to call it"),
        ])
        .answers("the component"),
    Action::new("component.display_state", Of::Assembly, "Which of its part's display states a component shows")
        .changes()
        .args(&[
            need("component", "name", "which"),
            may("state", "name", "none: the part's default"),
        ])
        .answers("{component, state}"),
    Action::new("component.pattern", Of::Assembly, "Copies of components in a row or round an axis")
        .changes()
        .more("Linear and Circular Component Pattern. Each copy is a component of its own that the pattern places after its seed: it is not moved, fixed or mated on its own, and goes with a smaller count, its seed or the pattern. Give pattern to change one: only what changes.")
        .args(&[
            may("components", "names", "the seeds to copy"),
            may("along", "side", "its direction, or the axis it turns about: a straight edge, a flat or round face, a round edge, or an axis, as a mate's side is said"),
            may("spacing", "number", "mm between instances: a row"),
            may("angle", "number", "degrees between instances, or over all with equal: round an axis"),
            may("count", "number", "instances, the seed one of them (2 or more)"),
            may("equal", "true", "round an axis: count spread over angle (360 all round)"),
            may("flip", "true|false", "the other way along it"),
            may("across", "side|false", "a row's Direction 2, each row copied along it too; false takes it off"),
            may("spacing2", "number", "mm between rows, with across"),
            may("count2", "number", "rows, the seed's one of them (2 or more), with across"),
            may("flip2", "true|false", "the other way across"),
            may("pattern", "name", "the pattern to change"),
        ])
        .answers("{pattern, copies, problem}"),
    Action::new("component.copy", Of::Assembly, "Copy a component")
        .changes()
        .more("As Copy and Paste: the copy floats, and hides inside what the original hides.")
        .args(&[
            need("component", "name", "which"),
            may("at", "[x, y, z]", "where the copy's origin goes"),
            may("by", "[x, y, z]", "how far from the original"),
            may("turn", "{axis, angle}", "how it is turned, from as its part is"),
            may("turn_by", "{axis, angle}", "how much further it is turned"),
        ])
        .answers("the copy"),
    Action::new("component.delete", Of::Assembly, "Delete components, and their mates")
        .changes()
        .args(&[need("components", "names", "which")])
        .answers("{mates_deleted, definition}"),
    Action::new("mate.make", Of::Assembly, "Mate two components")
        .changes()
        .more(
            "help mates says how. One that cannot be met with the others is taken back, and the reason answered.",
        )
        .args(MATE_MAKE)
        .answers("{mate, kind, first, second, align, value, definition, components}"),
    Action::new("mate.change", Of::Assembly, "Change a mate")
        .changes()
        .more("Give only what changes.")
        .args(MATE_CHANGE)
        .answers("as mate.make"),
    Action::new("mate.suppress", Of::Assembly, "Suppress mates, or bring them back")
        .changes()
        .args(&[
            need("mates", "names", "which"),
            may("suppress", "true|false", "false brings them back (true)"),
        ])
        .answers("{definition}"),
    Action::new("mate.delete", Of::Assembly, "Delete mates")
        .changes()
        .args(&[need("mates", "names", "which")])
        .answers("{definition}"),
    // --------------------------------------------------------- properties
    Action::new("property.set", Of::Document, "Set a property")
        .changes()
        .args(&[
            need("name", "name", "the property, as doc.tree lists it"),
            may("value", "text", "none: not set"),
            may("configuration", "name", "in one configuration alone"),
        ])
        .answers("the property"),
    Action::new("property.make", Of::Document, "Make a property")
        .changes()
        .args(&[
            need("name", "text", "what to call it"),
            may("value", "text", "what it is"),
            may("kind", "text|number|choice|yes_no", "what it holds (text)"),
            may("unit", "text", "a number's"),
            may("choices", "names", "a choice's"),
            may("required", "true", "must be set before a release"),
        ])
        .answers("the property"),
    Action::new("property.delete", Of::Document, "Delete a property")
        .changes()
        .args(&[need("name", "name", "which")]),
    // ------------------------------------------------- undo and commands
    Action::new("edit.undo", Of::Any, "Undo the last step")
        .changes()
        .answers("{step}"),
    Action::new("edit.redo", Of::Any, "Redo the step undone last")
        .changes()
        .answers("{step}"),
    Action::new("edit.stop", Of::Document, "Stop a change a script is making: cancel what takes too long")
        .more("Asked beside the request that waits for it, which answers that it was stopped. The change is taken back whole; what the user does is never stopped.")
        .answers("{stopping}"),
    // --------------------------------------------------- merging branches
    Action::new("merge.branches", Of::Any, "The branches that can be merged into the one showing")
        .answers("{into, branches: [{branch, version, by, merged_in, uncommitted_changes_left_out}], cannot}: merged_in is the version that merged it already; cannot says why nothing can be merged into it now"),
    Action::new("merge.begin", Of::Any, "Merge another branch into the one showing")
        .more("It locks and opens the branch merged into where it is not. The merge shows in that branch's tab, where the user can take over. What only one branch changed is taken; what both changed is a conflict, to resolve with merge.answer. Nothing is committed. help merging says how it goes.")
        .args(&[
            need("from", "name", "the branch merged"),
            may("into", "name", "the branch it goes into (the one the document shows)"),
        ])
        .answers("as merge.state"),
    Action::new("merge.state", Of::Any, "The merge in hand: its conflicts, and what each branch changed")
        .answers("{into: {branch, version}, from: {branch, version}, before, left, conflicts: [{name, kind, into, from, resolved, both, settings: [{setting, before, into, from, takes}], changed, configuration, also_in, lines: {before, into, from}}], changes: [{name, kind, by, change, settings, configuration}], failing: [{name, why}], configurations: [{name, left, does_not_build, showing}]}: before is the version both come from, left how many conflicts are not resolved, changed what the branch that kept a feature changed of it where the other deleted it, failing the features that do not build in the merge. In a part with several configurations, configuration is the one a value is of (none: the same in all of them), also_in those that ask the same and are resolved with it, and each value that a feature follows, what is suppressed and what fails are as the one showing has them. A drawing has sheets: [{name, left, showing}] in place of configurations, and configuration is a row's sheet; by is both where each branch changed something else of it, or added to it"),
    Action::new("merge.configuration", Of::Any, "Show the merge as another configuration, or another sheet of a drawing")
        .args(&[need("configuration", "name", "which, as merge.state names it")])
        .answers("as merge.state"),
    Action::new("merge.answer", Of::Any, "Resolve a conflict: which branch's is kept")
        .more("both keeps what each branch changed; a setting both changed still needs one of the two, with setting. With no conflict named, every one not resolved is taken from the branch said. The part is built again with it: read failing.")
        .args(&[
            need("take", "into | from | both | none", "whose is kept, or a branch's name; none undoes the choice"),
            may("conflict", "name", "which, as merge.state names it"),
            may("setting", "name", "one of its settings alone, as merge.state names it"),
            may("configuration", "name", "in this one, where several configurations have it; a drawing's sheet"),
        ])
        .answers("as merge.state"),
    Action::new("merge.finish", Of::Any, "End the merge, and show what was merged")
        .more("The merge becomes one step of Undo, where every tool can change it. It is not committed: the user does that. Conflicts not resolved stay as they are in the branch merged into.")
        .answers("{finished, from, not_resolved, failing, next}"),
    Action::new("merge.cancel", Of::Any, "Give the merge up: the document as it was")
        .more("A branch locked for the merge is let go again."),
    // ------------------------------------------------- showing the user how
    Action::new("guide.begin", Of::Document, "Tell the user a plan of steps is coming")
        .more("The guide's card shows in the view at once, saying a plan is being made, until guide.show. help show says how a guide works."),
    Action::new("guide.show", Of::Document, "Show the user how to do something, step by step, in the view")
        .more("Each step is ringed where it is drawn and checked as the user does it; nothing of the part changes. A plan naming what the app does not have is refused, with why. help show says how a plan is written.")
        .args(&[
            need("title", "text", "what it shows how to do"),
            need("steps", "[{say, tip, command|pick|value|option|ok|outline, …}]", "the steps, in order (help show)"),
        ])
        .answers("{title, step, of, say, state}: where the user is already, as guide.state says it"),
    Action::new("guide.state", Of::Document, "Where the user is in the guide showing")
        .answers("{title, step, of, say, state: planning|step|off|lost|done|none, why, made}: made, once done, is what the tree calls the feature the last OK made"),
    Action::new("guide.wait", Of::Document, "Wait for the user to finish a step, go off the plan or ask for a new one")
        .more("It answers when the step showing changes, the user goes off the plan or comes back to it, asks for a new plan, or ends the guide, else after seconds. Ask again after each answer.")
        .args(&[may("seconds", "number", "how long to wait at most (50; 300 at most)")])
        .answers("{title, step, of, say, state: step|off|lost|done|asked|ended|none, why, made}"),
    Action::new("guide.end", Of::Document, "Take the guide away"),
    Action::new("command.list", Of::App, "The app's own commands a script can run")
        .more("For what no action here does: views, planes, section views and the like.")
        .args(&[
            may("find", "text", "those with this in their name"),
            may("all", "true", "also those only the app's panels run"),
        ])
        .answers("[{command, title}]"),
    Action::new("command.run", Of::Document, "Run one of the app's own commands")
        .more("It acts as the click or the key does. Most need nothing; some read what is selected.")
        .changes()
        .args(&[
            need("command", "text", "which, as command.list has it"),
            may("args", "object", "what it takes"),
        ])
        .answers("{command, said}: what the app said of it, if anything"),
];

const LOOK_DELETE: &[Arg] = &[
    need("name", "name", "which"),
    may("break", "true", "even where bodies use it"),
];

const LOOK_MAKE: &[Arg] = &[
    need("name", "text", "what to call it"),
    may("like", "name", "the one it starts as"),
    may("density", "number", "kg/m³"),
    may("color", "#rrggbb", "its colour, in quotes: color='#cc2222'"),
    may("metal", "true|false", "whether it is metal"),
    may("roughness", "0 to 1", "0 is polished"),
    may("clear", "0 to 1", "1 is clear"),
    may("coat", "0 to 1", "a clear coat"),
    may("wood", "true|false", "a wood's grain, or none"),
    may("rings", "number", "a wood's: mm from ring to ring"),
    may("contrast", "0 to 1", "a wood's: how dark its rings are"),
    may("waves", "0 to 1", "a wood's: how far they wander"),
    may("pores", "0 to 1", "a wood's: how open its pores are"),
    may(
        "boards",
        "number",
        "a wood's: made of boards this wide, mm; 0 one piece",
    ),
    may("plies", "number", "plywood: layers this thick, mm; 0 solid"),
    may("walls", "number", "3D printed: lines round each layer"),
    may("infill", "number", "3D printed: percent"),
    may("top_layers", "number", "3D printed: solid layers on top"),
    may(
        "bottom_layers",
        "number",
        "3D printed: solid layers underneath",
    ),
    may("layer_height", "number", "3D printed: mm"),
    may("line_width", "number", "3D printed: mm"),
    may(
        "fill_share",
        "number",
        "a lower density, not printed: percent of the solid one",
    ),
];

const LOOK_CHANGE: &[Arg] = &[
    need("name", "name", "which"),
    may("rename", "text", "what to call it; one of this part's own"),
    may("density", "number", "kg/m³"),
    may("color", "#rrggbb", "its colour, in quotes: color='#cc2222'"),
    may("metal", "true|false", "whether it is metal"),
    may("roughness", "0 to 1", "0 is polished"),
    may("clear", "0 to 1", "1 is clear"),
    may("coat", "0 to 1", "a clear coat"),
    may("wood", "true|false", "a wood's grain, or none"),
    may("rings", "number", "a wood's: mm from ring to ring"),
    may("contrast", "0 to 1", "a wood's: how dark its rings are"),
    may("waves", "0 to 1", "a wood's: how far they wander"),
    may("pores", "0 to 1", "a wood's: how open its pores are"),
    may(
        "boards",
        "number",
        "a wood's: made of boards this wide, mm; 0 one piece",
    ),
    may("plies", "number", "plywood: layers this thick, mm; 0 solid"),
    may("walls", "number", "3D printed: lines round each layer"),
    may("infill", "number", "3D printed: percent"),
    may("top_layers", "number", "3D printed: solid layers on top"),
    may(
        "bottom_layers",
        "number",
        "3D printed: solid layers underneath",
    ),
    may("layer_height", "number", "3D printed: mm"),
    may("line_width", "number", "3D printed: mm"),
    may(
        "fill_share",
        "number",
        "a lower density, not printed: percent of the solid one",
    ),
];

const FINISH_MAKE: &[Arg] = &[
    need("name", "text", "what to call it"),
    may("like", "name", "the one it starts as"),
    may("color", "#rrggbb", "its colour, in quotes: color='#cc2222'"),
    may("metal", "true|false", "whether it is metal"),
    may("roughness", "0 to 1", "0 is polished"),
    may("clear", "0 to 1", "1 is clear"),
    may("coat", "0 to 1", "a clear coat"),
    may("wood", "true|false", "a wood's grain, or none"),
    may("rings", "number", "a wood's: mm from ring to ring"),
    may("contrast", "0 to 1", "a wood's: how dark its rings are"),
    may("waves", "0 to 1", "a wood's: how far they wander"),
    may("pores", "0 to 1", "a wood's: how open its pores are"),
    may(
        "boards",
        "number",
        "a wood's: made of boards this wide, mm; 0 one piece",
    ),
    may("plies", "number", "plywood: layers this thick, mm; 0 solid"),
];

const FINISH_CHANGE: &[Arg] = &[
    need("name", "name", "which"),
    may("rename", "text", "what to call it; one of this part's own"),
    may("color", "#rrggbb", "its colour, in quotes: color='#cc2222'"),
    may("metal", "true|false", "whether it is metal"),
    may("roughness", "0 to 1", "0 is polished"),
    may("clear", "0 to 1", "1 is clear"),
    may("coat", "0 to 1", "a clear coat"),
    may("wood", "true|false", "a wood's grain, or none"),
    may("rings", "number", "a wood's: mm from ring to ring"),
    may("contrast", "0 to 1", "a wood's: how dark its rings are"),
    may("waves", "0 to 1", "a wood's: how far they wander"),
    may("pores", "0 to 1", "a wood's: how open its pores are"),
    may(
        "boards",
        "number",
        "a wood's: made of boards this wide, mm; 0 one piece",
    ),
    may("plies", "number", "plywood: layers this thick, mm; 0 solid"),
];

const MATE_MAKE: &[Arg] = &[
    need(
        "kind",
        "text",
        "coincident, parallel, perpendicular, tangent, concentric, lock, distance or angle",
    ),
    need("first", "side", "what moves onto the second"),
    need("second", "side", "what it is mated to"),
    may(
        "value",
        "number or expression",
        "a distance (mm) or an angle (degrees)",
    ),
    may(
        "align",
        "aligned|anti_aligned",
        "which way the two point (as they point now)",
    ),
    may(
        "limits",
        "object or false",
        "a distance or an angle that moves: {minimum, maximum}, either left out or null for none; false holds it where it is",
    ),
    may(
        "flip",
        "true|false",
        "a distance, or an angle with limits, the other way",
    ),
    may("name", "text", "what to call it"),
];

const MATE_CHANGE: &[Arg] = &[
    need("mate", "name", "which"),
    may("kind", "text", "another kind"),
    may("first", "side", "what moves"),
    may("second", "side", "what it is mated to"),
    may(
        "value",
        "number or expression",
        "a distance (mm) or an angle (degrees)",
    ),
    may("align", "aligned|anti_aligned", "which way the two point"),
    may(
        "limits",
        "object or false",
        "a distance or an angle that moves: {minimum, maximum}, either left out or null for none; false holds it where it is",
    ),
    may(
        "flip",
        "true|false",
        "a distance, or an angle with limits, the other way",
    ),
    may("name", "text", "what to call it"),
];

const FIND: &[Arg] = &[
    may("component", "name", "in an assembly: whose elements"),
    may("kind", "face|edge|vertex", "which"),
    may("body", "name", "a body's"),
    may("made_by", "name", "those a feature made"),
    may(
        "form",
        "text",
        "plane, cylinder, cone, sphere, torus, line, circle, arc…",
    ),
    may("normal", "x, -z, [x, y, z]", "a flat face's way out"),
    may("along", "x, z, [x, y, z]", "an edge's way, either way"),
    may("x", "number", "all of it at this X"),
    may("y", "number", "all of it at this Y"),
    may("z", "number", "all of it at this Z"),
    may("radius", "number", "mm"),
    may("length", "number", "mm"),
    may("area", "number", "mm2"),
    may("near", "[x, y, z]", "the nearest to it first"),
    may("largest", "number", "this many of the largest"),
    may("smallest", "number", "this many of the smallest"),
    may("first", "number", "this many of those found"),
];

const SKETCH_MAKE: &[Arg] = &[
    may(
        "on",
        "pick|space",
        "the plane or flat face; space, a 3D sketch, its shapes given [x, y, z]. In Freeform it draws into the Curves: on is the plane to draw on, a plane's name or {origin, normal, x}, or none, in space (help freeform)",
    ),
    may("name", "text", "what to call it"),
    may("shapes", "list", "what is drawn"),
    may("relations", "list", "what holds it"),
    may("dimensions", "list", "its sizes"),
    may(
        "project",
        "list",
        "edges and vertices of the model to draw to",
    ),
    may(
        "join",
        "true|false",
        "ends drawn at one place, a projected curve's end among them, become one point (true)",
    ),
];

const SKETCH_CHANGE: &[Arg] = &[
    need("sketch", "name", "the sketch; in Freeform, Curves"),
    may(
        "on",
        "pick",
        "another plane or flat face; a 3D sketch's (the Curves') stays in space and on is the plane this request draws on: a plane's name, {origin, normal, x}, or none, its shapes given [x, y, z]",
    ),
    may("name", "text", "what to call it"),
    may(
        "set",
        "{number: value}",
        "dimensions by their numbers (sketch.get)",
    ),
    may("shapes", "list", "what is added"),
    may("relations", "list", "what is added"),
    may("dimensions", "list", "what is added"),
    may(
        "project",
        "list",
        "edges and vertices of the model to draw to; a 3D sketch's are copies of them, its own and free",
    ),
    may(
        "join",
        "true|false",
        "ends drawn at one place, a projected curve's end among them, become one point (true)",
    ),
    may("delete", "names", "shapes"),
    may("remove", "numbers", "relations and dimensions (sketch.get)"),
    may(
        "join_curves",
        "[[names]]",
        "a 3D sketch's (the Curves'): each list of curves that run end to end made one curve, picked and built as one",
    ),
    may(
        "unjoin_curves",
        "names",
        "a 3D sketch's: the joins of these curves parted",
    ),
    may(
        "transform",
        "{curves, move, rotate, scale, about, copy}",
        "a 3D sketch's: curves, and points as Geo3.start or a control point as Geo3.2 (or its circle, as sketch.get lists it), moved by move [x, y, z], turned by rotate {axis, angle} and scaled by scale about about (their middle); copy: true leaves them and adds copies. A request of its own",
    ),
    may(
        "trim",
        "[{curve, near}]",
        "a 3D sketch's: the piece of each curve near [x, y, z] cut off where other curves cross it, as on sees them (the Top Plane's way). A request of its own",
    ),
    may(
        "fit",
        "{curves, tolerance, degree}",
        "a 3D sketch's: curves that run end to end made one control point curve within tolerance (0.01 mm), degree 3 or 5. A request of its own",
    ),
];

#[cfg(test)]
mod tests {
    use super::find;

    /// What left a script's author guessing is said: the
    /// way an extrude goes, that a display state made shows, and what an
    /// assembly's configuration leaves out.
    #[test]
    fn the_help_says_what_was_guessed_at() {
        let more = |id: &str| find(id).expect(id).more;
        assert!(more("feature.make").contains("plane faces"));
        assert!(more("display_state.make").contains("shows the new state"));
        for id in ["configuration.make", "configuration.change"] {
            let a = find(id).expect(id);
            let leave = a.args.iter().find(|x| x.name == "leave_out").expect(id);
            assert!(leave.what.contains("components and mates"), "{id}");
        }
    }
}
